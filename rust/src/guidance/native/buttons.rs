//! A separate, non-activating strip. The guide frame and caption stay click-through.
use super::*;
use std::cell::Cell;
use windows_sys::Win32::UI::Input::{
    GetCurrentInputMessageSource, IMDT_MOUSE, IMDT_PEN, IMDT_TOUCH, IMDT_TOUCHPAD, IMO_HARDWARE,
    INPUT_MESSAGE_SOURCE,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Assist,
    Cancel,
    Close,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    Manual,
    Waiting,
    Offer,
    Confirm,
    Pending,
}

impl State {
    pub fn width(self, height: i32) -> i32 {
        if matches!(self, Self::Manual | Self::Waiting) {
            height
        } else {
            height * 4
        }
    }
    fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Manual | Self::Waiting, _) => "",
            (Self::Offer, true) => "Click for me",
            (Self::Offer, false) => "帮我点",
            (Self::Confirm, true) => "Click once",
            (Self::Confirm, false) => "确认代点",
            (Self::Pending, true) => "Cancel",
            (Self::Pending, false) => "取消代点",
        }
    }
    fn hit(self, b: Area, pt: (i32, i32)) -> Option<Action> {
        if !b.contains(pt) {
            return None;
        }
        Some(if pt.0 >= b.2 - b.h() {
            Action::Close
        } else if self == Self::Pending {
            Action::Cancel
        } else {
            Action::Assist
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Gesture {
    down: Option<(HWND, Action, u32)>,
    ready: Option<(HWND, Action, u32)>,
}
impl Gesture {
    fn event(&mut self, win: HWND, down: bool, action: Option<Action>, now: u32, hardware: bool) {
        let previous = self.down.take();
        self.ready = None;
        let Some(a) = action.filter(|_| hardware) else {
            return;
        };
        if down {
            self.down = Some((win, a, now));
        } else if previous.is_some_and(|(h, b, t)| h == win && b == a && now.wrapping_sub(t) < 1500)
        {
            self.ready = Some((win, a, now))
        }
    }
}
// One message loop per guide. Never trust a forwarded WM_COMMAND or a posted click.
thread_local! {
    static GESTURE:Cell<Gesture>=Cell::new(Gesture::default());
}
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_CANCELMODE | WM_DESTROY => {
            GESTURE.set(Gesture::default());
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            let mut source: INPUT_MESSAGE_SOURCE = std::mem::zeroed();
            let human = GetCurrentInputMessageSource(&mut source) != 0
                && source.originId == IMO_HARDWARE
                && matches!(
                    source.deviceType,
                    IMDT_MOUSE | IMDT_TOUCHPAD | IMDT_TOUCH | IMDT_PEN
                );
            let mut r = std::mem::zeroed();
            GetClientRect(hwnd, &mut r);
            let local = (l as i16 as i32, (l >> 16) as i16 as i32);
            let state = if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 1 {
                State::Pending
            } else {
                State::Offer
            };
            let mut g = GESTURE.get();
            g.event(
                hwnd,
                msg == WM_LBUTTONDOWN,
                state.hit(from_rect(r), local),
                GetMessageTime() as u32,
                human,
            );
            GESTURE.set(g);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

#[derive(Default)]
pub(super) struct Buttons {
    window: Option<Overlay>,
    layout: Option<(Area, State)>,
    hot: Option<Action>,
    countdown: Option<Instant>,
    remaining: i32,
}
impl Buttons {
    pub fn hwnd(&self) -> Option<HWND> {
        self.window.as_ref().map(|w| w.0)
    }
    pub fn clear(&mut self) {
        *self = Self::default()
    }
    pub unsafe fn take(&self) -> Option<Action> {
        let mut g = GESTURE.get();
        let (win, action, time) = g.ready.take()?;
        GESTURE.set(g);
        let (area, state) = self.layout?;
        let pt = pointer().ok()?;
        (win == self.window.as_ref()?.0
            && desk::idle_clock().0.wrapping_sub(time) < 600
            && state.hit(area, pt) == Some(action)
            && WindowFromPoint(POINT { x: pt.0, y: pt.1 }) == win)
            .then_some(action)
    }
    pub unsafe fn render(&mut self, area: Area, state: State, en: bool, dirty: bool) -> Option<()> {
        let changed = self.layout != Some((area, state));
        let hot = pointer().ok().and_then(|pt| state.hit(area, pt));
        if changed {
            self.countdown = (state == State::Pending).then(Instant::now)
        }
        let remaining = self.countdown.map_or(0, |start| {
            15 - (start.elapsed().as_millis() / 100).min(15) as i32
        });
        if !changed && !dirty && self.hot == hot && self.remaining == remaining {
            return Some(());
        }
        if self.window.is_none() {
            let class: Vec<_> = "BobPilot.GuideButtons".encode_utf16().chain([0]).collect();
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.hInstance = GetModuleHandleW(std::ptr::null());
            wc.lpfnWndProc = Some(procedure);
            wc.lpszClassName = class.as_ptr();
            wc.hCursor = LoadCursorW(null_mut(), IDC_HAND);
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                area.0,
                area.1,
                area.w(),
                area.h(),
                null_mut(),
                null_mut(),
                wc.hInstance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return None;
            }
            SetWindowDisplayAffinity(hwnd, 0x11);
            self.window = Some(Overlay(hwnd));
        }
        let hwnd = self.window.as_ref()?.0;
        if changed {
            GESTURE.set(Gesture::default());
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (state == State::Pending) as isize);
            if !show(hwnd, area) {
                return None;
            }
        }
        self.layout = Some((area, state));
        self.hot = hot;
        self.remaining = remaining;
        let dc = GetDC(hwnd);
        if dc.is_null() {
            return None;
        }
        let h = area.h();
        let right = area.w();
        let button = |a: Area, text: &str, hover: bool| {
            let (bg, fg) = if hover {
                (COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT)
            } else {
                (COLOR_BTNFACE, COLOR_BTNTEXT)
            };
            FillRect(dc, &rect(a), GetSysColorBrush(bg));
            draw_text(dc, a, text, fg, if text == "×" { 0 } else { h / 10 });
        };
        if right > h {
            button(
                Area(0, 0, right - h, h),
                state.label(en),
                matches!(hot, Some(Action::Assist | Action::Cancel)),
            );
        }
        button(
            Area(right - h, 0, right, h),
            "×",
            hot == Some(Action::Close),
        );
        if right > h {
            FillRect(
                dc,
                &rect(Area(right - h, h / 4, right - h + 1, h * 3 / 4)),
                GetSysColorBrush(COLOR_BTNSHADOW),
            );
        }
        if remaining > 0 {
            let color = if hot == Some(Action::Cancel) {
                COLOR_HIGHLIGHTTEXT
            } else {
                COLOR_HIGHLIGHT
            };
            FillRect(
                dc,
                &rect(Area(
                    0,
                    h - (h / 12).max(2),
                    (right - h) * remaining / 15,
                    h,
                )),
                GetSysColorBrush(color),
            );
        }
        ReleaseDC(hwnd, dc);
        ValidateRect(hwnd, std::ptr::null());
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_click_requires_same_button_real_source_and_fresh_release() {
        let win = null_mut();
        let mut g = Gesture::default();
        for (to, t, hardware) in [
            (Action::Close, 30, true),
            (Action::Assist, 2100, true),
            (Action::Assist, 30, false),
        ] {
            g.event(win, true, Some(Action::Assist), 10, true);
            g.event(win, false, Some(to), t, hardware);
            assert!(g.ready.is_none())
        }
        g.event(win, true, Some(Action::Assist), 10, true);
        g.event(win, false, Some(Action::Assist), 30, true);
        assert_eq!(g.ready.unwrap().1, Action::Assist);
        let b = Area(-220, 20, -92, 52);
        assert_eq!(State::Offer.hit(b, (-170, 40)), Some(Action::Assist));
        assert_eq!(State::Pending.hit(b, (-170, 40)), Some(Action::Cancel));
        assert_eq!(State::Offer.hit(b, (-104, 40)), Some(Action::Close));
        assert_eq!(State::Offer.hit(b, (-92, 40)), None);
    }
}
