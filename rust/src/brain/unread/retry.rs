//! Only an unused local grant may survive a declined foreground request.
//! Consume before checking scope. No grant is accepted from the agent.
use super::{Plan, WindowInfo};
use crate::{hitl::hash, local_seal::transform, state::now_unix_secs};
use serde_json::Value;
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

const NAME: &str = "unread-retry.dpapi";
const TTL: u64 = 600;
#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq)]
pub(in crate::brain) struct Grant {
    at: u64,
    scope: u64,
    rows: Vec<(u64, u32)>,
}

impl Grant {
    pub(in crate::brain) fn new(
        w: &WindowInfo,
        plan: &Plan,
        request: &str,
        mode: &str,
        route: (&str, &str, &str),
        instance: u64,
    ) -> Self {
        let mut rows: Vec<_> = plan
            .threads
            .iter()
            .map(|r| (hash(r.label.trim()), r.unread))
            .collect();
        rows.sort_unstable();
        Self {
            at: now_unix_secs() as u64,
            scope: hash((
                ("review-v2",plan.expected_total,plan.list_region),
                instance,
                w.hwnd,
                w.pid,
                &w.process_name,
                &w.title,
                w.bbox(),
                request,
                mode,
                route,
            )),
            rows,
        }
    }
    pub(in crate::brain) fn matches(&self, next: &Self) -> bool {
        self.scope == next.scope
            && self.rows == next.rows
            && next.at.checked_sub(self.at).is_some_and(|n| n < TTL)
    }
    pub(in crate::brain) fn unused(result: &Value) -> bool {
        result["status"] == "focus_not_confirmed"
            && result["ok"] == false
            && result["method"] == "native"
            && result["set_foreground_returned"] == false
            && result["completed_inputs"].is_null()
            && result["restore_requested"].is_null()
            && result["outcome_unknown"] != true
            && result["review_required"] != true
    }
    pub(in crate::brain) fn save(&self, root: &Path) -> Option<()> {
        let mut raw = serde_json::to_vec(self).ok()?;
        let sealed = transform(&mut raw, true).ok()?;
        let mut f = fs::File::create_new(root.join(NAME)).ok()?;
        f.write_all(&sealed).ok()
    }
    pub(in crate::brain) fn take(root: &Path) -> Option<Self> {
        let path = root.join(NAME);
        let mut data = Vec::new();
        fs::File::open(&path)
            .ok()?
            .take(4097)
            .read_to_end(&mut data)
            .ok()?;
        fs::remove_file(path).ok()?;
        if data.len() > 4096 {
            return None;
        }
        serde_json::from_slice(&transform(&mut data, false).ok()?).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn scoped_unused_review_only() {
        let w = super::super::fixture::window();
        let make = |q: &str, n: u32, pid, mode: &str| {
            let p=Plan::parse(&json!({"hwnd":w.hwnd,"threads":[{"label":"private fixture","unread":n,"x_norm":90,"y_norm":50}]}),&w).unwrap();
            Grant::new(&w, &p, q, mode, ("mock", "local", "test"), pid)
        };
        let a = make("review", 2, 55, "observe");
        let mut b = make("review", 2, 55, "observe");
        b.at = a.at + 599;
        assert!(a.matches(&b));
        b.at += 1;
        assert!(!a.matches(&b));
        b.at = a.at - 1;
        assert!(!a.matches(&b));
        for changed in [
            make("other", 2, 55, "observe"),
            make("review", 3, 55, "observe"),
            make("review", 2, 56, "observe"),
            make("review", 2, 55, "auto"),
        ] {
            assert!(!a.matches(&changed));
        }
        let mut event = json!({"ok":false,"status":"focus_not_confirmed","method":"native","set_foreground_returned":false});
        assert!(Grant::unused(&event));
        for k in [
            "review_required",
            "outcome_unknown",
            "restore_requested",
            "completed_inputs",
            "set_foreground_returned",
        ] {
            event[k] = json!(true);
            assert!(!Grant::unused(&event));
            event[k] = Value::Null;
        }
        event["set_foreground_returned"] = json!(false);
        for k in [
            "human_takeover",
            "cancelled",
            "paused_user_busy",
            "focus_lost",
            "ok",
        ] {
            event["status"] = json!(k);
            assert!(!Grant::unused(&event));
        }
        let dir = tempfile::tempdir().unwrap();
        a.save(dir.path()).unwrap();
        assert!(a.save(dir.path()).is_none());
        assert_eq!(Grant::take(dir.path()), Some(a));
        assert!(Grant::take(dir.path()).is_none());
        fs::write(dir.path().join(NAME), b"corrupt").unwrap();
        assert!(Grant::take(dir.path()).is_none());
    }
}
