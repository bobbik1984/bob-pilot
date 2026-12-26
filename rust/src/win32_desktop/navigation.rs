//! P14. Focus may fall back to one verified shell path. Never replay the business action.
use super::*;
use crate::safety::ActionRequest;
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
pub(crate) mod search;
mod taskbar;

pub(crate) fn identity(a: &WindowInfo, b: &WindowInfo) -> bool {
    a.hwnd == b.hwnd
        && a.pid != 0
        && a.pid == b.pid
        && a.process_name == b.process_name
        && a.title == b.title
}
fn matches_now(w: &WindowInfo) -> bool {
    get_window_info(Some(w.hwnd)).is_some_and(|v| identity(w, &v) && !v.is_elevated)
}
pub(crate) fn obstacle(w: &WindowInfo, gate: &ActionGate) -> Option<&'static str> {
    if w.hwnd == 0 || w.pid == 0 || w.process_name.is_empty() {
        return Some("process_unverified");
    }
    if w.pid == std::process::id() {
        return Some("self_window");
    }
    if w.is_elevated {
        return Some(if query_process_info(w.pid).1 == Some(true) {
            "elevated_window_uipi"
        } else {
            "process_unverified"
        });
    }
    if gate
        .is_privacy_blacklisted(&w.process_name, &w.title)
        .is_some()
    {
        return Some("privacy_blacklist");
    }
    let decision = gate.evaluate(
        &ActionRequest {
            channel: "desktop".into(),
            action: "focus_window".into(),
            origin_or_process: w.process_name.clone(),
            window_title: w.title.clone(),
            ..Default::default()
        },
        false,
    );
    (!decision.allowed).then_some("denied")
}
fn eligible(w: &WindowInfo, gate: &ActionGate) -> bool {
    obstacle(w, gate).is_none() && gate.check_control_mode("desktop_focus_window").is_none()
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
        match wait_for_idle_during(ks, cancel, 0, expected, None) {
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
        observation.check_activity(ks, cancel, |fg| [0,old,w.hwnd].contains(&fg))?;
        let fg = foreground();
        if observation.sample(
            fg == w.hwnd && settled(w),
            fg == 0 || fg == old || fg == w.hwnd,
        ) && !observation.foreign {
            return Ok(true);
        }
        if observation.foreign { return Err("focus_lost".into()); }
        if start.elapsed() >= Duration::from_millis(ms) {
            return Ok(false);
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
    // Poll only. A delayed desktop transition must not cause a second
    // activation request or an early taskbar toggle.
    watch(w, old, ks, cancel, 1400)
}

fn restore_for_read(
    w: &WindowInfo,
    prev: isize,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
    trace: &mut Value,
) -> Result<bool, String> {
    let _lease = crate::input_guard::INPUT.enter().ok_or("cancelled")?;
    wait_for_user_idle(ks, cancel, 0)?;
    if !matches_now(w) || foreground() != prev || unsafe { IsIconic(w.hwnd as _) == 0 } {
        return Err("target_changed".into());
    }
    trace["method"] = json!("show_no_activate");
    if unsafe { ShowWindowAsync(w.hwnd as _, SW_SHOWNOACTIVATE) == 0 } {
        return Err("window_minimized".into());
    }
    trace["restore_requested"] = json!(true);
    let start = Instant::now();
    loop {
        wait_for_user_idle(ks, cancel, 0)?;
        if !matches_now(w) || ![prev, w.hwnd, 0].contains(&foreground()) {
            return Err("target_changed".into());
        }
        if settled(w) {
            return watch(w, prev, ks, cancel, 220);
        }
        if unsafe { IsIconic(w.hwnd as _) == 0 && IsWindowVisible(w.hwnd as _) != 0 }
            || start.elapsed() >= Duration::from_millis(650)
        {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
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
    restored_minimized: bool,
    browser_owner: Option<WindowInfo>,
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
    let hint = HUD_ORIGIN.with(|h| h.borrow().clone());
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
        // A broken chain cannot nominate a new foreground owner.
        return None;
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
// Follow only a proven direct child. Never take foreground or change permissions.
pub(crate) fn follow_child(parent:&WindowInfo, child:&WindowInfo, gate:&ActionGate) {
    BACK.with(|b| {
        let mut entry=b.borrow_mut();
        let Some(p)=entry.as_mut() else { return };
        if p.browser_owner.is_none() && !p.restored_minimized && identity(&p.target,parent)
            && matches_now(parent) && settled(child) && eligible(child,gate)
            && unchanged(p.tick,input_tick(),LAST_AGENT_INPUT_TICK.load(Ordering::Acquire)) {
            p.target=child.clone();
        }
    });
}
pub(crate) fn own_tick() -> Option<u32> {
    input_tick().filter(|&n| n!=0 && n==LAST_AGENT_INPUT_TICK.load(Ordering::Acquire))
}
fn unchanged(saved: u32, now: Option<u32>, agent: u32) -> bool {
    now.is_some_and(|n| n == saved || (agent != 0 && n == agent))
}
impl ReturnPoint {
    fn still_visiting(&self, gate: &ActionGate) -> bool {
        settled(&self.target)
            && eligible(&self.target, gate)
            && self.browser_owner.as_ref().is_none_or(|owner| {
                matches_now(owner)
                    && eligible(owner, gate)
                    && search::owned_surface(&self.target, owner)
            })
    }
}
fn restore(hwnd: isize, gate: &ActionGate, ks: &KillSwitch, cancel: Option<&AtomicBool>) -> Value {
    let Some(p) = BACK.with(|b| b.take()) else {
        return crate::hitl::reject("target_changed");
    };
    if p.target.hwnd == hwnd && settled(&p.old) && eligible(&p.old, gate) {
        return json!({"ok":true,"status":"ok","method":"already_returned","foreground_confirmed":true});
    }
    let reason = if p.target.hwnd != hwnd || !p.still_visiting(gate) {
        Some("visited_window_changed")
    } else if !eligible(&p.old, gate) {
        Some("policy_denied")
    } else if !matches_now(&p.old) || unsafe { IsIconic(p.old.hwnd as _) != 0 } {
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
    if !p.still_visiting(gate)
        || !matches_now(&p.old)
        || unsafe { IsIconic(p.old.hwnd as _) != 0 }
        || !unchanged(
            p.tick,
            input_tick(),
            LAST_AGENT_INPUT_TICK.load(Ordering::Acquire),
        )
    {
        return crate::hitl::reject("target_changed");
    }
    let mut trace = json!({"hwnd":p.old.hwnd,"restoring":true});
    let mut outcome = native(&p.old, hwnd, ks, cancel, &mut trace);
    // If the OS declined activation, undo only our own temporary restore.
    // Windows decides who becomes active. Never force a second switch.
    if matches!(outcome, Ok(false))
        && p.restored_minimized
        && trace["set_foreground_returned"] == false
        && wait_for_user_idle(ks, cancel, 0).is_ok()
        && settled(&p.target)
        && eligible(&p.target, gate)
        && matches_now(&p.old)
        && unchanged(
            p.tick,
            input_tick(),
            LAST_AGENT_INPUT_TICK.load(Ordering::Acquire),
        )
    {
        if let Some(_lease) = crate::input_guard::INPUT.enter() {
            if unsafe { ShowWindowAsync(hwnd as _, SW_MINIMIZE) != 0 } {
                trace["method"] = json!("undo_temporary_restore");
                outcome = watch(&p.old, hwnd, ks, cancel, 650);
            }
        }
    }
    match outcome {
        Ok(ok) => {
            trace["ok"] = json!(ok);
            trace["foreground_confirmed"] = json!(ok);
            if !ok {
                trace["return_reason"] = json!(if trace["set_foreground_returned"]==false {
                    "activation_declined"
                } else { "focus_unverified" });
                trace["next_action"] = json!("leave_focus_with_user");
            }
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
    if args["hwnd"].as_i64() != Some(w.hwnd as i64) {
        return crate::hitl::reject("target_changed");
    }
    if let Some(r) = gate.check_control_mode("desktop_focus_window") {
        return r;
    }
    if let Some(code) = obstacle(w, gate) {
        return crate::hitl::reject(code);
    }

    if session::locked() { return crate::hitl::reject("session_locked"); }
    if args["restore_previous"] == true {
        return restore(w.hwnd, gate, ks, cancel);
    }
    let start = Instant::now();
    let target = crate::hitl::hash((w.hwnd, w.pid, &w.process_name, &w.title));
    let task = crate::hitl::current();
    let preflight = if args["temporary"] == true && !w.is_foreground && args["taskbar_only"] != true {
        cooperate::wait(w,ks,cancel,true).map_err(str::to_owned)
    } else {wait_for_user_idle(ks, cancel, 6000)};
    if let Err(s) = preflight {
        let mut result = crate::hitl::reject(&s);
        if matches!(s.as_str(), "paused_user_busy" | "focus_lost" | "human_takeover") {
            if let Some(t) = &task {
                t.focus_preflight(target, false);
            }
            result["phase"] = json!("before_activation");
        }
        return result;
    }
    if args["temporary"]==true && ks.input_gate().control_mode!=gate.control_mode {
        return crate::hitl::reject("denied");
    }
    if !matches_now(w) || task.as_ref().is_some_and(|t| !t.focus_preflight(target, true)) {
        return crate::hitl::reject("target_changed");
    }
    if let Some(t) = task {
        t.bind(crate::hitl::Surface::Native(w.hwnd, w.pid));
    }
    let old = get_window_info(None);
    let prev = old.as_ref().map_or(0, |v| v.hwnd);
    let mut trace = json!({"ok":false,"hwnd":w.hwnd,"status":"focus_not_confirmed","was_minimized":w.is_minimized});
    trace["preflight_ms"] = json!(start.elapsed().as_millis() as u64);
    let via_shell = args["taskbar_only"] == true;
    if via_shell && args["taskbar_fallback"] != true {
        return crate::hitl::reject("invalid_taskbar_request");
    }
    let initial_tick = input_tick();
    let origin = if args["temporary"] == true && prev != w.hwnd {
        first_origin(old, gate)
    } else {
        None
    };
    // A window-bound read only needs pixels. Never toggle Explorer, activate
    // the app or retry a foreground write just because WGC needs a surface.
    let background_read = w.is_minimized
        && args["read_only_restore"] == true
        && args["temporary"] == true
        && !via_shell
        && prev != w.hwnd;
    let mut result = if background_read {
        restore_for_read(w, prev, ks, cancel, &mut trace)
    } else if via_shell && prev != w.hwnd {
        Ok(false)
    } else {
        native(w, prev, ks, cancel, &mut trace)
    };
    // A refused foreground request can still leave a healthy window covered.
    // Use only its verified root. No descendant search, no synthetic click.
    if matches!(result, Ok(false)) && !via_shell && !background_read &&
        !w.is_minimized && args["read_only_restore"]!=true && prev!=0 && prev!=w.hwnd &&
        foreground()==prev && matches_now(w) && initial_tick.is_some() && input_tick()==initial_tick {
        let valid=|| foreground()==prev && input_tick()==initial_tick && matches_now(w)
            && eligible(w,&ks.input_gate()) && wait_for_user_idle(ks,cancel,0).is_ok();
        let pointer_before=get_cursor_pos();
        if valid() && crate::uia_html::try_root_activation(w,&valid) {
            trace["method"]=json!("uia_window_root");
            // Some providers change the OS input timestamp while taking focus.
            // Never claim that input as ours. Yield for a full idle gap on the
            // verified target. Any subsequent input or transition aborts.
            let after=input_tick();
            if initial_tick!=after {
                trace["requires_fresh_observation"]=json!(true);
                let start=Instant::now();
                while start.elapsed()<Duration::from_millis(1550) {
                    if cancel.is_some_and(|c|c.load(Ordering::Acquire)) || ks.is_triggered()
                        || crate::hitl::blocked().is_some() || held(&[]) || after.is_none()
                        || after!=input_tick() || get_cursor_pos()!=pointer_before
                        || foreground()!=w.hwnd || !matches_now(w) {
                        clear();
                        return crate::hitl::reject(if session::locked() {"session_locked"} else {"human_takeover"})
                    }
                    std::thread::sleep(Duration::from_millis(35));
                }
            }
            result=watch(w,prev,ks,cancel,1000);
            // Even a timeout from a provider is not proof that focus was never sent.
            if matches!(result,Ok(false)) { result=Err("focus_not_confirmed".into()); }
        }
    }
    // Restoration and foreground ownership are independent. Do not toggle an
    // already restored taskbar button just to read a window-bound WGC frame.
    let restored = matches!(result, Ok(false))
        && trace["restore_requested"] == true
        && get_window_info(Some(w.hwnd)).is_some_and(|v| {
            identity(w, &v)
                && !v.is_minimized
                && !v.is_elevated
                && unsafe { IsWindowVisible(w.hwnd as _) != 0 }
        });
    trace["window_restored"] = json!(restored || (matches!(result, Ok(true)) && w.is_minimized));
    if matches!(result, Ok(false))
        && !background_read
        && !(restored && args["read_only_restore"] == true)
        && args["taskbar_fallback"] == true
        && prev != 0
        && foreground() == prev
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
                if let (Some(old), Some(tick)) = (origin, initial_tick) {
                    if unchanged(
                        tick,
                        input_tick(),
                        LAST_AGENT_INPUT_TICK.load(Ordering::Acquire),
                    ) && !identity(&old, w)
                        && eligible(&old, gate)
                        && matches_now(&old)
                    {
                        BACK.with(|b| {
                            b.replace(Some(ReturnPoint {
                                old,
                                target: w.clone(),
                                browser_owner: None,
                                restored_minimized: w.is_minimized
                                    && trace["restore_requested"] == true,
                                tick,
                            }))
                        });
                        trace["return_saved"] = json!(true);
                    }
                }
            }
        }
        Ok(false) => {
            if restored && args["read_only_restore"] == true {
                trace["ok"]=json!(true);
                trace["status"]=json!("restored_for_read");
                trace["foreground_confirmed"]=json!(false);
                trace["next_action"] = json!("read_same_window_only");
                trace["duration_ms"] = json!(start.elapsed().as_millis() as u64);
                // The previous visit still owns the foreground, if there was one.
                return trace;
            }
            if background_read {
                clear();
                trace["status"] = json!("window_minimized");
                return trace;
            }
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
