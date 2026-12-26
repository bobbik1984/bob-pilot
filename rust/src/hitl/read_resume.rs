//! A missing field snapshot must never unlock another write. A HUD message
//! review can instead end with a fresh, window-bound visual observation.
use super::*;
use crate::uia_html::{modal, secret_hint};
use crate::win32_desktop::{get_window_info, WindowInfo};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Pin {
    pub hwnd: isize,
    pid: u32,
    identity: u64,
}

impl Pin {
    fn from_window(w: &WindowInfo, gate: &ActionGate) -> Option<Self> {
        if w.pid == 0
            || w.pid == std::process::id()
            || w.hwnd <= 0
            || w.is_minimized
            || w.is_elevated
            || w.process_name.is_empty()
            || w.title.trim().is_empty()
            || browser_process(&w.process_name)
            || secret_hint(&w.title)
            || matches!(
                w.process_name.to_ascii_lowercase().as_str(),
                "feishu.exe" | "lark.exe"
            )
            || gate
                .is_privacy_blacklisted(&w.process_name, &w.title)
                .is_some()
        {
            return None;
        }
        Some(Self {
            hwnd: w.hwnd,
            pid: w.pid,
            identity: hash((&w.process_name, &w.title)),
        })
    }

    fn live(hwnd: isize, gate: &ActionGate) -> Option<Self> {
        let w = get_window_info(Some(hwnd))?;
        if modal(hwnd)
            || unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd as _) == 0
            }
        {
            return None;
        }
        Self::from_window(&w, gate)
    }

    pub(crate) fn valid(self, gate: &ActionGate) -> bool {
        Self::live(self.hwnd, gate) == Some(self)
    }

    pub(crate) fn accepts(self, name: &str, args: &Value) -> bool {
        matches!(name, "desktop_capture_window" | "desktop_zoom_crop")
            && args["hwnd"].as_i64() == Some(self.hwnd as i64)
    }
}

#[derive(Default)]
pub(super) struct Visit {
    target: Option<isize>,
    excluded: bool,
    paused: Option<Pin>,
    active: Option<Pin>,
}

impl Visit {
    pub(super) fn observe(&mut self, name: &str, args: &Value) {
        let target = args["hwnd"].as_i64().filter(|h| *h > 0).map(|h| h as isize);
        self.excluded |= !matches!(
            name,
            "desktop_focus_window" | "desktop_click" | "desktop_scroll"
        ) || args["restore_previous"] == true
            || target.is_none()
            || self.target.is_some() && self.target != target;
        self.target = target;
    }
}

impl State {
    fn visit_target(&self) -> Option<(isize, u32)> {
        let Some(Surface::Native(hwnd, pid)) = self.surface else {
            return None;
        };
        (self.mode == Mode::Paused
            && !self.visit.excluded
            && self.visit.target == Some(hwnd)
            && !self.private
            && !self.no_submit
            && self.excel_scope.is_empty()
            && self.pending_focus.is_none()
            && self.locks.values().all(HashSet::is_empty))
        .then_some((hwnd, pid))
    }

    fn narrow_to_read(&mut self, current: Option<Pin>) -> Result<Value, &'static str> {
        let pin = self.visit.paused.ok_or("anchor_unavailable")?;
        if self.capturing
            || self.visit_target() != Some((pin.hwnd, pin.pid))
            || self
                .anchor
                .as_ref()
                .is_some_and(|a| a.sensitive || a.blocked || a.login)
        {
            return Err("anchor_unavailable");
        }
        if Some(pin) != current {
            return Err("target_changed");
        }
        if let Some(id) = self.last_write.take() {
            self.frozen.insert(id);
        }
        self.override_once = false;
        self.no_submit = true;
        self.visit.active = Some(pin);
        self.mode = Mode::Running;
        Ok(json!({"read_only_resume":true,"hwnd":pin.hwnd,"do_not_replay_submit":true}))
    }
}

impl Session {
    pub(super) fn pin_visit(&self, gate: &ActionGate) {
        let target = self.state().visit_target();
        let pin = target.and_then(|(h, p)| Pin::live(h, gate).filter(|v| v.pid == p));
        let mut st = self.state();
        if st.capturing && st.visit_target() == target {
            st.visit.paused = pin;
        }
    }

    pub(crate) fn read_pin(&self) -> Option<Pin> {
        self.state().visit.active
    }

