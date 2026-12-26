//! A second observation is not a second dispatch. All state expires with this turn.
use serde_json::Value;

pub(super) fn retryable(error: &str) -> bool {
    matches!(
        error.split(|c: char| c == ':' || c.is_whitespace()).nth(1),
        Some("502" | "503" | "504")
    ) && error.starts_with("HTTP ")
}

pub(super) fn may_finish(status: &str, paused: bool, cancelled: bool) -> bool {
    !paused
        && !cancelled
        && !matches!(
            status,
            "cancelled"
                | "emergency_stopped"
                | "session_locked"
                | "human_takeover"
                | "focus_lost"
                | "paused_user_busy"
                | "needs_review"
                | "WAITING_FOR_HUMAN"
                | "waiting_for_human"
                | "review_cancelled"
                | "review_interrupted"
                | "mode_changed"
                | "target_changed"
        )
}

#[derive(Default)]
pub(super) struct Recovery {
    web_used: bool,
    pub web: Option<String>,
    pub native: Option<u64>,
    native_used: bool,
    prompted: bool,
}

impl Recovery {
    pub fn remind(&mut self) -> Option<&'static str> {
        if self.prompted {
            return None;
        }
        let reason = if self.native.is_some() {
            "The target was already inactive before any input. No click occurred. Continue only if the user authorized operating that window. Request temporary focus on that hwnd, observe it again and choose from current evidence. Do not reuse previous coordinates."
        } else if self.web.is_some() {
            "Zero dispatch. Use one fresh snapshot on the bound tab before choosing a control. If you cannot stay on that source, report the gap."
        } else {
            return None;
        };
        self.prompted = true;
        Some(reason)
    }
    pub fn stale(&mut self, name: &str, result: &Value) -> bool {
        if self.web_used
            || !matches!(name, "web_bg_click" | "web_bg_type")
            || result["dispatch_count"] != 0
            || result["stage"] != "before_dispatch"
            || result["status"] != "target_changed"
            || result["ok"] != false
            || result["review_required"] == true
            || result["outcome_unknown"] == true
        {
            return false;
        }
        let Some(target) = result["target_id"].as_str().filter(|s| !s.is_empty()) else {
            return false;
        };
        self.web = Some(target.to_owned());
        self.web_used = true;
        true
    }

    pub fn reselect(&mut self, surface: u64, result: &Value) -> bool {
        if self.native_used
            || result["button_events"] != 0
            || result["status"] != "inactive_target"
            || result["stage"] != "before_dispatch"
            || result["execution_status"] != "not_executed"
            || result["outcome_unknown"] == true
            || result["review_required"] == true
        {
            return false;
        }
        self.native = Some(surface);
        self.native_used = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn rc_prompt_requires_zero_dispatch_and_is_bounded() {
        let mut r = Recovery::default();
        assert!(r.remind().is_none());
        assert!(!r.reselect(1, &json!({"status":"human_takeover"})));
        assert!(r.remind().is_none());
        assert!(r.reselect(1,&json!({"status":"inactive_target","button_events":0,"stage":"before_dispatch","execution_status":"not_executed"})));
        assert!(r.remind().is_some());
        assert!(r.remind().is_none());
        assert_eq!(r.native, Some(1));
    }
    #[test]
    fn of04_no_replay_or_return_on_takeover() {
        let mut r = Recovery::default();
        let mut v = json!({"stage":"before_dispatch","button_events":0,"status":"inactive_target","execution_status":"not_executed"});
        for bad in [
            json!({"button_events":1}),
            json!({"button_events":null}),
            json!({"status":"focus_lost"}),
            json!({"status":"human_takeover"}),
            json!({"review_required":true}),
            json!({"stage":"after_dispatch"}),
        ] {
            let mut x = v.clone();
            x.as_object_mut()
                .unwrap()
                .extend(bad.as_object().unwrap().clone());
            assert!(!r.reselect(1, &x));
        }
        assert!(r.reselect(1, &v));
        assert!(!r.reselect(1, &v));
        for s in [
            "focus_lost",
            "needs_review",
            "session_locked",
            "human_takeover",
            "emergency_stopped",
        ] {
            assert!(!may_finish(s, false, false));
        }
        assert!(may_finish("max_turns_reached", false, false));
        assert!(!may_finish("ok", true, false));
        assert!(!may_finish("ok", false, true));
        v["stage"] = json!("after_dispatch");
        assert!(!Recovery::default().reselect(1, &v));
    }
    #[test]
    fn of04_only_before_dispatch_can_refresh() {
        let mut r = Recovery::default();
        let mut v =
            json!({"ok":false,"status":"target_changed","stage":"before_dispatch","target_id":"a"});
        assert!(!r.stale("web_bg_click", &v));
        v["dispatch_count"] = json!(0);
        v["outcome_unknown"] = json!(true);
        assert!(!r.stale("web_bg_click", &v));
        v["outcome_unknown"] = json!(false);
        assert!(!r.stale("web_bg_open", &v));
        assert!(r.stale("web_bg_click", &v));
        assert!(!r.stale("web_bg_click", &v));
        assert!(retryable("HTTP 503: down"));
        for e in ["HTTP 5030", "HTTP 401", "timeout", "desktop denied"] {
            assert!(!retryable(e))
        }
    }
}
