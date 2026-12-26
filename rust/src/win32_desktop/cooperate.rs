//! Short, optional foreground loans. No keyboard hook or recorded key stream.
use super::*;
use crate::safety::ActionRequest;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::POINT,
    Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const LIMIT_MS: u64 = 90_000;
// Only during preflight/approach. No stored positions, key identities or event stream.
thread_local! {
    static WHEEL:std::cell::Cell<Option<u32>>=const{std::cell::Cell::new(None)};
    static MOVED:std::cell::Cell<Option<u32>>=const{std::cell::Cell::new(None)};
    static DISCRETE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}
pub(super) struct MotionWatch(HHOOK);
fn motion_only(last:Option<u32>,moved:Option<u32>,discrete:bool,held:bool)->bool{
    last.is_some() && last==moved && !discrete && !held
}
impl MotionWatch {
    pub(super) fn begin() -> Self {
        unsafe extern "system" fn watch(code: i32, msg: usize, data: isize) -> isize {
            if code >= 0 && data != 0 {
                let e=&*(data as *const MSLLHOOKSTRUCT);
                if msg as u32==WM_MOUSEMOVE && e.flags & LLMHF_INJECTED == 0 {
                    MOVED.set(Some(e.time));
                } else {
                    DISCRETE.set(true);
                    if matches!(msg as u32, WM_MOUSEWHEEL | WM_MOUSEHWHEEL){ WHEEL.set(Some(e.time)); }
                }
            }
            CallNextHookEx(std::ptr::null_mut(), code, msg, data)
        }
        WHEEL.set(None);
        MOVED.set(None);
        DISCRETE.set(false);
        Self(unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(watch), std::ptr::null_mut(), 0) })
    }
    pub(super) fn only_motion(&self)->bool {
        self.pump();
        !self.0.is_null() && motion_only(input_tick(), MOVED.get(), DISCRETE.get(), activity().busy)
    }
    pub(super) fn pump(&self) {
        if !self.0.is_null() {
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                PeekMessageW(
                    &mut msg,
                    std::ptr::null_mut(),
                    WM_NULL,
                    WM_NULL,
                    PM_NOREMOVE,
                );
            }
        }
    }
}
impl Drop for MotionWatch {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                UnhookWindowsHookEx(self.0);
            }
        }
        WHEEL.set(None);
        MOVED.set(None);
        DISCRETE.set(false);
    }
}
static WAITERS: AtomicU32 = AtomicU32::new(0);
pub(crate) fn waiting() -> bool {
    WAITERS.load(Ordering::Acquire) > 0
}
struct WaitNotice;
impl Drop for WaitNotice {
    fn drop(&mut self) {
        WAITERS.fetch_sub(1, Ordering::Release);
    }
}
type Pixel = (i32, i32);
type Check<T> = Result<T, &'static str>;
fn fg() -> isize {
    unsafe { GetForegroundWindow() as isize }
}
fn monitor(p: Pixel) -> isize {
    unsafe { MonitorFromPoint(POINT { x: p.0, y: p.1 }, MONITOR_DEFAULTTONULL) as isize }
}
fn child(p: Pixel) -> isize {
    unsafe { WindowFromPoint(POINT { x: p.0, y: p.1 }) as isize }
}
fn root(h: isize) -> isize {
    unsafe { GetAncestor(h as _, GA_ROOT) as isize }
}
fn class(h: isize) -> String {
    let mut buf = [0u16; 96];
    let n = unsafe { GetClassNameW(h as _, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize]).to_ascii_lowercase()
}
fn live(w: &WindowInfo) -> bool {
    get_window_info(Some(w.hwnd)).is_some_and(|v| {
        navigation::identity(w, &v)
            && w.bbox() == v.bbox()
            && !v.is_elevated
            && w.is_minimized == v.is_minimized
    })
}
fn safe(w: &WindowInfo, gate: &ActionGate) -> Check<()> {
    if let Some(code) = navigation::obstacle(w, gate) {
        return Err(code);
    }
    if crate::uia_html::modal(w.hwnd)
        || crate::uia_html::secret_hint(&w.title)
        || crate::hitl::login_title(&w.process_name, &w.title)
        || matches!(
            w.process_name.to_ascii_lowercase().as_str(),
            "feishu.exe" | "lark.exe"
        )
    {
        return Err("denied_sensitive_input");
    }
    Ok(())
}
fn running(ks: &KillSwitch, cancel: Option<&AtomicBool>) -> Check<()> {
    if crate::input_guard::INPUT.closing() || cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
        return Err("cancelled");
    }
    if let Some(r) = crate::hitl::blocked() {
        return Err(r);
    }
    if unsafe { GetAsyncKeyState(0x1b) < 0 } {
        let _ = ks.trigger("esc_pressed");
    }
    if ks.is_triggered() {
        return Err("emergency_stopped");
    }
    Ok(())
}

