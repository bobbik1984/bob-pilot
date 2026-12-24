use super::*;
use crate::{
    safety::{ActionGate, KillSwitch},
    win32_desktop as desk,
};
use std::{
    ptr::null_mut,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE},
        WindowsAndMessaging::*,
    },
};

pub(crate) fn pointer() -> Result<(i32, i32), &'static str> {
    let mut p = POINT { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut p) } != 0)
        .then_some((p.x, p.y))
        .ok_or("cursor_unavailable")
}
fn screen() -> Area {
    let m = desk::get_screen_metrics();
    Area(
        m.virtual_left,
        m.virtual_top,
        m.virtual_left + m.virtual_width,
        m.virtual_top + m.virtual_height,
    )
}
fn scale(h: isize, n: i32) -> i32 {
    (unsafe { GetDpiForWindow(h as HWND) }.clamp(96, 480) as i32 * n + 48) / 96
}
fn allowed(w: &desk::WindowInfo, gate: &ActionGate) -> bool {
    !w.is_minimized
        && w.pid != 0
        && w.pid != std::process::id()
        && !w.process_name.is_empty()
        && !w.process_name.eq_ignore_ascii_case("bob-pilot.exe")
        && gate
            .is_privacy_blacklisted(&w.process_name, &w.title)
            .is_none()
}
fn from_rect(r: RECT) -> Area {
    Area(r.left, r.top, r.right, r.bottom)
}
fn rect(a: Area) -> RECT {
    RECT {
        left: a.0,
        top: a.1,
        right: a.2,
        bottom: a.3,
    }
}

// A desktop BitBlt includes other top-level windows. Reject even partial overlap.
pub(crate) fn uncovered(h: isize, area: Area) -> bool {
    unsafe {
        let mut win = GetTopWindow(null_mut());
        for _ in 0..2048 {
            if win.is_null() {
                break;
            }
            if win as isize == h {
                return true;
            }
            if IsWindowVisible(win) != 0 && IsIconic(win) == 0 {
                let mut r = std::mem::zeroed();
                let mut cloaked = 0u32;
                DwmGetWindowAttribute(
                    win,
                    DWMWA_CLOAKED as u32,
                    (&mut cloaked as *mut u32).cast(),
                    4,
                );
                if cloaked == 0
                    && (GetWindowRect(win, &mut r) == 0 || from_rect(r).clip(area).is_some())
                {
                    return false;
                }
            }
            win = GetWindow(win, GW_HWNDNEXT);
        }
        false
    }
}
pub(crate) struct Frozen {
    pub hwnd: isize,
    pid: u32,
    bounds: Area,
    area: Area,
    point: (i32, i32),
    rgb: Vec<u8>,
    created: Instant,
}
fn verify(f: &Frozen, gate: &ActionGate) -> Result<desk::WindowInfo, &'static str> {
    desk::get_window_info(Some(f.hwnd))
        .filter(|w| {
            allowed(w, gate)
                && w.pid == f.pid
                && Area::from(w.bbox()) == f.bounds
                && uncovered(f.hwnd, f.area)
        })
        .ok_or("target_changed_or_obscured")
}
pub(crate) fn freeze(
    point: (i32, i32),
    selection: Option<Area>,
    gate: &ActionGate,
) -> Result<Frozen, &'static str> {
    let w = desk::get_window_at_point(point.0, point.1).ok_or("window_not_found")?;
    if !allowed(&w, gate) || sensitive(&w.title) {
        return Err("private_window");
    }
    let bounds = Area::from(w.bbox());
    let area = selection
        .unwrap_or_else(|| Area::around(point, scale(w.hwnd, 384), scale(w.hwnd, 256)))
        .clip(bounds)
        .and_then(|r| r.clip(screen()))
        .ok_or("invalid_region")?;
    if !(8..=1280).contains(&area.w()) || !(8..=1280).contains(&area.h()) || !area.contains(point) {
        return Err("invalid_region");
    }
    let mut f = Frozen {
        hwnd: w.hwnd,
        pid: w.pid,
        bounds,
        area,
        point,
        rgb: vec![],
        created: Instant::now(),
    };
    verify(&f, gate)?;
    f.rgb = desk::capture_rect_rgb(area.0, area.1, area.w(), area.h())
        .map_err(|_| "capture_failed")?
        .2;
    verify(&f, gate)?;
    Ok(f)
}
pub(super) fn private(nodes: &[crate::uia_html::RawUiaNode], a: Area) -> bool {
    nodes.iter().any(|n| {
        !n.is_offscreen
            && (n.is_password || sensitive(&n.name))
            && (n.rect == (0, 0, 0, 0) || Area::from(n.rect).clip(a).is_some())
    })
}
pub(crate) fn prepare(f: Frozen, gate: &ActionGate) -> Result<Question, &'static str> {
    checked(&f,gate)
}
pub(crate) fn motion(mut f:Frozen, ks:&KillSwitch,cancel:&AtomicBool)->Result<Question,&'static str>{
    let a=f.area;
    let mut strip=crate::message::Strip::new(a.w() as u32,a.h() as u32);
    let mut q=checked(&f,&ks.input_gate())?;
    strip.push(std::mem::take(&mut f.rgb),0)?;
    for wait in [170,240] {
        std::thread::sleep(Duration::from_millis(wait));
        if ks.is_triggered() || cancel.load(Ordering::Acquire) {return Err("cancelled")}
        let gate=ks.input_gate();
        verify(&f,&gate)?;
        f.rgb=desk::capture_rect_rgb(a.0,a.1,a.w(),a.h()).map_err(|_|"capture_failed")?.2;
        let elapsed=f.created.elapsed().as_millis();
        checked(&f,&gate)?;
        strip.push(std::mem::take(&mut f.rgb),elapsed)?;
    }
    let (png,label)=strip.finish()?;
    q.png=png;
    q.note=format!("{} · {}",q.note,label);
    Ok(q)
}
fn checked(f:&Frozen,gate:&ActionGate)->Result<Question,&'static str>{
    let (w,_)=checked_ocr(f,gate)?;
    let a=f.area;
    let (width,height)=(a.w() as u32,a.h() as u32);
    let note = format!(
        "{} · {} × {} px · ({}, {})",
        crate::state::sanitize_text(&w.process_name),
        width,
        height,
        f.point.0 - a.0,
        f.point.1 - a.1
    );
    Ok(Question {
        png: desk::encode_png_rgb(width, height, &f.rgb).map_err(|_| "encode_failed")?,
        note,
        created: f.created,
    })
}

