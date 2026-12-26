//! Per-turn obligations. A read cannot clear every pending action in the turn.
use serde_json::Value;

// Only downgrade an explicitly incomplete report. Never parse business intent.
pub(super) fn final_report(content: String) -> (String, bool) {
    match content.strip_prefix("[[INCOMPLETE]]") {
        Some(body) => (body.trim_start().to_owned(), true),
        None => (content, false),
    }
}
#[test]
fn of03_agent_gap_only_downgrades() {
    assert_eq!(
        final_report("[[INCOMPLETE]] missing".into()),
        ("missing".into(), true)
    );
    assert!(!final_report("quoted [[INCOMPLETE]]".into()).1);
}

#[derive(Default)]
pub(super) struct Ledger {
    pending: Vec<Pending>,
    pub child: Option<u64>,
    #[cfg(windows)]
    local_results: Vec<super::local_result::Proof>,
    // Never serialized. These fragments are already visible in the allowed
    // observation. Require a concrete citation, not a declaration of success.
    outputs: Vec<String>,
    seen: std::collections::HashSet<String>,
    // Only expose opaque action references. No page text, no IDs from markup.
    verified_clicks: Vec<u64>,
    // Per target, the eligible follow-up actions *after* the latest edit.
    // This is an outcome obligation, not an uncertain write or a retry permit.
    web_results: std::collections::HashMap<String, Vec<u64>>,
    // Only tokens from already-redacted web observations. Per turn, never logged.
    visible_ids: std::collections::BTreeSet<String>,
    field_conflict: bool,
    collection: bool,
    first_selection: Option<std::collections::BTreeSet<String>>,
}
enum Pending {
    Click(u64, String),
    Review(i64),
    #[cfg(windows)]
    Field(u64, f64, u64),
    Other,
}