    pub(crate) fn resume_hud(
        &self,
        gate: &ActionGate,
        allow: bool,
        message_read: bool,
    ) -> Result<Value, &'static str> {
        // Only this worker waits. A quick second click can precede the 650 ms UIA result.
        let start = Instant::now();
        while self.state().capturing {
            if start.elapsed() >= Duration::from_millis(900) {
                return Err("capture_pending");
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        match self.resume(gate, allow) {
            Err("anchor_unavailable") if message_read && !allow => {
                let pin = self.state().visit.paused.ok_or("anchor_unavailable")?;
                let now = Pin::live(pin.hwnd, gate);
                self.state().narrow_to_read(now)
            }
            result => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paused() -> (State, Pin) {
        let pin = Pin {
            hwnd: 77,
            pid: 123,
            identity: 42,
        };
        let mut s = State {
            mode: Mode::Paused,
            surface: Some(Surface::Native(77, 123)),
            last_write: Some(61),
            ..Default::default()
        };
        s.visit.observe("desktop_click", &json!({"hwnd":77}));
        s.visit.paused = Some(pin);
        (s, pin)
    }

    #[test]
    fn missing_fields_allow_only_a_bound_read() {
        let (mut s, pin) = paused();
        assert_eq!(
            s.reconcile(Frame::default(), false),
            Err("anchor_unavailable")
        );
        assert_eq!(
            s.narrow_to_read(Some(pin)).unwrap()["read_only_resume"],
            true
        );
        assert!(s.no_submit && s.frozen.contains(&61));
        let t = Session(Mutex::new(s), Default::default());
        for name in [
            "desktop_hotkey",
            "desktop_scroll",
            "desktop_click",
            "desktop_focus_window",
            "desktop_type",
            "desktop_capture_screen",
            "web_bg_open",
            "sheet_fill_cells",
            "desktop_list_windows",
        ] {
            assert_eq!(
                t.before(name, &json!({"hwnd":77})).unwrap()["status"],
                "read_only_resume"
            );
        }
        assert!(!pin.accepts("desktop_zoom_crop", &json!({"hwnd":78})));
        assert!(pin.accepts("desktop_capture_window", &json!({"hwnd":77})));
        t.stop();
        assert!(t.read_pin().is_none());
    }

    #[test]
    fn changed_or_sensitive_visits_stay_frozen() {
        let (mut s, pin) = paused();
        assert_eq!(
            s.reconcile(
                Frame {
                    sensitive: true,
                    ..Default::default()
                },
                false
            ),
            Err("WAITING_FOR_HUMAN")
        );
        for other in [
            None,
            Some(Pin {
                identity: 41,
                ..pin
            }),
            Some(Pin { pid: 124, ..pin }),
        ] {
            assert_eq!(s.narrow_to_read(other), Err("target_changed"));
            assert_eq!(s.mode, Mode::Paused);
        }
        for name in [
            "desktop_type",
            "desktop_batch",
            "sheet_fill_cells",
            "web_bg_click",
            "desktop_hotkey",
        ] {
            let (mut s, pin) = paused();
            s.visit.observe(name, &json!({"hwnd":77}));
            assert!(s.narrow_to_read(Some(pin)).is_err());
        }
        s.anchor = Some(Frame {
            sensitive: true,
            ..Default::default()
        });
        assert!(s.narrow_to_read(Some(pin)).is_err());
        s.anchor = None;
        s.mode = Mode::Waiting;
        assert!(s.narrow_to_read(Some(pin)).is_err());
        s.mode = Mode::Stopped;
        assert!(s.narrow_to_read(Some(pin)).is_err());
    }

    #[test]
    fn fast_resume_allows_snapshot_to_finish() {
        let task = Arc::new(Session::default());
        assert!(task.freeze(false));
        let other = task.clone();
        let worker = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(40));
            other.capture(&ActionGate::new());
        });
        assert!(task.resume_hud(&ActionGate::new(), false, true).is_ok());
        worker.join().unwrap();
        assert_eq!(task.mode(), Mode::Running);
        assert!(task.read_pin().is_none());
    }

    #[test]
    #[ignore = "requires the synthetic STATIC from check-history-trial"]
    fn native_uia_cooldown_resume() {
        let hwnd: isize = std::env::var("BP_TEST_STATIC").unwrap().parse().unwrap();
        let w = get_window_info(Some(hwnd)).unwrap();
        assert_eq!(w.title, "Synthetic conversation");
        assert_eq!(w.pid.to_string(), std::env::var("BP_TEST_OWNER").unwrap());
        let gate = ActionGate::new();
        let task = Session::default();
        let args = json!({"hwnd":hwnd});
        assert!(task.before("desktop_click", &args).is_none()); // no dispatch
        crate::uia_html::blacklist_hwnd(hwnd, w.pid);
        task.pause(&gate, false);
        assert_eq!(task.resume(&gate, false), Err("anchor_unavailable"));
        assert_eq!(
            task.resume_hud(&gate, false, false),
            Err("anchor_unavailable")
        );
        assert_eq!(
            task.resume_hud(&gate, true, true),
            Err("anchor_unavailable")
        );
        assert_eq!(
            task.resume_hud(&gate, false, true).unwrap()["read_only_resume"],
            true
        );
        assert!(task.read_pin().unwrap().valid(&gate));
        assert!(task.before("desktop_zoom_crop", &args).is_none());
        assert_eq!(
            task.before("desktop_click", &args).unwrap()["status"],
            "read_only_resume"
        );
    }
}