/// Sample only during a pending action. No per-key history or user text.
#[derive(Default)]
struct Activity {
    busy: bool,
    typing: bool,
    button: bool,
}
fn activity() -> Activity { sampled_activity(false) }
pub(crate) fn idle_source()->bool { !activity().busy }

// A static auxiliary function-key state can outlive the device event.
// Only an explicit temporary activation may tolerate it after a full
// idle interval. Click loans still require the strict activity check.
fn static_auxiliary(activation:bool, elapsed:u64, idle:u32, touched:bool)->bool{
    activation && !touched && elapsed>=4000 && idle>=4000
}
fn sampled_activity(allow_static_auxiliary:bool) -> Activity {
    unsafe {
        let mut g: GUITHREADINFO = std::mem::zeroed();
        g.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(0, &mut g) == 0 {
            return Activity {
                busy: true,
                ..Default::default()
            };
        }
        let focus = class(g.hwndFocus as isize);
        let edit = focus == "edit" || focus.starts_with("richedit") || !g.hwndCaret.is_null();
        let down = (8..=254).any(|k| {
            let auxiliary=(VK_F17 as i32..=VK_F24 as i32).contains(&k);
            !(allow_static_auxiliary && auxiliary) && GetAsyncKeyState(k) < 0
        });
        let button = (1..=6).any(|k| GetAsyncKeyState(k) < 0);
        Activity {
            // A foreign application need not restore its child caret when
            // reactivated. Do not borrow from an active editor or composition.
            busy: edit
                || down
                || button
                || !g.hwndCapture.is_null()
                || !g.hwndMenuOwner.is_null()
                || !g.hwndMoveSize.is_null()
                || (g.flags & 0x1e) != 0
                || focus.contains("inputsite")
                || focus.contains("ime_candidate"),
            typing: edit || down,
            button,
        }
    }
}
#[derive(Default)]
struct Gap {
    last: Option<(isize, Pixel, u32)>,
    deadline: u64,
}
impl Gap {
    fn ready(
        &mut self,
        now: u64,
        front: isize,
        p: Pixel,
        tick: u32,
        idle: u32,
        a: Activity,
    ) -> bool {
        let changed = self.last.is_some_and(|(f, _, _)| f != front);
        let still_key = self
            .last
            .is_some_and(|(_, pos, t)| pos == p && t != tick && WHEEL.get() != Some(tick));
        self.last = Some((front, p, tick));
        let gap = if a.typing || still_key && !a.button {
            3500
        } else if changed || a.button {
            2000
        } else {
            1500
        };
        if changed || a.busy {
            self.deadline = self.deadline.max(now + gap);
        }
        self.deadline = self.deadline.max(now + gap.saturating_sub(idle as u64));
        !a.busy && now >= self.deadline
    }
}
/// An activation that has not been dispatched can follow a different foreground
/// owner. Never reuse this wait after button-down or an attempted activation.
pub(super) fn wait(w: &WindowInfo, ks: &KillSwitch, cancel: Option<&AtomicBool>, activation:bool) -> Check<()> {
    let start = Instant::now();
    if session::locked() { return Err("session_locked"); }
    let mut gap = Gap::default();
    let wheel = MotionWatch::begin();
    let mut next_check = 20_000;
    let first = fg();
    let mut initial_tick = None;
    let mut notice = None;
    loop {
        running(ks, cancel)?;
        wheel.pump();
        let elapsed = start.elapsed().as_millis() as u64;
        if elapsed >= next_check {
            if !live(w) {
                return Err("target_changed");
            }
            next_check += 5000;
        }
        let front = fg();
        let p = crate::guidance::pointer().map_err(|_| "input_failed")?;
        let tick = input_tick().ok_or("input_failed")?;
        let touched = *initial_tick.get_or_insert(tick) != tick;
        // Movement over a covered or visible target before activation resets the
        // quiet interval. A click, scroll, typing or changed owner still wins.
        let engaged = touched && !wheel.only_motion();
        if front == w.hwnd && (first != front || engaged) || engaged && root(child(p)) == w.hwnd {
            return Err("human_takeover");
        }
        if elapsed >= LIMIT_MS {
            return Err("paused_user_busy");
        }
        let idle=idle_since_human();
        let activity=sampled_activity(static_auxiliary(activation,elapsed,idle,touched));
        if gap.ready(elapsed, front, p, tick, idle, activity) && front != 0 {
            return if live(w) {
                Ok(())
            } else {
                Err("target_changed")
            };
        }
        if notice.is_none() && elapsed >= 200 {
            WAITERS.fetch_add(1, Ordering::Release);
            notice = Some(WaitNotice);
        }
        // Service wheel notifications without eating the caller's messages.
        unsafe {
            MsgWaitForMultipleObjectsEx(0, std::ptr::null(), 40, QS_SENDMESSAGE, 0);
        }
    }
}

