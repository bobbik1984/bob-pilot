//! Worker-owned non-activating window. Never accept an injected click or a default Enter.
use super::Choice;
use std::{
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{
        Input::{GetCurrentInputMessageSource, IMO_HARDWARE, INPUT_MESSAGE_SOURCE},
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

fn wide(t: &str) -> Vec<u16> {
    t.encode_utf16().chain([0]).collect()
}

// Query the source inside the button procedure, while Windows is dispatching
// the actual input message. A posted WM_COMMAND/BM_CLICK is never a grant.
thread_local! {
    static PRESS:std::cell::Cell<Option<(HWND,Instant)>>=const{std::cell::Cell::new(None)};
    static RELEASE:std::cell::Cell<Option<HWND>>=const{std::cell::Cell::new(None)};
}
unsafe extern "system" fn button(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as LRESULT;
    }
    if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP) {
        let mut src: INPUT_MESSAGE_SOURCE = std::mem::zeroed();
        let mut point = POINT {
            x: l as i16 as i32,
            y: (l >> 16) as i16 as i32,
        };
        let valid = GetCurrentInputMessageSource(&mut src) != 0
            && src.originId == IMO_HARDWARE
            && ClientToScreen(hwnd, &mut point) != 0
            && WindowFromPoint(point) == hwnd;
        let last = PRESS.with(|v| v.take());
        if valid && msg == WM_LBUTTONDOWN {
            PRESS.with(|v| v.set(Some((hwnd, Instant::now()))));
        } else if valid
            && last.is_some_and(|(h, t)| h == hwnd && t.elapsed() < Duration::from_millis(1500))
        {
            RELEASE.with(|v| v.set(Some(hwnd)));
        }
    }
    DefSubclassProc(hwnd, msg, w, l)
}