pub(super) fn same_action(a: &Value, b: &Value) -> bool {
    let key = |v: &Value| {
        let mut n = v.clone();
        if let Some(m) = n.as_object_mut() {
            m.remove("local_effect");
            m.remove("result_scope");
            m.remove("expected_title");
            m.remove("expected_label");
        }
        n
    };
    a == b || key(a) == key(b)
}
fn identifiers(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
        .map(|s| s.trim_matches(|c| matches!(c, '-' | '_')))
        .filter(|s| (3..=64).contains(&s.len())
            && s.bytes().any(|c|c.is_ascii_alphabetic())
            && s.bytes().any(|c|c.is_ascii_digit()))
        .map(|s|s.to_ascii_lowercase())
}
impl Ledger {
    // A revealed list is not itself the answer to a selection request. The
    // agent decides membership, the host checks source and agreement only.
    pub fn blind_review(&mut self, answer: &str) -> bool {
        if !self.collection {return false}
        self.first_selection=Some(identifiers(answer).collect());
        true
    }
    pub fn selection_matches(&self, answer: &str) -> bool {
        if !self.collection {return true}
        let Some(first)=&self.first_selection else {return false};
        let second=identifiers(answer).collect::<std::collections::BTreeSet<_>>();
        !second.is_empty() && first==&second && second.is_subset(&self.visible_ids)
    }
    #[cfg(windows)]
    pub fn local(&mut self, p: super::local_result::Proof) -> Option<(u64, u64)> {
        let mut paired = None;
        if let Some(row) = p.field_y {
            if matches!(self.pending.last(),Some(Pending::Field(w,y,t)) if *w==p.window && (y-row).abs()<=50. && Some(*t)==p.before_tick)
            {
                self.pending.pop();
                paired = p.before_tick.map(|tick| (p.window, tick));
            }
        }
        if let Some(child) = p.child {
            self.child = Some(child)
        }
        self.local_results.push(p);
        paired
    }
    pub fn pending(&self) -> bool {
        !self.pending.is_empty() || self.child.is_some()
    }
    pub fn edited(&mut self, args: &Value, receipt: &mut Value) {
        if receipt["ok"] != true || receipt["execution_status"] != "confirmed" {
            return;
        }
        let key = receipt["target_id"].as_str().unwrap_or_default().to_owned();
        if receipt["readback_verified"] == true && args["result_scope"] == "field_only"
            && !key.is_empty() && !self.web_results.contains_key(&key)
        {
            receipt["verified_scope"] = Value::from("field_only");
            return;
        }
        self.web_results.insert(key, Vec::new());
        receipt["verified_scope"] = Value::from("field_only");
        receipt["outstanding_result"] = Value::from(
            "Only the field was verified. A separate result is outstanding. Inspect the same tab and use only authorized actions. Never submit, repeat an edit or act just to obtain evidence. If absent report [[INCOMPLETE]]."
        );
    }
    pub fn needs_output(&self) -> bool {
        !self.web_results.is_empty()
    }
    pub fn grounded(&self, answer: &str) -> bool {
        if self.needs_output() || self.field_conflict { return false; }
        #[cfg(windows)]
        if !self.local_results.iter().all(|p| p.cited(answer)) {
            return false;
        }
        let answer = answer.to_lowercase();
        self.outputs.iter().all(|s| cited(s, &answer))
    }
    pub fn record(&mut self, name: &str, args: &Value, v: &Value, review: bool) {
        #[cfg(windows)]
        if name == "desktop_click" && !review {
            let c = &v["field_candidate"];
            if let (Some(pin), Some(y), Some(tick)) =
                (c["window"].as_u64(), c["y"].as_f64(), c["tick"].as_u64())
            {
                self.pending.push(Pending::Field(pin, y, tick));
                return;
            }
        }
        self.pending.push(
            match (
                name,
                v["action_ref"].as_u64(),
                v["target_id"].as_str(),
                args["hwnd"].as_i64(),
            ) {
                ("web_bg_click", Some(id), Some(target), _)
                    if !target.is_empty() && v["submission_verified"] != false =>
                {
                    if let Some(actions) = self.web_results.get_mut(target) {
                        actions.push(id);
                    }
                    Pending::Click(id, target.into())
                }
                ("desktop_click", _, _, Some(h)) if review => Pending::Review(h),
                _ => Pending::Other,
            },
        );
    }
    // The Visit independently checks the bound process, heading and coverage.
    pub fn review_read(&mut self, hwnd: i64) {
        if let Some(i) = self
            .pending
            .iter()
            .rposition(|p| matches!(p,Pending::Review(h) if *h==hwnd))
        {
            self.pending.remove(i);
        }
    }
    pub fn has_observed_clicks(&self)->bool { !self.verified_clicks.is_empty() }
    pub fn coverage(&self) -> Value {
        serde_json::json!({"verified_local_click_refs":self.verified_clicks,
            "outstanding_actions":self.pending.len(),"scope":"local_view_only"})
    }
    pub fn observe(&mut self, name: &str, v: &Value) -> Option<u64> {
        if self
            .child
            .is_some_and(|id| v["window_ref"] == format!("w{id:016x}"))
            && matches!(name, "desktop_capture_window" | "desktop_inspect_html")
            && matches!(
                v["evidence_kind"].as_str(),
                Some("window_image" | "controls")
            )
            && v["observation_id"].is_string()
            && v["ok"] == true
            && v["outcome_unknown"] != true
        {
            self.child = None;
        }
        if name != "web_bg_snapshot"
            || v["ok"] != true
            || v["outcome_unknown"] == true
            || v["evidence_kind"] != "web_view"
            || !v["subject_ref"].is_string()
        {
            return None;
        }
        let obs = v["observation_id"].as_str()?;
        if !self.seen.insert(obs.into()) {
            return None;
        }
        if let Some(text)=v["text_snippet"].as_str(){
            for token in identifiers(text) {
                if self.visible_ids.len() >= 256 {break}
                self.visible_ids.insert(token);
            }
        }
        if v["field_continuity"]["verified"]==false {
            self.field_conflict=true;
            return None
        }
        let result = &v["observed_effect"];
        let id = result["action_ref"].as_u64()?;
        let target = v["target_id"].as_str()?;
        let output = result["output"].as_str()?;
        if output.trim().is_empty()
            || !v["text_snippet"].as_str()?.contains(output)
            || result["scope"] != "local_view_only"
        {
            return None;
        }
        let i = self
            .pending
            .iter()
            .position(|p| matches!(p,Pending::Click(k,t) if *k==id && t==target))?;
        match result["kind"].as_str()? {
            "text" | "graphic" => {
                if self.web_results.get(target).is_some_and(|ids| ids.contains(&id)) {
                    self.web_results.remove(target);
                }
                if result["kind"]=="text" {
                    self.collection |= identifiers(output).collect::<std::collections::BTreeSet<_>>().len()>1;
                }
                self.outputs.push(output.to_lowercase());
            }
            "controls" => {} // Only verifies the reveal, never a subsequent selection.
            _ => return None,
        }
        self.pending.remove(i);
        self.verified_clicks.push(id);
        Some(id)
    }
}
fn cited(text: &str, answer: &str) -> bool {
    // Preserve entire identifiers; never accept a shared numeric substring.
    let parts = |c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    let codes = text
        .split(parts)
        .filter(|s| s.len() >= 3 && s.bytes().any(|b| b.is_ascii_digit()))
        .collect::<Vec<_>>();
    if !codes.is_empty() {
        return codes.iter().any(|id| answer.split(parts).any(|a| a == *id));
    }
    text.split(|c: char| !c.is_alphanumeric()).any(|word| {
        let chars = word.chars().collect::<Vec<_>>();
        let min = if word.is_ascii() { 4 } else { 3 };
        chars
            .windows(min)
            .any(|w| answer.contains(&w.iter().collect::<String>()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn rc4_subsequent_read_cannot_cover_conflicting_field(){
        let mut l=Ledger::default();
        let mut v=json!({"ok":true,"subject_ref":"s","observation_id":"1","evidence_kind":"web_view","field_continuity":{"verified":false}});
        l.observe("web_bg_snapshot",&v);
        v["observation_id"]=json!("2");
        v["field_continuity"]["verified"]=json!(true);
        l.observe("web_bg_snapshot",&v);
        assert!(!l.grounded("done"));
    }
    #[test]
    fn rc3_multi_id_review_requires_matching_observed_sets() {
        let mut l=Ledger::default();
        let first=json!({"observation_id":"1","subject_ref":"x","evidence_kind":"web_view","ok":true,"text_snippet":"A-101 A-102"});
        l.observe("web_bg_snapshot",&first);
        assert!(l.selection_matches("ordinary"));
        l.record("web_bg_click",&Value::Null,&json!({"action_ref":3,"target_id":"page"}),false);
        let second=json!({"observation_id":"2","subject_ref":"x","evidence_kind":"web_view","ok":true,"text_snippet":"A-201 A-202","target_id":"page",
          "observed_effect":{"kind":"text","output":"A-201 A-202","action_ref":3,"scope":"local_view_only"}});
        l.observe("web_bg_snapshot",&second);
        assert!(!l.selection_matches("A-201"));
        assert!(l.blind_review("A-101 A-202"));
        assert!(l.selection_matches("A-202, A-101"));
        assert!(!l.selection_matches("A-202"));
        assert!(!l.selection_matches("A-202 A-101 A-102"));
        assert!(l.blind_review("A-999"));
        assert!(!l.selection_matches("A-999"));
    }

    #[test]
    fn rc3_web_edits_do_not_certify_generated_results() {
        let mut l = Ledger::default();
        let mut edit = json!({"ok":true,"execution_status":"confirmed","readback_verified":true,"target_id":"page"});
        let single = json!({"result_scope":"field_only"});
        l.edited(&single, &mut edit);
        assert!(l.grounded("field"));
        let click = |target:&str,id:u64| json!({"action_ref":id,"target_id":target});
        let view = |target:&str,id:u64,kind:&str| json!({"ok":true,"observation_id":format!("o{id}"),
            "target_id":target,"evidence_kind":"web_view","subject_ref":"s","text_snippet":"Z-106",
            "observed_effect":{"action_ref":id,"kind":kind,"output":"Z-106","scope":"local_view_only"}});
        l.record("web_bg_click",&Value::Null,&click("page",1),false);
        l.edited(&Value::Null,&mut edit);
        l.edited(&single,&mut edit);
        assert!(!l.grounded("Z-106"));
        l.observe("web_bg_snapshot",&view("page",1,"text"));
        for (target,id,kind) in [("other",2,"text"),("page",3,"controls"),("page",4,"text")] {
            assert!(!l.grounded("Z-106"));
            l.record("web_bg_click",&Value::Null,&click(target,id),false);
            assert_eq!(l.observe("web_bg_snapshot",&view(target,id,kind)),Some(id));
        }
        assert!(!l.grounded("Z-1060"));
        assert!(l.grounded("Z-106"));
        assert!(same_action(&single,&json!({"result_scope":"generated"})));
    }
    #[test]
    fn rc_child_requires_its_own_new_observation() {
        let mut l = Ledger {
            child: Some(2),
            ..Default::default()
        };
        let mut v = json!({"ok":true,"observation_id":"o1","window_ref":"w0000000000000001","evidence_kind":"window_image"});
        l.observe("desktop_capture_window", &v);
        assert!(l.pending());
        v["window_ref"] = json!("w0000000000000002");
        l.observe("desktop_capture_window", &v);
        assert!(!l.pending());
        assert!(same_action(
            &json!({"hwnd":2}),
            &json!({"hwnd":2,"expected_label":"Next","local_effect":"open_view"})
        ));
        assert!(!same_action(&json!({"hwnd":2}), &json!({"hwnd":3})));
    }
    #[test]
    fn of03_reads_settle_only_one_item_and_require_grounded_output() {
        let mut l = Ledger::default();
        for (id, target) in [(1, "A"), (2, "B")] {
            l.record(
                "web_bg_click",
                &Value::Null,
                &json!({"action_ref":id,"target_id":target}),
                false,
            );
        }
        let mut r = json!({"ok":true,"target_id":"B","subject_ref":"S","observation_id":"1","evidence_kind":"web_view","text_snippet":"new Q-812",
            "observed_effect":{"action_ref":1,"kind":"text","scope":"local_view_only","output":"new Q-812"}});
        assert!(l.observe("web_bg_snapshot", &r).is_none());
        r["target_id"] = json!("A");
        assert!(l.observe("web_bg_snapshot", &r).is_none());
        r["observation_id"] = json!("2");
        assert_eq!(l.observe("web_bg_snapshot", &r), Some(1));
        assert!(l.pending());
        l.review_read(4);
        assert!(l.pending());
        assert!(!l.grounded("done Q-8120"));
        assert!(l.grounded("found Q-812"));
        assert_eq!(l.coverage()["verified_local_click_refs"], json!([1]));
        assert!(!l.coverage().to_string().contains("Q-812"));
        r["observation_id"] = json!("3");
        r["observed_effect"]["action_ref"] = json!(2);
        r["target_id"] = json!("B");
        r["text_snippet"] = json!("unrelated");
        assert_eq!(l.observe("web_bg_snapshot", &r), None);
        assert!(l.pending());
    }
    #[test]
    fn of03_only_recoverable_reads_can_be_superseded() {
        let web = "web_bg_snapshot";
        let failure = json!({"status":"cdp_ws_error", "target_id":"A"});
        let scope = gap(web, &Value::Null, &failure);
        let mut proof =
            json!({"ok":true,"target_id":"B","evidence_kind":"web_view","observation_id":"new"});
        assert!(!resolves(web, &scope, web, &proof));
        proof["target_id"] = json!("A");
        assert!(resolves(web, &scope, web, &proof));
        for action in ["web_bg_click", "web_bg_type", "sheet_fill_cells"] {
            assert!(gap(action, &Value::Null, &failure).is_null());
        }
        assert!(gap(
            web,
            &Value::Null,
            &json!({"status":"denied","target_id":"A"})
        )
        .is_null());
        let read = "desktop_capture_window";
        let inspect = "desktop_inspect_html";
        let window = json!("w1");
        let mut frame = json!({"ok":true,"window_ref":"w1","evidence_kind":"window_image",
            "observation_id":"frame","stable_observation":false});
        assert!(!resolves(inspect, &window, read, &frame));
        frame["stable_observation"] = json!(true);
        assert!(resolves(inspect, &window, read, &frame));
        assert!(!resolves(inspect, &json!("w2"), read, &frame));
        assert!(!resolves(inspect, &window, "desktop_zoom_crop", &frame));
        frame["outcome_unknown"] = json!(true);
        assert!(!resolves(inspect, &window, read, &frame));
    }
    #[test]
    fn of03_bound_review_never_clears_another_write() {
        let mut l = Ledger::default();
        l.record("desktop_click", &json!({"hwnd":1}), &Value::Null, true);
        l.review_read(2);
        assert!(l.pending());
        l.review_read(1);
        assert!(!l.pending());
        l.record("desktop_type", &json!({"hwnd":1}), &Value::Null, false);
        l.review_read(1);
        assert!(l.pending());
    }
}

// A failed observation may be superseded only with proof of identity.
// An alias, matching argument list, or a successful unrelated write is not proof.
pub(super) fn gap(name: &str, args: &Value, v: &Value) -> Value {
    if !matches!(
        v["status"].as_str(),
        Some(
            "window_changed_or_minimized"
                | "capture_failed"
                | "uia_timeout"
                | "uia_slow_blacklisted"
                | "cdp_ws_error"
                | "cdp_eval_error"
        )
    ) {
        return Value::Null;
    }
    match name {
        "desktop_capture_window" | "desktop_inspect_html" => args["hwnd"]
            .as_i64()
            .and_then(crate::observation::pin)
            .map(|w| Value::String(format!("w{w:016x}")))
            .unwrap_or_default(),
        "web_bg_snapshot" => v["target_id"].clone(),
        _ => Value::Null,
    }
}
pub(super) fn resolves(name: &str, scope: &Value, read: &str, r: &Value) -> bool {
    if !scope.is_string()
        || !r["observation_id"].is_string()
        || r["ok"] != true
        || r["outcome_unknown"] == true
    {
        return false;
    }
    match name {
        "web_bg_snapshot" => {
            read == name && r["target_id"] == *scope && r["evidence_kind"] == "web_view"
        }
        "desktop_inspect_html" | "desktop_capture_window" => {
            r["window_ref"] == *scope
                && ((read == "desktop_capture_window"
                    && r["evidence_kind"] == "window_image"
                    && r["stable_observation"] != false)
                    || (read == name && r["evidence_kind"] == "controls"))
        }
        _ => false,
    }
}
