//! A review narrows existing permission. A proposal, a list or a checkpoint
//! cannot grant control or establish that a message was read.
use super::*;
use crate::hitl::hash;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct List {
    document: u64,
    target: u64,
    rows: Vec<(String, String)>,
    keys: std::collections::HashMap<String, u64>,
}

impl List {
    pub(super) fn from_view(port: u16, view: &mut Value) -> Self {
        let mut keys = std::collections::HashMap::new();
        if let Some(items) = view["elements"].as_array_mut() {
            for item in items {
                if let Some(key) = item
                    .as_object_mut()
                    .and_then(|obj| obj.remove("review_key"))
                {
                    if let (Some(id), Some(value)) = (item["id"].as_str(), key.as_str()) {
                        keys.insert(id.to_owned(), hash(value));
                    }
                }
            }
        }
        let stamp = view
            .as_object_mut()
            .and_then(|m| m.remove("review_document"));
        let Some(stamp) = stamp
            .and_then(|s| s.as_f64())
            .filter(|t| t.is_finite() && *t > 0.)
        else {
            return Self::default();
        };
        let document = hash((
            port,
            view["target_id"].as_str(),
            view["url"].as_str(),
            view["title"].as_str(),
            stamp.to_bits(),
        ));
        let mut rows = vec![];
        if let Some(items) = view["elements"].as_array() {
            for item in items {
                if item["review_candidate"] != true || item["value_redacted"] == true {
                    continue;
                }
                if let (Some(id), Some(label)) = (item["id"].as_str(), item["text"].as_str()) {
                    if is_valid_element_id(id) && !label.is_empty() && label.chars().count() <= 80 {
                        rows.push((id.into(), label.into()))
                    }
                }
            }
        }
        Self {
            document,
            target: hash((
                port,
                view["target_id"].as_str().unwrap_or(""),
                view["url"].as_str().unwrap_or(""),
            )),
            keys,
            rows,
        }
    }
    fn unique(&self, id: &str) -> Option<(&str, u64)> {
        let (_, label) = self.rows.iter().find(|(bid, _)| bid == id)?;
        (self.rows.iter().filter(|(_, v)| v == label).count() == 1)
            .then(|| (label.as_str(), hash((label, self.keys.get(id)))))
    }
    fn select(&self, ids: &Value) -> Result<Plan, &'static str> {
        let ids = ids
            .as_array()
            .filter(|a| (1..=24).contains(&a.len()))
            .ok_or("invalid_args")?;
        let mut selected = HashSet::new();
        for id in ids {
            let (_, key) = self
                .unique(id.as_str().ok_or("invalid_args")?)
                .ok_or("outside_review")?;
            if !selected.insert(key) {
                return Err("invalid_args");
            }
        }
        Ok(Plan {
            document: self.document,
            target: self.target,
            selected,
            ..Default::default()
        })
    }
}

#[derive(Default, Clone)]
pub(crate) struct Plan {
    document: u64,
    target: u64,
    selected: HashSet<u64>,
    opened: HashSet<u64>,
    verified: HashSet<u64>,
    pending: Option<(u64, Option<u64>)>,
}
impl Plan {
    fn resume(&self, proposed: Self) -> Result<Self, &'static str> {
        if self.document != proposed.document || self.target != proposed.target {
            return Err("target_changed");
        }
        if self.pending.is_some() {
            return Err("verification_required");
        }
        if !self.opened.is_disjoint(&proposed.selected) {
            return Err("replay_blocked");
        }
        if proposed.selected != self.selected.difference(&self.opened).copied().collect() {
            return Err("outside_review");
        }
        Ok(self.clone())
    }
    fn available(&self, rows: &List, id: &str) -> Result<u64, &'static str> {
        if self.document != rows.document {
            return Err("target_changed");
        }
        let (_, k) = rows.unique(id).ok_or("outside_review")?;
        if !self.selected.contains(&k) {
            return Err("outside_review");
        }
        if self.opened.contains(&k) {
            return Err("replay_blocked");
        }
        if self.pending.is_some() {
            return Err("verification_required");
        }
        Ok(k)
    }
    fn observe(&mut self, rows: &List, v: &Value) {
        if let Some((id, Some(action))) = self.pending {
            let proof = &v["observed_effect"];
            if self.document == rows.document
                && v["ok"] == true
                && v["field_continuity"]["verified"] != false
                && proof["kind"] == "text"
                && proof["action_ref"] == action
                && proof["scope"] == "local_view_only"
                && proof["output"].as_str().is_some_and(|s| {
                    !s.is_empty() && v["text_snippet"].as_str().is_some_and(|t| t.contains(s))
                })
            {
                self.verified.insert(id);
                self.pending = None;
            }
        }
    }
    fn progress(&self, rows: &List) -> Value {
        let remaining: Vec<_> = rows
            .rows
            .iter()
            .filter(|(id, _)| self.available(rows, id).is_ok())
            .map(|x| &x.0)
            .collect();
        json!({"scope":"selected_local_views_only","selected":self.selected.len(),"attempted":self.opened.len(),
            "verified_views":self.verified.len(),"needs_readback":self.pending.is_some(),"remaining_ids":remaining,
            "complete":self.document==rows.document && self.verified==self.selected,
            "does_not_prove":"all messages, server read state, or semantic correctness"})
    }
}