pub(super) fn prompt(en: bool, focus: bool, review: Option<(&str,bool)>, stop: impl Fn() -> bool) -> Choice {
    unsafe {
        let mut work: RECT = std::mem::zeroed();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut _ as _, 0) == 0 {
            return Choice::Cancel;
        }
        let scale = windows_sys::Win32::UI::HiDpi::GetDpiForSystem() as i32;
        let px = |n: i32| n * scale.max(96) / 96;
        let remember=review.is_some_and(|(_,allow)|allow);
        let (width, height) = (px(if remember {520}else{440}), px(if remember {206}else{178}));
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            wide("STATIC").as_ptr(),
            wide("").as_ptr(),
            WS_POPUP | WS_BORDER,
            (work.left + work.right - width) / 2,
            (work.top + work.bottom - height) / 2,
            width,
            height,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if hwnd.is_null() {
            return Choice::Cancel;
        }
        let font = CreateFontW(
            -px(15),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Microsoft YaHei UI").as_ptr(),
        );
        let child = |class: &str, label: &str, x, y, w, h| {
            let child = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(label).as_ptr(),
                WS_CHILD | WS_VISIBLE,
                px(x),
                px(y),
                px(w),
                px(h),
                hwnd,
                null_mut(),
                null_mut(),
                null(),
            );
            if !font.is_null() {
                SendMessageW(child, WM_SETFONT, font as usize, 1);
            }
            child
        };
        let heading = match (en, focus) {
            (false, true) => "BobPilot 需要切换窗口。允许操作电脑吗？",
            (true, true) => "BobPilot needs to switch windows. Allow control?",
            (false, false) => "允许 BobPilot 操作电脑？",
            _ => "Allow BobPilot to control this computer?",
        };
        let note = if en {
            "Allows switching windows, clicks and typing. Sensitive actions still require confirmation. Once applies to this task only."
        } else {
            "可以切换窗口、点击和输入。重要操作仍需单独确认。\n「仅本次」只对当前任务有效。"
        };
        let labels = if en {
            ["Allow and remember", "Once", "Cancel"]
        } else {
            ["允许并记住", "仅本次", "取消"]
        };
        let (heading, note, labels) = match review {
            Some((detail,_)) if en => ("Open unread conversations to check priority?", detail, ["Open and review", "Preview only", "Cancel"]),
            Some((detail,_)) => ("打开未读会话，核对正文吗？", detail, ["打开并分析", "仅看预览", "取消"]),
            None => (heading,note,labels),
        };
        let header = child("STATIC", heading, 20, 18, 400, 25);
        let detail = child("STATIC", note, 20, 52, if remember {480}else{400}, if remember {88}else{62});
        let buttons = if remember {
            let options=if en {["Remember app","Once","Preview only","Cancel"]} else {["记住并分析","仅本次打开","仅看预览","取消"]};
            vec![
                child("BUTTON",options[0],20,148,156,36),
                child("BUTTON",options[1],184,148,104,36),
                child("BUTTON",options[2],296,148,112,36),
                child("BUTTON",options[3],416,148,84,36),
            ]
        }else{vec![
            child("BUTTON", labels[0], 20, 121, 164, 36),
            child("BUTTON", labels[1], 194, 121, 108, 36),
            child("BUTTON", labels[2], 312, 121, 106, 36),
        ]};
        let mut result = Choice::Cancel;
        if !header.is_null() && !detail.is_null() && buttons.iter().all(|h| !h.is_null()) {
            PRESS.with(|v| v.set(None));
            RELEASE.with(|v| v.set(None));
            if buttons
                .iter()
                .any(|h| SetWindowSubclass(*h, Some(button), 1, 0) == 0)
            {
                DestroyWindow(hwnd);
                if !font.is_null() {
                    DeleteObject(font);
                }
                return Choice::Cancel;
            }
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let start = Instant::now();
            let mut shown=0;
            let timeout=Duration::from_secs(90);
            'wait: while !stop() && IsWindow(hwnd) != 0 {
                let remaining=timeout.saturating_sub(start.elapsed());
                if remaining.is_zero(){
                    if review.is_some(){result=Choice::Expired;}
                    break;
                }
                let seconds=remaining.as_secs()+1;
                if review.is_some() && seconds!=shown {
                    shown=seconds;
                    let label=if en {format!("BobPilot · Review unread messages?  {seconds}s")}
                        else{format!("BobPilot · 打开未读会话，核对正文吗？  {seconds} 秒")};
                    SetWindowTextW(header,wide(&label).as_ptr());
                }
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_QUIT || msg.message == WM_CLOSE {
                        break 'wait;
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    if let Some(i) = RELEASE
                        .with(|v| v.take())
                        .and_then(|h| buttons.iter().position(|&b| b == h))
                    {
                        if start.elapsed() >= Duration::from_millis(250) && start.elapsed()<timeout {
                            result = if remember {
                                [Choice::RememberReview, Choice::Once, Choice::Preview, Choice::Cancel][i]
                            } else if review.is_some() {
                                [Choice::Once, Choice::Preview, Choice::Cancel][i]
                            } else {[Choice::Remember, Choice::Once, Choice::Cancel][i]};
                            break 'wait;
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(24));
            }
        }
        DestroyWindow(hwnd);
        if !font.is_null() {
            DeleteObject(font);
        }
        result
    }
}

#[test]
#[ignore = "requires an interactive session, shows only a synthetic prompt"]
fn posted_messages_never_grant() {
    let started = Instant::now();
    let sent = std::cell::Cell::new(false);
    let answer = prompt(false, true, None, || unsafe {
        if !sent.get() && started.elapsed() > Duration::from_millis(300) {
            let win = FindWindowExW(
                null_mut(),
                null_mut(),
                wide("STATIC").as_ptr(),
                wide("").as_ptr(),
            );
            let mut pid = 0;
            GetWindowThreadProcessId(win, &mut pid);
            if pid == std::process::id() {
                let h = FindWindowExW(
                    win,
                    null_mut(),
                    wide("BUTTON").as_ptr(),
                    wide("允许并记住").as_ptr(),
                );
                if !h.is_null() {
                    PostMessageW(h, WM_LBUTTONDOWN, 1, 0x00080008);
                    PostMessageW(h, WM_LBUTTONUP, 0, 0x00080008);
                    PostMessageW(h, 0xf5, 0, 0);
                    sent.set(true);
                }
            }
        }
        started.elapsed() > Duration::from_millis(900)
    });
    assert!(sent.get());
    assert_eq!(answer, Choice::Cancel);
}