pub(crate) fn im_text(f:Frozen,gate:&ActionGate)->Result<String,&'static str>{
    checked_ocr(&f,gate).map(|(_,text)|text)
}
fn checked_ocr(f:&Frozen,gate:&ActionGate)->Result<(desk::WindowInfo,String),&'static str>{
    let w = verify(&f, gate)?;
    let a = f.area;
    if sensitive(&w.title) {
        return Err("private_window");
    }
    let nodes = crate::uia_html::guide_nodes(f.hwnd, f.pid, gate);
    if nodes.is_none() && !crate::uia_html::is_uia_forbidden_process(&w.process_name) {
        return Err("uia_not_verified");
    }
    if nodes.as_ref().is_some_and(|n| private(n, a)) {
        return Err("private_region");
    }
    let (width, height) = (a.w() as u32, a.h() as u32);
    let o = crate::ocr::recognize(width, height, &f.rgb);
    if !matches!(o["status"].as_str(), Some("ok" | "empty"))
        || o["truncated"] == true
        || sensitive(o["text"].as_str().unwrap_or(""))
    {
        return Err("region_not_verified");
    }
    verify(&f, gate)?;
    Ok((w,o["text"].as_str().unwrap_or("").to_owned()))
}

struct Overlay(HWND);
impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
// This is an invisible GDI transparency key. Never use COLOR_WINDOW here:
// it can be identical to the theme's label foreground in light mode.
unsafe fn transparency_key() -> u32 {
    let bg = GetSysColor(COLOR_HIGHLIGHT);
    let fg = GetSysColor(COLOR_HIGHLIGHTTEXT);
    let key = bg ^ 0x00ff00;
    if key == fg {
        bg ^ 0xff00ff
    } else {
        key
    }
}
unsafe fn overlay(area: Area, pass: bool) -> Option<Overlay> {
    let class: Vec<_> = "BobPilot.Guide".encode_utf16().chain([0]).collect();
    let instance = GetModuleHandleW(std::ptr::null());
    let mut wc: WNDCLASSW = std::mem::zeroed();
    wc.lpfnWndProc = Some(DefWindowProcW);
    wc.hInstance = instance;
    wc.lpszClassName = class.as_ptr();
    wc.hCursor = LoadCursorW(null_mut(), IDC_CROSS);
    RegisterClassW(&wc);
    let flags = WS_EX_LAYERED
        | WS_EX_TOOLWINDOW
        | WS_EX_TOPMOST
        | WS_EX_NOACTIVATE
        | if pass { WS_EX_TRANSPARENT } else { 0 };
    let win = CreateWindowExW(
        flags,
        class.as_ptr(),
        std::ptr::null(),
        WS_POPUP,
        area.0,
        area.1,
        area.w(),
        area.h(),
        null_mut(),
        null_mut(),
        instance,
        std::ptr::null(),
    );
    if win.is_null() {
        return None;
    }
    let overlay = Overlay(win);
    if SetLayeredWindowAttributes(
        win,
        transparency_key(),
        if pass { 255 } else { 78 },
        if pass { LWA_COLORKEY } else { LWA_ALPHA },
    ) == 0
    {
        return None;
    }
    Some(overlay)
}
unsafe fn draw_text(dc: HDC, a: Area, label: &str, color: SYS_COLOR_INDEX, padding: i32) {
    let face: Vec<_> = "Segoe UI".encode_utf16().chain([0]).collect();
    let font = CreateFontW(
        -a.h() / 2,
        0,
        0,
        0,
        600,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        face.as_ptr(),
    );
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, GetSysColor(color));
    let mut text: Vec<_> = label.encode_utf16().collect();
    let mut r = rect(a);
    InflateRect(&mut r, -padding, 0);
    DrawTextW(
        dc,
        text.as_mut_ptr(),
        text.len() as i32,
        &mut r,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    SelectObject(dc, old);
    DeleteObject(font);
}
unsafe fn paint(
    win: HWND,
    bounds: Area,
    frame: Area,
    tag: Option<(Area, &str)>,
    stroke: i32,
) -> bool {
    let dc = GetDC(win);
    if dc.is_null() {
        return false;
    }
    let local = |a: Area| a.shifted(-bounds.0, -bounds.1);
    let fill = |a: Area, color| FillRect(dc, &rect(local(a)), GetSysColorBrush(color));
    if tag.is_some() {
        let key = CreateSolidBrush(transparency_key());
        FillRect(dc, &rect(local(bounds)), key);
        DeleteObject(key);
    } else {
        fill(bounds, COLOR_WINDOWTEXT);
    }
    let accent = if tag.is_some() {
        COLOR_HIGHLIGHT
    } else {
        COLOR_WINDOW
    };
    let mut r = rect(local(frame));
    for _ in 0..stroke {
        FrameRect(dc, &r, GetSysColorBrush(accent));
        InflateRect(&mut r, -1, -1);
    }
    if let Some((a, label)) = tag {
        fill(a, COLOR_HIGHLIGHT);
        draw_text(dc, local(a), label, COLOR_HIGHLIGHTTEXT, a.h() / 4);
    }
    ReleaseDC(win, dc);
    ValidateRect(win, std::ptr::null());
    true
}
unsafe fn show(win: HWND, b: Area) -> bool {
    SetWindowPos(
        win,
        HWND_TOPMOST,
        b.0,
        b.1,
        b.w(),
        b.h(),
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    ) != 0
}
unsafe fn escaped() -> bool {
    GetAsyncKeyState(VK_ESCAPE as i32) < 0
}
unsafe fn pump(mut on: impl FnMut(&MSG)) {
    let mut msg: MSG = std::mem::zeroed();
    while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
        on(&msg);
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}
pub(crate) fn pick(
    drag: bool,
    cancel: &AtomicBool,
    ks: &KillSwitch,
) -> Result<((i32, i32), Option<Area>), &'static str> {
    unsafe {
        let b = screen();
        let win = overlay(b, false).ok_or("selection_unavailable")?;
        if !show(win.0, b) {
            return Err("selection_unavailable");
        }
        let start = Instant::now();
        let mut anchor = None;
        let mut released = None;
        let mut abort = false;
        let mut previous = None;
        while start.elapsed() < Duration::from_secs(30)
            && !cancel.load(Ordering::Acquire)
            && !ks.is_triggered()
            && !escaped()
        {
            // Use the overlay's client coordinates at the instant of the gesture.
            let coords=|m:&MSG| (b.0+(m.lParam as i16)as i32,b.1+((m.lParam>>16)as i16)as i32);
            pump(|m| match m.message {
                WM_LBUTTONDOWN if m.hwnd==win.0 => anchor = Some(coords(m)),
                WM_LBUTTONUP if m.hwnd==win.0 && anchor.is_some() => released = Some(coords(m)),
                WM_RBUTTONUP | WM_CANCELMODE => abort = true,
                _ => {}
            });
            if abort {
                break;
            }
            let p = released.unwrap_or(pointer()?);
            let a = anchor.unwrap_or(p);
            let frame = if drag && anchor.is_some() {
                Area(p.0.min(a.0), p.1.min(a.1), p.0.max(a.0), p.1.max(a.1))
            } else {
                Area::around(p, 22, 22)
            };
            if released.is_some() {
                drop(win);
                DwmFlush();
                return Ok(if drag {
                    (
                        (frame.0 + frame.w() / 2, frame.1 + frame.h() / 2),
                        Some(frame),
                    )
                } else {
                    (p, None)
                });
            }
            if previous != Some(frame) {
                paint(win.0, b, frame, None, 3);
                previous = Some(frame)
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        Err("cancelled")
    }
}

mod buttons;
mod walk;
use buttons::{Action, Buttons, State as ButtonState};

unsafe fn draw(
    view: &mut Option<Overlay>,
    last: &mut Option<(Area, Area)>,
    h: isize,
    p: POINT,
    frame: Area,
    label: &str,
    buttons: &mut Buttons,
    state: ButtonState,
    english: bool,
) -> Option<bool> {
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONULL), &mut mi) == 0 {
        return None;
    }
    let work = from_rect(mi.rcWork);
    let Some(r) = frame.clip(work) else {
        return None;
    };
    let width = label
        .chars()
        .map(|c| if c.is_ascii() { 9 } else { 16 })
        .sum::<i32>()
        + 28;
    let height = scale(h, 32);
    let extra = state.width(height);
    if work.w() < extra + height {
        return None;
    }
    let Some(full) = r.tag(
        work,
        (scale(h, width.clamp(90, 360)) + extra).min(work.w()),
        height,
        scale(h, 7),
    ) else {
        return None;
    };
    let tag = Area(full.0, full.1, full.2 - extra, full.3);
    let strip = Area(tag.2, full.1, full.2, full.3);
    let box_ = Area(
        r.0.min(tag.0),
        r.1.min(tag.1),
        r.2.max(tag.2),
        r.3.max(tag.3),
    );
    let first = view.is_none();
    if first {
        *view = overlay(box_, true)
    }
    let win = view.as_ref()?;
    let dirty = *last != Some((r, tag));

    if dirty {
        if !show(win.0, box_)
            || !paint(
                win.0,
                box_,
                r,
                Some((tag, label)),
                if state == ButtonState::Waiting {
                    0
                } else {
                    scale(h, 3)
                },
            )
        {
            return None;
        }
        *last = Some((r, tag));
    }
    buttons.render(strip, state, english, dirty)?;
    Some(first)
}