impl ObservedPage {
    fn checkpoint(&self) {
        if let (Some(p), Some(t)) = (&self.6, crate::hitl::current()) {
            t.checkpoint_review(p.clone())
        }
    }
    fn prior() -> Option<Plan> {
        crate::hitl::current().and_then(|t| t.review_checkpoint())
    }
    pub(super) fn review_target(&self, port: u16, id: &str, url: &str) -> bool {
        self.6
            .as_ref()
            .or(Self::prior().as_ref())
            .is_none_or(|p| p.target == hash((port, id, url)))
    }
    pub(crate) fn on_resume(&mut self) {
        // Only retain a pre-click observer for readback. Pending blocks ALL clicks.
        if !self.6.as_ref().is_some_and(|p| p.pending.is_some()) {
            self.clear()
        }
    }
    fn selection(&self, rows: &List, ids: &Value) -> Result<Plan, &'static str> {
        let proposal = rows.select(ids)?;
        if let Some(saved) = Self::prior() {
            saved.resume(proposal)
        } else {
            Ok(proposal)
        }
    }
    pub(crate) fn reviewing(&self) -> bool {
        self.6.is_some()
    }
    pub(crate) fn review_status(&self) -> Option<Value> {
        let plan = self.6.as_ref()?;
        Some(plan.progress(&self.0.as_ref()?.list))
    }
    pub(crate) fn proposal(&self, port: u16, args: &Value) -> Result<String, &'static str> {
        if self.reviewing() {
            return Err("outside_review");
        }
        let b = self.0.as_ref().ok_or("need_snapshot")?;
        if b.port != port || args["target_id"] != b.target || b.pending_click.is_some() {
            return Err("target_changed");
        }
        self.selection(&b.list, &args["review_ids"])?;
        // Only show the count and sanitized origin. Web content cannot write the approval prompt.
        let authority = b
            .url
            .split_once("://")
            .map(|(_, s)| s.split(['/', '?', '#']).next().unwrap_or_default())
            .unwrap_or("");
        if authority.contains('@')
            || authority.chars().any(|c| !c.is_ascii_graphic())
            || authority.len() > 90
        {
            return Err("outside_review");
        }
        Ok(authority.to_owned())
    }
    pub(crate) fn restrict_review(&mut self, port: u16, args: &Value) -> Value {
        if let Err(reason) = self.proposal(port, args) {
            return crate::hitl::reject(reason);
        }
        let Some(b) = &self.0 else {
            return need_snapshot();
        };
        let Ok(plan) = self.selection(&b.list, &args["review_ids"]) else {
            return crate::hitl::reject("outside_review");
        };
        if !self.pin_view(self.binding()) {
            return crate::hitl::reject("target_changed");
        }
        self.6 = Some(plan);
        self.checkpoint();
        json!({"ok":true,"status":"review_bound","review":self.review_status(),"next_action":"Use one approved id at a time. Observe the same tab after each click. Never replay an attempted item."})
    }
    pub(super) fn after_observation(&mut self, v: &mut Value) {
        if let (Some(plan), Some(b)) = (&mut self.6, &self.0) {
            if b.list.document != plan.document {
                self.clear();
                *v = crate::hitl::reject("target_changed");
                return;
            }
            plan.observe(&b.list, v);
            v["review"] = plan.progress(&b.list);
            self.checkpoint();
        } else if let (Some(saved), Some(b)) = (Self::prior(), &self.0) {
            if saved.document != b.list.document {
                self.clear();
                *v = crate::hitl::reject("target_changed");
                return;
            }
            v["prior_review"] = saved.progress(&b.list);
        }
    }
    pub fn act(
        &mut self,
        root: &std::path::Path,
        port: u16,
        gate: &ActionGate,
        target: Option<&str>,
        element_id: &str,
        input: Option<(&str, bool)>,
    ) -> Value {
        if !self.reviewing() && Self::prior().is_some() {
            return crate::hitl::reject("outside_review");
        }
        if !self.reviewing() {
            return self.dispatch(root, port, gate, target, element_id, input);
        }
        let Some(b) = &self.0 else {
            return need_snapshot();
        };
        if input.is_some() || target != Some(b.target.as_str()) || port != b.port {
            return crate::hitl::reject("outside_review");
        }
        if let Some(e) = gate
            .check_control_mode("web_bg_click")
            .or_else(|| gate.check_browser_mode("web_bg_click"))
        {
            return e;
        }
        let Some(plan) = &mut self.6 else {
            return need_snapshot();
        };
        let key = match plan.available(&b.list, element_id) {
            Ok(k) => k,
            Err(e) => return crate::hitl::reject(e),
        };
        // Record before dispatch. A lost reply or an uncertain result is never permission to try again.
        plan.opened.insert(key);
        plan.pending = Some((key, None));
        self.checkpoint();
        let mut v = self.dispatch(root, port, gate, target, element_id, None);
        if let Some(plan) = &mut self.6 {
            if v["ok"] == true {
                plan.pending = Some((key, v["action_ref"].as_u64()));
            } else if v["stage"] == "before_dispatch"
                && v["dispatch_count"] == 0
                && v["execution_status"] == "not_executed"
            {
                plan.opened.remove(&key);
                plan.pending = None;
                self.clear();
            }
        }
        self.checkpoint();
        v["review"] = json!(self.review_status());
        v
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn rc5_same_label_does_not_transfer_to_different_row_identity() {
        let snapshot = |key: &str| {
            let mut v = json!({"target_id":"t","review_document":3.5,"url":"about:blank","title":"view",
                "elements":[{"review_candidate":true,"text":"one","id":"b1","review_key":key}]});
            let rows = List::from_view(9222, &mut v);
            assert!(v["elements"][0].get("review_key").is_none());
            rows
        };
        let p = snapshot("first").select(&json!(["b1"])).unwrap();
        assert!(p.available(&snapshot("first"), "b1").is_ok());
        assert!(p.available(&snapshot("second"), "b1").is_err());
    }
    #[test]
    fn rc5_task_resume_cannot_expand_change_or_replay_scope() {
        let rows = List {
            target: 12,
            document: 35,
            keys: Default::default(),
            rows: vec![
                ("b1".into(), "one".into()),
                ("b2".into(), "two".into()),
                ("b3".into(), "three".into()),
            ],
        };
        let mut p = rows.select(&json!(["b1", "b2"])).unwrap();
        let k = p.available(&rows, "b1").unwrap();
        p.opened.insert(k);
        p.pending = Some((k, None));
        let select = |id| rows.select(&json!([id])).unwrap();
        assert_eq!(p.resume(select("b2")).err(), Some("verification_required"));
        p.pending = None;
        p.verified.insert(k);
        assert!(p.resume(select("b1")).is_err());
        assert!(p.resume(select("b3")).is_err());
        assert_eq!(p.resume(select("b2")).unwrap().verified.len(), 1);
        let mut next = select("b2");
        next.document += 1;
        assert!(p.resume(next).is_err());
        let task = crate::hitl::Session::default();
        task.checkpoint_review(p);
        assert!(task.review_checkpoint().is_some());
        task.stop();
        assert!(task.review_checkpoint().is_none());
    }

    use super::*;
    #[test]
    fn review_rebinds_by_unique_row_only_and_never_replays() {
        let mut rows = List {
            document: 7,
            target: 17,
            keys: Default::default(),
            rows: vec![("b1".into(), "a".into()), ("b2".into(), "b".into())],
        };
        assert!(rows.select(&json!([])).is_err());
        assert!(rows.select(&json!(["b1", "b1"])).is_err());
        assert!(rows.select(&json!(["b3"])).is_err());
        let mut p = rows.select(&json!(["b1", "b2"])).unwrap();
        let k = p.available(&rows, "b1").unwrap();
        p.opened.insert(k);
        p.pending = Some((k, Some(42)));
        assert_eq!(p.available(&rows, "b2"), Err("verification_required"));
        let mut v = json!({"ok":true,"observed_effect":{"action_ref":41,"kind":"text","scope":"local_view_only","output":"content"},"text_snippet":"content"});
        p.observe(&rows, &v);
        assert!(p.verified.is_empty());
        v["observed_effect"]["action_ref"] = json!(42);
        rows.document = 8;
        p.observe(&rows, &v);
        assert!(p.verified.is_empty());
        assert_eq!(p.available(&rows, "b1"), Err("target_changed"));
        rows.document = 7;
        p.observe(&rows, &v);
        rows.rows[0].1 = "b".into();
        assert_eq!(p.available(&rows, "b1"), Err("outside_review"));
        rows.rows[1].1 = "a".into();
        assert_eq!(p.available(&rows, "b2"), Err("replay_blocked"));
        assert!(p.available(&rows, "b1").is_ok());
        assert_eq!(p.progress(&rows)["verified_views"], 1);
    }
}
