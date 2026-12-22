//! P14. Focus may fall back to one verified shell path. Never replay the business action.
use super::*;
use crate::safety::ActionRequest;
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
mod taskbar;

fn identity(a: &WindowInfo, b: &WindowInfo) -> bool {
    a.hwnd == b.hwnd
        && a.pid != 0
        && a.pid == b.pid
        && a.process_name == b.process_name
        && a.title == b.title
}
fn matches_now(w: &WindowInfo) -> bool {
    get_window_info(Some(w.hwnd)).is_some_and(|v| identity(w, &v) && !v.is_elevated)
}
fn eligible(w: &WindowInfo, gate: &ActionGate) -> bool {
    w.hwnd != 0
        && !w.process_name.is_empty()
        && w.pid != std::process::id()
        && !w.is_elevated
        && gate.check_control_mode("desktop_focus_window").is_none()
        && gate
            .evaluate(
                &ActionRequest {
                    channel: "desktop".into(),
                    action: "focus_window".into(),
                    origin_or_process: w.process_name.clone(),
                    window_title: w.title.clone(),
                    ..Default::default()
                },
                false,
            )
            .allowed
}
fn foreground() -> isize {
    unsafe { GetForegroundWindow() as isize }
}
fn settled(w: &WindowInfo) -> bool {
    foreground() == w.hwnd && matches_now(w) && unsafe { IsIconic(w.hwnd as _) == 0 }
}
#[derive(Default)]
struct Observation {
    foreign: bool,
    consecutive: u8,
}
impl Observation {
    fn check_activity(
        &mut self,
        ks: &KillSwitch,
        cancel: Option<&AtomicBool>,
        expected: impl Fn(isize) -> bool,
    ) -> Result<(), String> {
        match wait_for_idle_during(ks, cancel, 0, expected) {
            // A transition *during* an activation request may change foreground.
            // Still refuse input, cancellation and stop. Only observe until stable.
            Err(s) if s == "focus_lost" => {
                self.foreign = true;
                wait_for_user_idle(ks, cancel, 0)
            }
            other => other,
        }
    }

    fn sample(&mut self, target: bool, expected_transition: bool) -> bool {
        self.foreign |= !expected_transition;
        self.consecutive = if target {
            self.consecutive.saturating_add(1)
        } else {
            0
        };
        self.consecutive >= 3
    }
}

fn watch(
    w: &WindowInfo,
    old: isize,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
    ms: u64,
) -> Result<bool, String> {
    let start = Instant::now();
    let mut observation = Observation::default();
    loop {
        observation.check_activity(ks, cancel, |_| false)?;
        let fg = foreground();
        if observation.sample(
            fg == w.hwnd && settled(w),
            fg == 0 || fg == old || fg == w.hwnd,
        ) {
            return Ok(true);
        }
        if start.elapsed() >= Duration::from_millis(ms) {
            return if observation.foreign {
                Err("focus_lost".into())
            } else {
                Ok(false)
            };
        }
        std::thread::sleep(Duration::from_millis(35));
    }
}
fn native(
    w: &WindowInfo,
    old: isize,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
    trace: &mut Value,
) -> Result<bool, String> {
    if w.is_elevated {
        return Err("elevated_window_uipi".into());
    }
    if !matches_now(w) || foreground() != old {
        return Err("target_changed".into());
    }
    if settled(w) {
        trace["method"] = json!("already_foreground");
        return Ok(true);
    }
    let _lease = crate::input_guard::INPUT.enter().ok_or("cancelled")?;
    if w.is_minimized {
        unsafe {
            ShowWindowAsync(w.hwnd as _, SW_RESTORE);
        }
        trace["restore_requested"] = json!(true);
        if watch(w, old, ks, cancel, 220)? {
            trace["method"] = json!("restore");
            return Ok(true);
        }
    }
    wait_for_user_idle(ks, cancel, 0)?;
    if !matches_now(w) || ![old, w.hwnd].contains(&foreground()) {
        return Err("target_changed".into());
    }
    trace["method"] = json!("native");
    trace["set_foreground_returned"] = json!(unsafe { SetForegroundWindow(w.hwnd as _) != 0 });
    watch(w, old, ks, cancel, 650)
}