struct Target<'a> {
    w: &'a WindowInfo,
    point: Pixel,
    control: isize,
    display: isize,
}
impl Target<'_> {
    fn valid(&self) -> bool {
        let h = child(self.point);
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(h as _, &mut pid);
        }
        self.display != 0
            && self.display == monitor(self.point)
            && self.control == h
            && h != 0
            && pid == self.w.pid
            && root(h) == self.w.hwnd
            && unsafe { IsWindowEnabled(h as _) != 0 }
            && live(self.w)
    }
    fn patch(&self) -> Check<Vec<u8>> {
        let (x, y) = self.point;
        if !self.valid() {
            return Err("point_occluded");
        }
        let l = (x - 192).max(self.w.left);
        let t = (y - 14).max(self.w.top);
        let b = (y + 15).min(self.w.bottom);
        let r = (x + 145).min(self.w.right);
        let (_, _, rgb) = capture_rect_rgb(l, t, r - l, b - t).map_err(|_| "target_changed")?;
        Ok(rgb)
    }
}

fn send_pair() -> Check<u32> {
    let stamp = unsafe { GetTickCount() };
    let event = |flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: stamp,
                dwExtraInfo: 0,
            },
        },
    };
    let pair = [event(MOUSEEVENTF_LEFTDOWN), event(MOUSEEVENTF_LEFTUP)];
    match unsafe { SendInput(2, pair.as_ptr(), std::mem::size_of::<INPUT>() as i32) } {
        2 => {
            LAST_AGENT_INPUT_TICK.store(stamp, Ordering::Release);
            Ok(stamp)
        }
        1 => {
            crate::input_guard::release(||send_mouse_flag(MOUSEEVENTF_LEFTUP,0));
            Err("partial_click")
        }
        _ => Err("input_failed"),
    }
}
fn list_query(h: isize, msg: u32, param: isize) -> Option<usize> {
    let mut out = 0;
    let ok = unsafe {
        SendMessageTimeoutW(
            h as _,
            msg,
            0,
            param,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            80,
            &mut out,
        )
    };
    (ok != 0).then_some(out)
}
fn list_index(h: isize) -> Option<usize> {
    list_query(h, LB_GETTOPINDEX, 0).filter(|n| *n < i32::MAX as usize)
}
// No row content crosses the process boundary. A selection that already
// existed cannot independently confirm a click.
fn new_selection(target: &Target<'_>) -> Option<usize> {
    let h = target.control;
    if class(h) != "listbox" {
        return None;
    }
    let mut pt = POINT {
        x: target.point.0,
        y: target.point.1,
    };
    if unsafe { windows_sys::Win32::Graphics::Gdi::ScreenToClient(h as _, &mut pt) } == 0
        || !(0..=32767).contains(&pt.x)
        || !(0..=32767).contains(&pt.y)
    {
        return None;
    }
    let param = pt.x as isize | ((pt.y as isize) << 16);
    let expected = list_query(h, LB_ITEMFROMPOINT, param).filter(|n| *n <= 0xffff)?;
    (list_query(h, LB_GETCURSEL, 0)? != expected).then_some(expected)
}
fn list_scroll(
    target: &Target<'_>,
    dy: i64,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Check<Value> {
    let h = target.control;
    let before = list_index(h).ok_or("target_changed")?;
    let origin = fg();
    let pos = get_cursor_pos();
    if !target.valid() || class(h) != "listbox" || dy == 0 {
        return Err("target_changed");
    }
    if origin == target.w.hwnd || root(child(pos)) == target.w.hwnd {
        return Err("human_takeover");
    }
    running(ks, cancel)?;
    let _lease = crate::input_guard::INPUT.enter().ok_or("cancelled")?;
    let command = if dy > 0 { SB_LINEDOWN } else { SB_LINEUP };
    let mut out = 0;
    let sent = unsafe {
        SendMessageTimeoutW(
            h as _,
            WM_VSCROLL,
            command as usize,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            500,
            &mut out,
        )
    };
    let verified = target.valid()
        && list_index(h).is_some_and(|n| if dy > 0 { n > before } else { n < before });
    if sent == 0 && !verified {
        return Ok(
            json!({"ok":false,"status":"scroll_unverified","do_not_replay":true,"outcome_unknown":true}),
        );
    }
    Ok(
        json!({"ok":true,"status":"ok","method":"background_list_scroll","readback_verified":verified,
        "focus_unchanged":fg()==origin,"pointer_unchanged":pos==get_cursor_pos(),"borrow_ms":0,"wait_ms":0}),
    )
}

fn allowed_navigation(class: &str, reviewed: bool) -> bool {
    reviewed
        || matches!(
            class,
            "listbox" | "systabcontrol32" | "systreeview32" | "syslistview32"
        )
}
fn borrow(
    target: &Target<'_>,
    gate: &ActionGate,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Check<Value> {
    let start = Instant::now();
    let image = target.patch()?;
    wait(target.w, ks, cancel,false)?;
    let old = get_window_info(None).ok_or("focus_lost")?;
    let focus_id = || unsafe {
        let mut g: GUITHREADINFO = std::mem::zeroed();
        g.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        (GetGUIThreadInfo(0, &mut g) != 0 && !g.hwndFocus.is_null()).then_some(g.hwndFocus)
    };
    let initial_focus = focus_id();
    let origin = get_cursor_pos();
    let tick = input_tick().ok_or("input_failed")?;
    let display = monitor(origin);
    if display == 0 || old.hwnd == target.w.hwnd || root(child(origin)) == target.w.hwnd {
        return Err("human_takeover");
    }
    let live_gate = ks.input_gate();
    if live_gate.control_mode != gate.control_mode || live_gate.wechat_mode != gate.wechat_mode {
        return Err("denied");
    }
    safe(&old, &live_gate)?;
    safe(target.w, &live_gate)?;
    let expected = new_selection(target);
    if target.patch()? != image {
        return Err("target_changed");
    }
    let _lease = crate::input_guard::INPUT.enter().ok_or("cancelled")?;
    let mut pointer = Handoff::new(ks, cancel);
    let check = |pos| -> Check<()> {
        running(ks, cancel)?;
        if activity().busy
            || fg() != old.hwnd
            || input_tick() != Some(tick)
            || idle_since_human() < 1500
            || get_cursor_pos() != pos
            || monitor(origin) != display
        {
            return Err("human_takeover");
        }
        if !target.valid() || !live(&old) {
            return Err("target_changed");
        }
        Ok(())
    };
    check(origin)?;
    let began = Instant::now();
    pointer.jump(origin, target.point)?;
    check(target.point)?;
    if initial_focus != focus_id() || !live(&old) {
        return Err("human_takeover");
    }
    let stamp = send_pair()?;
    let arrow = AiCursorOverlay::new(target.point.0, target.point.1);
    // Allow the target's window thread to handle the click. Never dispatch it again.
    let owned = || {
        input_tick() == Some(stamp)
            && get_cursor_pos() == target.point
            && running(ks, cancel).is_ok()
    };
    // A list can briefly hold capture between our own DOWN and UP. Wait for
    // the release before switching back. Real activity cancels immediately.
    let mut settled = 0;
    for _ in 0..24 {
        std::thread::sleep(Duration::from_millis(5));
        if !owned() || ![old.hwnd, target.w.hwnd].contains(&fg()) {
            break;
        }
        if fg() == target.w.hwnd && !activity().busy {
            settled += 1;
            if settled >= 2 {
                break;
            }
        } else {
            settled = 0
        }
    }
    drop(arrow);
    let mut attempted = false;
    if settled >= 2
        && fg() == target.w.hwnd
        && owned()
        && live(&old)
        && live(target.w)
        && safe(&old, gate).is_ok()
        && safe(target.w, gate).is_ok()
        && monitor(origin) == display
        && fg() == target.w.hwnd
        && owned()
    {
        attempted = true;
        unsafe {
            SetForegroundWindow(old.hwnd as _);
        }
    }
    if !owned() || held(&[]) {
        pointer.relinquish()
    }
    drop(pointer);
    for _ in 0..20 {
        if !attempted
            || fg() != target.w.hwnd
            || input_tick() != Some(stamp)
            || running(ks, cancel).is_err()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let focus = fg() == old.hwnd && live(&old);
    let returned = get_cursor_pos() == origin;
    let intervened = input_tick() != Some(stamp);
    let duration = began.elapsed().as_millis();
    let selected = !intervened
        && expected.is_some()
        && target.valid()
        && list_query(target.control, LB_GETCURSEL, 0) == expected
        && input_tick() == Some(stamp);
    let verified = selected && focus && returned;
    let handback = focus && returned && (initial_focus.is_none() || focus_id()==initial_focus);
    if focus && returned && !intervened {
        spawn_click_halo(target.point.0, target.point.1);
    }
    Ok(
        json!({"ok":true,"status":"ok","method":"borrow_click","readback_verified":verified,"wait_ms":began.duration_since(start).as_millis(),
        "borrow_ms":duration,"separate_monitor":display!=target.display,"focus_returned":focus,"keyboard_focus_returned":focus && initial_focus.is_some() && focus_id()==initial_focus,
        "pointer_returned":returned,"user_intervened":intervened,
        "selection_verified":selected,"return_unverified":!handback,"outcome_unknown":intervened || !handback,"do_not_replay":true,
        "clicked_px":[target.point.0,target.point.1]}),
    )
}

/// Explicitly bound navigation only. reviewed is supplied by the local Visit,
/// never by parsing a model's claim about consent.
pub(crate) fn perform(
    w: &WindowInfo,
    args: &Value,
    scroll: bool,
    reviewed: bool,
    gate: &ActionGate,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    let action = if scroll {
        "desktop_scroll"
    } else {
        "desktop_click"
    };
    if let Some(err) = gate.check_control_mode(action) {
        return err;
    }
    let execute = || -> Check<Value> {
        running(ks, cancel)?;
        if args["hwnd"].as_i64() != Some(w.hwnd as i64)
            || w.hwnd == 0
            || w.is_minimized
            || w.is_elevated
            || w.is_foreground
            || args["double_click"].as_bool().unwrap_or(false)
            || args["button"].as_str().unwrap_or("left") != "left"
        {
            return Err("outside_cooperation");
        }
        safe(w, gate)?;
        if !gate
            .evaluate(
                &ActionRequest {
                    channel: "desktop".into(),
                    action: action.into(),
                    origin_or_process: w.process_name.clone(),
                    window_title: w.title.clone(),
                    ..Default::default()
                },
                false,
            )
            .allowed
        {
            return Err("denied");
        }
        let coord = |name: &str| {
            args[name]
                .as_f64()
                .filter(|v| (0.0..=1000.0).contains(v))
                .ok_or("invalid_click_arguments")
        };
        let point = norm_to_screen_pixel(w.bbox(), coord("x_norm")?, coord("y_norm")?);
        let target = Target {
            w,
            point,
            control: child(point),
            display: monitor(point),
        };
        if !target.valid() {
            return Err("point_occluded");
        }
        let kind = class(target.control);
        if scroll {
            if kind != "listbox" {
                return Err("outside_cooperation");
            }
            return list_scroll(&target, args["dy"].as_i64().unwrap_or(0), ks, cancel);
        }
        if !allowed_navigation(&kind, reviewed) {
            return Err("outside_cooperation");
        }
        borrow(&target, gate, ks, cancel)
    };
    let v = match execute() {
        Ok(v) => v,
        Err("partial_click") => {
            json!({"ok":false,"status":"input_failed","completed_inputs":1,"do_not_replay":true,"outcome_unknown":true})
        }
        Err(reason) => json!({"ok":false,"status":reason}),
    };
    crate::receipt::finish(action, v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn motion_is_a_yield_only_before_dispatch() {
        assert!(motion_only(Some(20),Some(20),false,false));
        assert!(!motion_only(None,None,false,false));
        assert!(!motion_only(Some(21),Some(20),false,false));
        assert!(!motion_only(Some(20),Some(20),true,false));
        assert!(!motion_only(Some(20),Some(20),false,true));
        let mut gap=Gap::default();
        assert!(!gap.ready(0,1,(10,12),20,0,Activity::default()));
        assert!(!gap.ready(800,1,(11,12),21,0,Activity::default()));
        assert!(!gap.ready(2200,1,(11,12),21,1400,Activity::default()));
        assert!(gap.ready(2300,1,(11,12),21,1500,Activity::default()));
    }
    #[test]
    fn auxiliary_idle_only_for_quiet_activation(){
        assert!(!static_auxiliary(false,9000,9000,false));
        assert!(!static_auxiliary(true,3999,9000,false));
        assert!(!static_auxiliary(true,5000,3999,false));
        assert!(!static_auxiliary(true,9000,9000,true));
        assert!(static_auxiliary(true,4000,5000,false));
    }
    #[test]
    fn waits_through_other_work_and_tracks_latest_owner() {
        let mut g = Gap::default();
        for n in 0..125 {
            assert!(!g.ready(n * 40, 1, (n as i32, 0), n as u32, 0, Activity::default()));
        }
        assert!(!g.ready(5000, 2, (123, 25), 125, 0, Activity::default()));
        assert!(!g.ready(6999, 2, (123, 25), 125, 1999, Activity::default()));
        assert!(g.ready(7000, 2, (123, 25), 125, 2000, Activity::default()));
    }
    #[test]
    fn typing_drag_and_idle_have_distinct_gaps() {
        for (gap, typing, button) in [
            (1500, false, false),
            (2000, false, true),
            (3500, true, false),
        ] {
            let mut g = Gap::default();
            assert!(!g.ready(
                0,
                1,
                (0, 0),
                1,
                0,
                Activity {
                    busy: button,
                    typing,
                    button
                }
            ));
            assert!(!g.ready(gap - 1, 1, (0, 0), 1, gap as u32 - 1, Activity::default()));
            assert!(g.ready(gap, 1, (0, 0), 1, gap as u32, Activity::default()));
            assert!(!g.ready(
                10000,
                1,
                (0, 0),
                1,
                10000,
                Activity {
                    busy: true,
                    ..Default::default()
                }
            ));
        }
    }
    #[test]
    fn wheel_uses_motion_gap_without_shortening_editor_guard() {
        let mut g = Gap::default();
        g.ready(0, 1, (0, 0), 1, 0, Activity::default());
        WHEEL.set(Some(2));
        assert!(!g.ready(100, 1, (0, 0), 2, 0, Activity::default()));
        assert!(g.ready(1600, 1, (0, 0), 2, 1500, Activity::default()));
        assert!(!g.ready(
            2000,
            1,
            (0, 0),
            2,
            1800,
            Activity {
                typing: true,
                busy: true,
                button: false
            }
        ));
        WHEEL.set(None);
    }
    #[test]
    fn cross_screen_bounds_and_navigation_policy() {
        assert_eq!(
            norm_to_screen_pixel((-1920, 10, 0, 990), 500., 500.),
            (-961, 500)
        );
        assert!(allowed_navigation("listbox", false));
        assert!(!allowed_navigation("button", false));
        assert!(!allowed_navigation("chrome_widgetwin_1", false));
    }
}