// The HUD edit can still have focus when the answer arrives. Never activate the target.
fn front(w: &desk::WindowInfo) -> bool {
    if w.is_foreground {
        return true;
    }
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
        pid == std::process::id()
    }
}
pub(crate) fn guide(
    args: &Value,
    hwnd: isize,
    rect: (i32, i32, i32, i32),
    pt: (i32, i32),
    gate: &ActionGate,
    ks: &KillSwitch,
    english: bool,
) -> Value {
    if args.get("guide_path").is_some() {
        return walk::start(args, hwnd, gate, ks, english);
    }
    if ["x_norm", "y_norm"].iter().any(|key| {
        !args[*key]
            .as_f64()
            .is_some_and(|v| (0.0..=1000.).contains(&v))
    }) {
        return reject("invalid_guide_point");
    }
    let Some(w) = desk::get_window_at_point(pt.0, pt.1) else {
        return reject("window_not_found");
    };
    let h = w.hwnd;
    let bounds = Area::from(w.bbox());
    if !allowed(&w, gate)
        || !front(&w)
        || !bounds.contains(pt)
        || (hwnd != 0 && (hwnd != h || bounds != rect.into()))
    {
        return reject("guide_target_changed");
    }
    let epoch = EPOCH.fetch_add(1, Ordering::AcqRel) + 1;
    let (frame, source) = if args.get("target_rect").is_some() {
        let Some(r) = explicit(args, rect.into(), pt).and_then(|r| r.clip(bounds)) else {
            return reject("invalid_target_rect");
        };
        (r, "explicit")
    } else if let Some(r) =
        crate::uia_html::guide_nodes(h, w.pid, gate).and_then(|n| target(&n, pt, bounds))
    {
        (r, "uia")
    } else {
        (
            Area::around(pt, scale(h, 92), scale(h, 40))
                .clip(bounds)
                .unwrap(),
            "point",
        )
    };
    let label = caption(args, english);
    let ks = ks.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || unsafe {
        let start = Instant::now();
        let dpi = GetDpiForWindow(h as HWND);
        let mut view: Option<Overlay> = None;
        let mut buttons = Buttons::default();
        let mut last = None;
        while EPOCH.load(Ordering::Acquire) == epoch
            && start.elapsed() < Duration::from_secs(120)
            && !escaped()
            && !ks.is_triggered()
        {
            let gate = ks.input_gate();
            let Some(now) = desk::get_window_info(Some(h)) else {
                break;
            };
            let b = Area::from(now.bbox());
            if gate.control_mode != "tutor"
                || !allowed(&now, &gate)
                || !front(&now)
                || w.pid != now.pid
                || w.title != now.title
                || bounds.w() != b.w()
                || bounds.h() != b.h()
                || GetDpiForWindow(h as HWND) != dpi
            {
                break;
            }
            let dx = b.0 - bounds.0;
            let dy = b.1 - bounds.1;
            let p = POINT {
                x: pt.0 + dx,
                y: pt.1 + dy,
            };
            pump(|m| {
                if m.message == WM_PAINT {
                    last = None
                }
            });
            if buttons.take() == Some(Action::Close) {
                break;
            }
            let Some(first) = draw(
                &mut view,
                &mut last,
                h,
                p,
                frame.shifted(dx, dy),
                &label,
                &mut buttons,
                ButtonState::Manual,
                english,
            ) else {
                break;
            };
            if first && tx.send(()).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    if rx.recv_timeout(Duration::from_millis(750)).is_err() {
        let _ = EPOCH.compare_exchange(epoch, epoch + 1, Ordering::AcqRel, Ordering::Acquire);
        return reject("guide_unavailable");
    }
    json!({"ok":true,"status":"tutor_guided","execution_status":"not_executed","guided_px":[pt.0,pt.1],"target_px":[frame.0,frame.1,frame.2,frame.3],"source":source,"waiting_for_user":true})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_secrets_block_even_at_the_edge() {
        let n = crate::uia_html::RawUiaNode {
            rect: (5, 5, 60, 30),
            name: String::new(),
            is_password: true,
            is_offscreen: false,
            control_type_id: 0,
        };
        assert!(private(std::slice::from_ref(&n), Area(59, 0, 100, 100)));
        assert!(!private(&[n], Area(60, 0, 100, 100)));
    }
    #[test]
    fn inert_hidden_overlay_never_takes_focus() {
        unsafe {
            let a = Area(0, 0, 320, 128);
            let w = overlay(a, true).unwrap();
            assert_ne!(transparency_key(), GetSysColor(COLOR_HIGHLIGHTTEXT));
            assert_ne!(transparency_key(), GetSysColor(COLOR_HIGHLIGHT));
            let style = GetWindowLongW(w.0, GWL_EXSTYLE) as u32;
            for bit in [
                WS_EX_TOOLWINDOW,
                WS_EX_TRANSPARENT,
                WS_EX_NOACTIVATE,
                WS_EX_LAYERED,
            ] {
                assert_ne!(style & bit, 0)
            }
            assert!(paint(
                w.0,
                a,
                Area(40, 60, 80, 100),
                Some((Area(10, 10, 180, 45), "1 / 3   View")),
                3
            ));
            assert_eq!(IsWindowVisible(w.0), 0);
        }
    }
}