pub(super) fn native_only(
    hwnd: isize,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Result<(), Value> {
    let w = get_window_info(Some(hwnd))
        .filter(|w| w.hwnd == hwnd)
        .ok_or_else(|| json!({"ok":false,"status":"window_not_found"}))?;
    let mut trace = json!({"ok":false,"status":"focus_not_confirmed"});
    match native(&w, foreground(), ks, cancel, &mut trace) {
        Ok(true) => Ok(()),
        Ok(false) => Err(trace),
        Err(s) => Err(crate::hitl::reject(&s)),
    }
}

#[derive(Clone)]
struct ReturnPoint {
    old: WindowInfo,
    target: WindowInfo,
    tick: u32,
}
thread_local! {
    static BACK:RefCell<Option<ReturnPoint>>=const{RefCell::new(None)};
    static HUD_ORIGIN:RefCell<Option<(isize,WindowInfo)>>=const{RefCell::new(None)};
}
// Supplied only by the native HUD worker, never by tool arguments.
pub(crate) fn bind_hud_origin(origin: Option<(isize, WindowInfo)>) {
    HUD_ORIGIN.with(|h| h.replace(origin));
}
fn first_origin(old: Option<WindowInfo>, gate: &ActionGate) -> Option<WindowInfo> {
    let old = old?;
    let hint = HUD_ORIGIN.with(|h| h.take());
    if let Some(p) = BACK.with(|b| b.borrow().clone()) {
        if identity(&p.target, &old)
            && unchanged(
                p.tick,
                input_tick(),
                LAST_AGENT_INPUT_TICK.load(Ordering::Acquire),
            )
        {
            return Some(p.old);
        }
    }
    if old.pid == std::process::id() {
        return hint
            .filter(|(host, w)| *host == old.hwnd && eligible(w, gate) && matches_now(w))
            .map(|(_, w)| w);
    }
    eligible(&old, gate).then_some(old)
}
pub(crate) fn clear() {
    BACK.with(|b| b.take());
    bind_hud_origin(None);
}
fn unchanged(saved: u32, now: Option<u32>, agent: u32) -> bool {
    now.is_some_and(|n| n == saved || (agent != 0 && n == agent))
}
fn restore(hwnd: isize, gate: &ActionGate, ks: &KillSwitch, cancel: Option<&AtomicBool>) -> Value {
    let Some(p) = BACK.with(|b| b.take()) else {
        return crate::hitl::reject("target_changed");
    };
    let reason = if p.target.hwnd != hwnd || !settled(&p.target) {
        Some("visited_window_changed")
    } else if !eligible(&p.old, gate) {
        Some("policy_denied")
    } else if !matches_now(&p.old) {
        Some("origin_changed")
    } else if !unchanged(
        p.tick,
        input_tick(),
        LAST_AGENT_INPUT_TICK.load(Ordering::Acquire),
    ) {
        Some("user_input")
    } else {
        None
    };
    if let Some(reason) = reason {
        let mut denied = crate::hitl::reject("target_changed");
        denied["return_reason"] = json!(reason);
        return denied;
    }
    if let Err(s) = wait_for_user_idle(ks, cancel, 0) {
        return crate::hitl::reject(&s);
    }
    if !settled(&p.target)
        || !matches_now(&p.old)
        || !unchanged(
            p.tick,
            input_tick(),
            LAST_AGENT_INPUT_TICK.load(Ordering::Acquire),
        )
    {
        return crate::hitl::reject("target_changed");
    }
    let mut trace = json!({"hwnd":p.old.hwnd,"restoring":true});
    match native(&p.old, hwnd, ks, cancel, &mut trace) {
        Ok(ok) => {
            trace["ok"] = json!(ok);
            trace["status"] = json!(if ok { "ok" } else { "focus_not_confirmed" });
            trace
        }
        Err(e) => crate::hitl::reject(&e),
    }
}
pub(crate) fn finish(root: &std::path::Path, cancel: &AtomicBool) -> Option<Value> {
    bind_hud_origin(None);
    let hwnd = BACK.with(|b| b.borrow().as_ref().map(|p| p.target.hwnd))?;
    let gate = ActionGate::from_state_root(root);
    let ks = KillSwitch::new(root);
    let lock = crate::safety::DesktopWriterLock::new(root);
    let result = match lock.try_acquire("focus_window") {
        Ok(_lease) => restore(hwnd, &gate, &ks, Some(cancel)),
        Err(_) => crate::hitl::reject("desktop_busy"),
    };
    clear();
    Some(result)
}

pub(crate) fn focus(
    w: &WindowInfo,
    args: &Value,
    gate: &ActionGate,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    if args["hwnd"].as_i64() != Some(w.hwnd as i64) || !eligible(w, gate) {
        return crate::hitl::reject("denied");
    }
    if args["restore_previous"] == true {
        return restore(w.hwnd, gate, ks, cancel);
    }
    let start = Instant::now();
    if let Err(s) = wait_for_user_idle(ks, cancel, 6000) {
        return crate::hitl::reject(&s);
    }
    let old = get_window_info(None);
    let prev = old.as_ref().map_or(0, |v| v.hwnd);
    let mut trace = json!({"ok":false,"hwnd":w.hwnd,"status":"focus_not_confirmed","was_minimized":w.is_minimized});
    let via_shell = args["taskbar_only"] == true;
    if via_shell && args["taskbar_fallback"] != true {
        return crate::hitl::reject("denied");
    }
    let origin = if args["temporary"] == true && prev != w.hwnd {
        first_origin(old, gate)
    } else {
        None
    };
    let mut result = if via_shell && prev != w.hwnd {
        Ok(false)
    } else {
        native(w, prev, ks, cancel, &mut trace)
    };
    if matches!(result, Ok(false))
        && args["taskbar_fallback"] == true
        && prev != 0
        && foreground() == prev
        && !crate::uia_html::is_uia_forbidden_process(&w.process_name)
        && matches_now(w)
    {
        result = taskbar::activate(w, prev, gate, ks, cancel, &mut trace);
    }
    match result {
        Ok(true) => {
            trace["ok"] = json!(true);
            trace["status"] = json!("ok");
            if args["temporary"] != true {
                clear();
            } else if prev != w.hwnd {
                clear();
                if let (Some(old), Some(tick)) = (origin, input_tick()) {
                    if !identity(&old, w) && eligible(&old, gate) && matches_now(&old) {
                        BACK.with(|b| {
                            b.replace(Some(ReturnPoint {
                                old,
                                target: w.clone(),
                                tick,
                            }))
                        });
                        trace["return_saved"] = json!(true);
                    }
                }
            }
        }
        Ok(false) => {
            trace["next_action"] = json!("wait_for_user_activation");
            if matches_now(w) && wait_for_user_idle(ks, cancel, 0).is_ok() {
                let f = FLASHWINFO {
                    cbSize: std::mem::size_of::<FLASHWINFO>() as _,
                    hwnd: w.hwnd as _,
                    dwFlags: FLASHW_TRAY,
                    uCount: 2,
                    dwTimeout: 0,
                };
                unsafe {
                    FlashWindowEx(&f);
                }
                trace["attention_requested"] = json!(true);
            }
        }
        Err(e) => trace["status"] = json!(e),
    }
    if trace["ok"] != true {
        // A partial or unconfirmed visit cannot authorize a later return.
        clear();
    }
    trace["duration_ms"] = json!(start.elapsed().as_millis() as u64);
    trace
}

#[test]
fn shell_transition_needs_two_known_owners() {
    let expected = |hwnd| [0, 1, 2].contains(&hwnd);
    assert!(!unexpected_switch(1, 2, &expected));
    assert!(!unexpected_switch(0, 2, &expected));
    assert!(unexpected_switch(1, 3, &expected));
    assert!(unexpected_switch(3, 2, &expected));
    assert!(unexpected_switch(1, 2, &|_| false));
    assert!(!unexpected_switch(2, 2, &|_| false));
}

#[test]
fn restoration_yields_to_input() {
    assert!(unchanged(42, Some(42), 0));
    assert!(unchanged(42, Some(49), 49));
    assert!(!unchanged(42, Some(51), 49));
    assert!(!unchanged(42, None, 0));
}
