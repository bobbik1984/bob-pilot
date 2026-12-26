//! Compare observations, never the wording of a task or the model's confidence.
use super::*;
use crate::observation::tracked;
pub const PLAN: &str = "plan_checks";
pub fn initial_plan(calls: &[Value], index: usize, args: &Value) -> bool {
    index == 0
        && calls.first().is_some_and(|c| c["function"]["name"] == PLAN)
        && args
            .get("observations")
            .is_none_or(|a| a.as_array().is_some_and(Vec::is_empty))
        && calls[1..].iter().all(|c| {
            matches!(
                c["function"]["name"].as_str(),
                Some(
                    "desktop_list_windows"
                        | "desktop_capture_window"
                        | "desktop_zoom_crop"
                        | "desktop_inspect_html"
                        | "web_bg_snapshot"
                )
            )
        })
}
pub fn tool(tools: &[Value]) -> Value {
    let names = tools
        .iter()
        .filter_map(|t| t["function"]["name"].as_str())
        .filter(|&n| n != PLAN && n != unread::REQUEST)
        .collect::<Vec<_>>();
    json!({"type":"function","function":{"name":PLAN,"description":"Use exact available tool names only. Omit unknown target fields. Declare evidence before work. Once completed, call again to APPEND only new checks with positions relative to the new group. Set new_output on a post-click snapshot when a generated result is required. Repeat a read for DISTINCT subjects. For a window-level observation either controls or a full bound image may satisfy an inspect check when you set visual_alternative=true and hwnd. Use targets ONLY for observation tools, never actions. For new_output the group MUST include the preceding web_bg_click and after must point to its position. Bind reads by 1-based position, after for a later read of the same object, cell for cells in one verified range. One unplanned source is already linked locally. For multiple unplanned sources cite ONLY latest observed IDs paired with checks, exactly as in source_references. Never mix a citation with targets. A check never grants permission.","parameters":{"type":"object","properties":{
        "checks":{"type":"array","items":{"type":"string","enum":names},"minItems":1,"maxItems":24},
        "observations":{"type":"array","items":{"type":"string"},"maxItems":24},
        "targets":{"type":"array","maxItems":24,"items":{"type":"object","properties":{
          "position":{"type":"integer","minimum":1},"hwnd":{"type":"integer"},"target_id":{"type":"string"},"subject_ref":{"type":"string"},"cell":{"type":"string"},"after":{"type":"integer","minimum":1},"new_output":{"type":"boolean"},"visual_alternative":{"type":"boolean"}
        },"required":["position"],"additionalProperties":false}}
    },"required":["checks"],"additionalProperties":false}}})
}
#[derive(Default)]
struct Check {
    name: String,
    target: Value,
    window: Option<u64>,
    // Only references to runtime evidence. Never store observed content.
    proof: Option<(String, String)>,
    dispatched: Option<u64>,
    #[cfg(windows)]
    field: Option<(u64, u64)>,
}
#[derive(Default)]
pub struct Checklist {
    order: Vec<Check>,
    pub(super) done: usize,
    pub reminded: bool,
    rejected: bool,
    // A failed explicit citation is evidence of an unresolved reference.
    // Do not silently replace it with a locally selected single source.
    invalid_citation: bool,
    seen: std::collections::HashSet<String>,
    observed: bool,
    missing_source: bool,
    receipts: Vec<(String, String, String)>,
    pub cited: bool,
}
fn contains(range: &str, cell: &str) -> bool {
    use crate::win32_desktop::cell_xy;
    let (a, b) = range.split_once(':').unwrap_or((range, range));
    matches!((cell_xy(a),cell_xy(b),cell_xy(cell)),(Some((l,t)),Some((r,b)),Some((x,y))) if (l..=r).contains(&x)&&(t..=b).contains(&y))
}
impl Checklist {
    pub fn cite(&mut self, args: &Value) -> bool {
        self.cited = false;
        self.invalid_citation = true;
        if !self.order.is_empty()
            || self.missing_source
            || args
                .get("targets")
                .is_some_and(|t| t.as_array().is_none_or(|a| !a.is_empty()))
        {
            return false;
        }
        let (Some(names), Some(ids)) = (args["checks"].as_array(), args["observations"].as_array())
        else {
            return false;
        };
        if names.len() != ids.len() || !(1..=24).contains(&names.len()) {
            return false;
        }
        let mut subjects = std::collections::HashSet::new();
        let mut cited = std::collections::HashSet::new();
        for (name, id) in names.iter().zip(ids) {
            let Some((_, o, s)) = self.receipts.iter().find(|(n, o, _)| name == n && id == o)
            else {
                return false;
            };
            if !cited.insert(o)
                || self
                    .receipts
                    .iter()
                    .rev()
                    .find(|(_, _, key)| key == s)
                    .is_none_or(|(_, latest, _)| latest != o)
            {
                return false;
            }
            subjects.insert(s);
        }
        self.cited = subjects.len() == self.seen.len();
        self.invalid_citation = !self.cited;
        self.cited
    }
    // A plan describes verifiable milestones, not a required tool invocation
    // before each step. Hide only this metadata tool during an open group.
    pub fn without_planner(&self, tools: &[Value]) -> Option<Vec<Value>> {
        (self.done < self.order.len() && tools.iter().any(|t| t["function"]["name"] == PLAN)).then(
            || {
                tools
                    .iter()
                    .filter(|t| t["function"]["name"] != PLAN)
                    .cloned()
                    .collect()
            },
        )
    }
    pub fn rejected_plan(&mut self) {
        self.rejected = self.done == self.order.len();
    }
    pub fn plan(&mut self, args: &Value, tools: &[Value]) -> bool {
        let accepted = self.append_plan(args, tools);
        self.rejected = !accepted && self.done == self.order.len();
        accepted
    }
    fn append_plan(&mut self, args: &Value, tools: &[Value]) -> bool {
        if args
            .get("observations")
            .is_some_and(|a| a.as_array().is_none_or(|o| !o.is_empty()))
        {
            return false;
        }
        let Some(rows) = args["checks"].as_array() else {
            return false;
        };
        if self.done != self.order.len() || rows.is_empty() || self.order.len() + rows.len() > 24 {
            return false;
        }
        let mut order = Vec::new();
        for row in rows {
            let Some(name) = row.as_str() else {
                return false;
            };
            if matches!(name, PLAN | unread::REQUEST)
                || !tools.iter().any(|t| t["function"]["name"] == name)
            {
                return false;
            }
            order.push(Check {
                name: name.into(),
                ..Default::default()
            });
        }
        if let Some(targets) = args.get("targets") {
            let Some(list) = targets.as_array().filter(|a| a.len() <= rows.len()) else {
                return false;
            };
            for t in list {
                let Some(i) = t["position"]
                    .as_u64()
                    .filter(|n| *n >= 1 && *n <= order.len() as u64)
                else {
                    return false;
                };
                if t["new_output"] == true
                    && !order[..i as usize - 1]
                        .iter()
                        .any(|c| c.name == "web_bg_click")
                {
                    return false;
                }
                let check = &mut order[i as usize - 1];
                if !check.target.is_null()
                    || !tracked(&check.name)
                    || t.get("visual_alternative").is_some_and(|v| {
                        !v.is_boolean()
                            || (v == true
                                && (check.name != "desktop_inspect_html"
                                    || !t["hwnd"].is_i64()
                                    || !tools.iter().any(|t| {
                                        t["function"]["name"] == "desktop_capture_window"
                                    })))
                    })
                    || t.get("new_output").is_some_and(|v| {
                        !v.is_boolean() || v == true && check.name != "web_bg_snapshot"
                    })
                    || t.get("after")
                        .is_some_and(|a| !a.as_u64().is_some_and(|n| n > 0 && n < i))
                    || t.get("cell").is_some_and(|a| {
                        check.name != "sheet_read_tsv"
                            || a.as_str().and_then(crate::win32_desktop::cell_xy).is_none()
                    })
                    || ["target_id", "subject_ref"].iter().any(|k| {
                        t.get(*k).is_some_and(|s| {
                            s.as_str().is_none_or(|v| v.is_empty() || v.len() > 128)
                        })
                    })
                {
                    return false;
                }
                if let Some(h) = t.get("hwnd") {
                    let Some(pin) = h.as_i64().and_then(crate::observation::pin) else {
                        return false;
                    };
                    check.window = Some(pin);
                }
                check.target = t.clone();
            }
        }
        for c in &mut order {
            if let Some(pos) = c.target["after"].as_u64() {
                c.target["after"] = json!(pos + self.order.len() as u64);
            }
        }
        self.order.extend(order);
        true
    }
    // Bind only the check that was open at dispatch. A later plan cannot
    // retrospectively take credit for a field click.
    #[cfg(windows)]
    pub fn mark_field(&mut self, r: &Value) {
        let Some(c) = self.order.iter_mut().find(|c| c.proof.is_none()) else {
            return;
        };
        let f = &r["field_candidate"];
        if c.name == "desktop_click"
            && c.field.is_none()
            && r["ok"] == true
            && r["execution_status"] == "dispatched"
            && r["review_required"] != true
            && r["outcome_unknown"] != true
        {
            c.field = f["window"].as_u64().zip(f["tick"].as_u64());
        }
    }
    #[cfg(windows)]
    pub fn settle_field(&mut self, binding: (u64, u64)) {
        if let Some(c) = self.order.iter_mut().find(|c| c.proof.is_none()) {
            if c.name == "desktop_click" && c.field == Some(binding) {
                c.proof = Some((
                    format!("w{:016x}", binding.0),
                    format!("field-{}", binding.1),
                ));
                self.done += 1;
            }
        }
    }
    pub fn settle_click(&mut self, id: u64, r: &Value) {
        if let Some(c) = self.order.iter_mut().find(|c| c.proof.is_none()) {
            if c.name == "web_bg_click" && c.dispatched == Some(id) {
                c.proof = Some((
                    r["subject_ref"].as_str().unwrap_or("").into(),
                    format!("action-{id}"),
                ));
                self.done += 1;
            }
        }
    }
    pub fn record(&mut self, name: &str, r: &Value) {
        if r["ok"] != true || r["outcome_unknown"] == true || r["status"] == "tutor_guided" {
            return;
        }
        let read = tracked(name);
        let (subject, obs) = if read {
            self.observed = true;
            self.cited = false;
            let (Some(s), Some(o)) = (r["subject_ref"].as_str(), r["observation_id"].as_str())
            else {
                self.missing_source = true;
                return;
            };
            self.seen.insert(s.into());
            self.receipts.push((name.into(), o.into(), s.into()));
            (s, o)
        } else {
            if name == "web_bg_click" && r["execution_status"] == "dispatched" {
                if let Some(c) = self.order.iter_mut().find(|c| c.proof.is_none()) {
                    if c.name == name && c.dispatched.is_none() {
                        c.dispatched = r["action_ref"].as_u64();
                    }
                }
            }
            if is_mutating_tool(name) && r["execution_status"] != "confirmed" {
                return;
            }
            ("", "")
        };
        let Some(first) = self.order.iter().position(|c| c.proof.is_none()) else {
            return;
        };
        let mut multi = false;
        for i in first..self.order.len() {
            let c = &self.order[i];
            if c.proof.is_some() {
                continue;
            }
            if i != first && (!read || !tracked(&c.name)) {
                break;
            }
            let alternate = c.name == "desktop_inspect_html"
                && c.target["visual_alternative"] == true
                && c.window.is_some()
                && name == "desktop_capture_window"
                && r["evidence_kind"] == "window_image"
                && r["stable_observation"] != false;
            if c.dispatched.is_some() || c.name != name && !alternate {
                continue;
            }
            let t = &c.target;
            if c.window
                .is_some_and(|w| r["window_ref"] != format!("w{w:016x}"))
                || ["subject_ref", "target_id"]
                    .iter()
                    .any(|k| t.get(*k).is_some_and(|s| s != &r[*k]))
            {
                continue;
            }
            if t["new_output"] == true
                && !(r["observed_effect"]["scope"] == "local_view_only"
                    && matches!(
                        r["observed_effect"]["kind"].as_str(),
                        Some("text" | "graphic")
                    )
                    && r["observed_effect"]["action_ref"]
                        .as_u64()
                        .is_some_and(|id| {
                            let dep = t["after"].as_u64().map(|n| &self.order[n as usize - 1]);
                            if let Some(c) = dep.filter(|c| c.name == "web_bg_click") {
                                c.dispatched == Some(id) && c.proof.is_some()
                            } else {
                                self.order[..i].iter().any(|c| {
                                    c.name == "web_bg_click"
                                        && c.dispatched == Some(id)
                                        && c.proof.is_some()
                                })
                            }
                        }))
            {
                continue;
            }
            let cell = t["cell"].as_str();
            if multi && cell.is_none() {
                continue;
            }
            if let Some(cell) = cell {
                if r["readback_verified"] != true
                    || r["truncated"] == true
                    || !r["range"].as_str().is_some_and(|a| contains(a, cell))
                {
                    continue;
                }
            }
            let after = t["after"].as_u64().map(|n| n as usize - 1);
            if let Some(dep) = after {
                let d = &self.order[dep];
                let Some((s, o)) = &d.proof else { continue };
                if o == obs
                    || d.name == name
                        && s != subject
                        && t.get("subject_ref").is_none()
                        && c.window.is_none()
                {
                    continue;
                }
            }
            if read
                && after.is_none()
                && self.order.iter().enumerate().any(|(j, d)| {
                    if d.name != name || d.proof.as_ref().is_none_or(|(s, _)| s != subject) {
                        return false;
                    }
                    if cell
                        .zip(d.target["cell"].as_str())
                        .is_some_and(|(a, b)| !a.eq_ignore_ascii_case(b))
                    {
                        return false;
                    }
                    !self.order[j.min(i)..i.max(j)].iter().any(|k| {
                        !tracked(&k.name) && is_mutating_tool(&k.name) && k.proof.is_some()
                    })
                })
            {
                continue;
            }
            let single = cell.is_none();
            self.order[i].proof = Some((subject.into(), obs.into()));
            self.done += 1;
            if single {
                break;
            }
            multi = true;
        }
    }
    pub fn completed_plan(&self) -> bool {
        self.done > 0 && self.done == self.order.len() && !self.rejected && !self.invalid_citation
    }
    pub fn pending(&self) -> Option<Value> {
        if self.invalid_citation && self.done == self.order.len() {
            return Some(json!({"verified":self.done,"total":self.done+1,"missing_position":self.done+1,
                "available_references":self.references(),
                "instruction":"The explicit citation was invalid. For unplanned observations, cite every latest source with a single plan_checks call using checks and observations. Do not repeat actions or guess identifiers. If the scope cannot be verified report [[INCOMPLETE]]."}));
        }
        if self.rejected && self.done == self.order.len() {
            return Some(
                json!({"verified":self.done,"total":self.done+1,"missing_position":self.done+1,
                "instruction":"The last plan was rejected. Declare only remaining checks. Do not replay completed actions."}),
            );
        }
        let (i, c) = self
            .order
            .iter()
            .enumerate()
            .find(|(_, c)| c.proof.is_none())?;
        Some(
            json!({"verified":self.done,"total":self.order.len(),"next_expected":c.name,"missing_position":i+1,"missing_target":c.target,"instruction":"Only check missing evidence within the original scope. Never open an unrelated object to satisfy a count or repeat a dispatched action."}),
        )
    }
    // For an unplanned answer from one bound surface there is no choice
    // between sources. Attach its actual references locally; do not infer
    // that all records in an app or a wider requested scope were observed.
    pub fn single_source(&self) -> bool {
        self.order.is_empty()
            && !self.missing_source
            && !self.invalid_citation
            && self.seen.len() == 1
            && !self.receipts.is_empty()
    }
    pub fn review_tools(&self, mut tools: Vec<Value>) -> Vec<Value> {
        // During read-only reconciliation a declaration of future work cannot
        // repair a citation. Only expose the currently admissible references.
        if !self.order.is_empty() || self.rejected || self.single_source() || self.receipts.is_empty() {
            tools.retain(|t|t["function"]["name"]!=PLAN);
        } else if let Some(t)=tools.iter_mut().find(|t|t["function"]["name"]==PLAN) {
            let refs=self.references();
            t["function"]["description"]=json!("Cite existing observations only. Pair every current source with its latest reference in the supplied order. Do not plan new work.");
            t["function"]["parameters"]=json!({"type":"object","additionalProperties":false,"required":["checks","observations"],
                "properties":{"checks":{"type":"array","items":{"type":"string","enum":refs["checks"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<std::collections::BTreeSet<_>>() }},
                "observations":{"type":"array","items":{"type":"string","enum":refs["observations"]}}}});
        }
        tools
    }
    pub fn guidance(&self)->Option<Value>{
        if !self.order.is_empty() || self.rejected || self.missing_source || self.receipts.is_empty() || self.cited{
            return None
        }
        if self.single_source(){
            return Some(json!({"binding":"one_source_linked","scope":"observed_only","citation_required":false}))
        }
        Some(json!({"binding":"explicit_citation_required","scope":"observed_only",
            "source_references":self.references()}))
    }
    pub fn references(&self) -> Value {
        let mut unique = std::collections::HashSet::new();
        let mut names = vec![];
        let mut ids = vec![];
        for (n, id, s) in self.receipts.iter().rev() {
            if unique.insert(s) {
                names.push(n);
                ids.push(id);
            }
        }
        json!({"checks":names,"observations":ids})
    }
    pub fn unplanned(&self, english: bool) -> Option<String> {
        if !self.order.is_empty() || !self.observed {
            return None;
        }
        let n = self.seen.len();
        Some(if english {
            format!("Verified sources: {n}. Overall coverage unverified.")
        } else {
            format!("本次可确认读取了 {n} 个对象，尚未核实是否齐全。")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const READ: &str = "desktop_inspect_html";
    fn receipt(s: &str, o: &str) -> Value {
        json!({"ok":true,"subject_ref":s,"observation_id":o})
    }
    #[cfg(windows)]
    #[test]
    fn rc2_field_cannot_confirm_future_or_different_click() {
        let mut c = Checklist::default();
        let row = json!({"field_candidate":{"window":42,"tick":13},"ok":true,"execution_status":"dispatched"});
        c.mark_field(&row);
        for _ in 0..2 {
            c.order.push(Check {
                name: "desktop_click".into(),
                ..Default::default()
            });
        }
        c.settle_field((42, 13));
        assert_eq!(c.done, 0);
        c.mark_field(&row);
        c.settle_field((42, 14));
        c.settle_field((43, 13));
        assert_eq!(c.done, 0);
        c.settle_field((42, 13));
        c.settle_field((42, 13));
        assert_eq!(c.done, 1);
        assert!(c.pending().is_some());
    }
    #[test]
    fn rc2_generated_output_cannot_borrow_a_different_click() {
        let mut c = Checklist::default();
        let tools = vec![
            json!({"function":{"name":"web_bg_click"}}),
            json!({"function":{"name":"web_bg_snapshot"}}),
        ];
        assert!(!c.plan(
            &json!({"checks":["web_bg_snapshot"],"targets":[{"position":1,"new_output":true}]}),
            &tools
        ));
        assert!(c.plan(&json!({"checks":["web_bg_click","web_bg_click","web_bg_snapshot"],"targets":[{"position":3,"after":1,"new_output":true}]}),&tools));
        let mut r = receipt("a", "r");
        for id in [5, 6] {
            c.record(
                "web_bg_click",
                &json!({"ok":true,"execution_status":"dispatched","action_ref":id}),
            );
            c.settle_click(id, &r);
        }
        r["observed_effect"] = json!({"kind":"text","scope":"local_view_only","action_ref":6});
        c.record("web_bg_snapshot", &r);
        assert_eq!(c.done, 2);
    }
    #[test]
    fn of05_alternative_requires_bound_full_view() {
        let mut c = Checklist::default();
        let target = json!({"visual_alternative":true});
        c.order.push(Check {
            name: READ.into(),
            window: Some(1),
            target,
            ..Default::default()
        });
        let mut image = receipt("S", "1");
        image["window_ref"] = json!("w0000000000000002");
        image["evidence_kind"] = json!("window_image");
        c.record("desktop_capture_window", &image);
        image["window_ref"] = json!("w0000000000000001");
        c.record("desktop_zoom_crop", &image);
        image["stable_observation"] = json!(false);
        c.record("desktop_capture_window", &image);
        assert_eq!(c.done, 0);
        image["stable_observation"] = json!(true);
        c.record("desktop_capture_window", &image);
        assert_eq!(c.done, 1);
        assert!(!Checklist::default().plan(
            &json!({"checks":[READ],"targets":[{"position":1,"visual_alternative":true}]}),
            &agent_tools()
        ));
    }
    #[test]
    fn distinct_objects_and_dependencies() {
        let tools = agent_tools();
        for (seq, n) in [("AB", 2), ("BA", 2), ("AA", 1), ("A", 1)] {
            let mut c = Checklist::default();
            assert!(c.plan(&json!({"checks":[READ,READ]}), &tools));
            for (i, k) in seq.chars().enumerate() {
                c.record(READ, &receipt(&k.to_string(), &i.to_string()));
            }
            assert_eq!(c.done, n);
        }
        let mut c = Checklist::default();
        assert!(c.plan(
            &json!({"checks":[READ,READ],"targets":[{"position":2,"after":1}]}),
            &tools
        ));
        c.record(READ, &receipt("A", "1"));
        c.record(READ, &receipt("A", "1"));
        c.record(READ, &receipt("B", "2"));
        assert_eq!(c.done, 1);
        c.record(READ, &receipt("A", "3"));
        assert!(c.pending().is_none());
    }
    #[test]
    fn bound_reads_exclude_stale_or_uncertain_evidence() {
        let mut c = Checklist::default();
        let tools = agent_tools();
        assert!(!c.plan(
            &json!({"checks":[READ],"targets":[{"position":1,"after":1}]}),
            &tools
        ));
        assert!(c.plan(&json!({"checks":[READ,READ],"targets":[{"position":1,"subject_ref":"A"},{"position":2,"subject_ref":"B"}]}),&tools));
        c.record(READ, &receipt("B", "1"));
        c.record(READ, &receipt("recycled", "2"));
        let mut stale = receipt("A", "3");
        stale["outcome_unknown"] = json!(true);
        c.record(READ, &stale);
        assert_eq!(c.done, 1);
        assert_eq!(c.pending().unwrap()["missing_target"]["subject_ref"], "A");
        c.record(READ, &receipt("A", "4"));
        assert!(c.pending().is_none());
    }
    #[test]
    fn one_range_covers_multiple_cells_but_not_another_sheet() {
        let mut c = Checklist::default();
        let read = "sheet_read_tsv";
        assert!(c.plan(
            &json!({"checks":[read,read,read],"targets":[
            {"position":1,"cell":"A1","subject_ref":"sheet1"},
            {"position":2,"cell":"B2","subject_ref":"sheet1"},
            {"position":3,"cell":"B2","subject_ref":"sheet2"}]}),
            &agent_tools()
        ));
        let mut r = receipt("sheet1", "1");
        r["range"] = json!("A1:B2");
        c.record(read, &r);
        assert_eq!(c.done, 0);
        r["readback_verified"] = json!(true);
        c.record(read, &r);
        assert_eq!(c.done, 2);
        r["subject_ref"] = json!("sheet2");
        r["observation_id"] = json!("2");
        c.record(read, &r);
        assert!(c.pending().is_none());
    }
    #[test]
    fn rc3_read_only_review_offers_citations_not_future_plans() {
        let mut c=Checklist::default();
        c.record(READ,&receipt("one","obs-one"));
        assert!(c.review_tools(vec![tool(&agent_tools())]).is_empty());
        c.record(READ,&receipt("two","obs-two"));
        let tools=c.review_tools(vec![tool(&agent_tools())]);
        let schema=&tools[0]["function"]["parameters"];
        assert_eq!(schema["required"],json!(["checks","observations"]));
        assert_eq!(schema["properties"]["observations"]["items"]["enum"],json!(["obs-two","obs-one"]));
        assert!(schema["properties"]["targets"].is_null());
    }
    #[test]
    fn rc4_reference_guidance_never_claims_or_repairs_a_citation(){
        let mut c=Checklist::default();
        c.record(READ,&receipt("A","1"));
        assert_eq!(c.guidance().unwrap()["citation_required"],false);
        c.record(READ,&receipt("B","2"));
        c.record(READ,&receipt("A","3"));
        assert!(!c.cite(&json!({"checks":[READ,READ],"observations":["1","2"]})));
        let latest=c.guidance().unwrap()["source_references"].clone();
        assert_eq!(latest["observations"],json!(["3","2"]));
        assert!(!c.cited && c.pending().is_some());
        assert!(c.cite(&latest));
        assert!(c.pending().is_none() && c.guidance().is_none());
    }
    #[test]
    fn rc3_invalid_references_cannot_fall_back_to_automatic_coverage() {
        let mut c = Checklist::default();
        c.record(READ, &receipt("page", "1"));
        assert!(c.single_source());
        assert!(!c.cite(&json!({"checks":[READ],"observations":["unseen"]})));
        assert!(!c.single_source());
        assert!(c.pending().is_some());
        c.record(READ, &receipt("page", "2"));
        assert!(!c.cite(&json!({"checks":[READ],"observations":["1"]})));
        assert!(c.pending().is_some());
        assert!(c.cite(&json!({"checks":[READ],"observations":["2"]})));
        assert!(c.pending().is_none());
    }

    #[test]
    fn unplanned_does_not_guess_required_count() {
        let mut c = Checklist::default();
        assert!(c.unplanned(false).is_none());
        c.record(READ, &receipt("A", "1"));
        c.record(READ, &receipt("A", "2"));
        assert!(c.unplanned(false).unwrap().contains("1 个对象"));
        assert!(!c.cite(&json!({"checks":[READ],"observations":["forged"]})));
        assert!(c.cite(&json!({"checks":[READ],"observations":["2"]})));
        c.record(READ, &receipt("B", "3"));
        assert!(!c.cited);
        assert!(!c.cite(&json!({"checks":[READ],"observations":["2"]})));
        assert!(c.cite(&json!({"checks":[READ,READ],"observations":["2","3"]})));
    }

    #[test]
    fn of03_open_group_leaves_observation_available() {
        let mut c = Checklist::default();
        let mut tools = agent_tools();
        tools.push(tool(&tools));
        assert!(c.without_planner(&tools).is_none());
        assert!(c.plan(&json!({"checks":[READ]}), &tools));
        let narrowed = c.without_planner(&tools).unwrap();
        assert_eq!(narrowed.len() + 1, tools.len());
        assert!(narrowed.iter().all(|t| t["function"]["name"] != PLAN));
        assert!(narrowed.iter().any(|t| t["function"]["name"] == READ));
        c.rejected_plan();
        assert!(c.pending().is_some());
        c.record(READ, &receipt("a", "o1"));
        assert!(c.pending().is_none());
        assert!(c.without_planner(&tools).is_none());
    }
    #[test]
    fn of03_append_keeps_old_checks_and_needs_bound_result() {
        let mut c = Checklist::default();
        let tools = agent_tools();
        let page = "web_bg_snapshot";
        assert!(c.plan(&json!({"checks":[page]}), &tools));
        assert!(!c.plan(&json!({"checks":[page]}), &tools));
        c.record(page, &receipt("A", "o1"));
        assert!(c.pending().is_none());
        assert!(!c.plan(&json!({"checks":["unknown"]}), &tools));
        assert!(c.pending().is_some());
        assert!(c.plan(&json!({"checks":["web_bg_click",page],"targets":[{"position":2,"after":1,"new_output":true}]}),&tools));
        c.record(
            "web_bg_click",
            &json!({"ok":true,"action_ref":34,"execution_status":"dispatched"}),
        );
        let mut v = receipt("A", "o2");
        c.settle_click(34, &v);
        c.record(page, &v);
        assert_eq!(c.done, 2);
        v["observed_effect"] = json!({"scope":"local_view_only","kind":"text","action_ref":35});
        c.record(page, &v);
        assert!(c.pending().is_some());
        v["observed_effect"]["action_ref"] = json!(34);
        c.record(page, &v);
        assert_eq!(c.done, 3);
        assert!(c.pending().is_none());
    }
    #[test]
    fn of03_initial_plan_shares_only_passive_observations() {
        let call = |n: &str| json!({"function":{"name":n}});
        let calls = [call(PLAN), call("web_bg_snapshot")];
        assert!(initial_plan(&calls, 0, &json!({"observations":[]})));
        assert!(!initial_plan(&calls, 1, &json!({})));
        assert!(!initial_plan(
            &calls,
            0,
            &json!({"observations":["invented"]})
        ));
        for name in ["web_bg_click", "sheet_read_tsv", PLAN, "unknown"] {
            assert!(!initial_plan(&[call(PLAN), call(name)], 0, &json!({})));
        }
        let schema = tool(&[call(READ), call(unread::REQUEST)]);
        assert_eq!(
            schema["function"]["parameters"]["properties"]["checks"]["items"]["enum"],
            json!([READ])
        );
        let mut c = Checklist::default();
        c.record(READ, &receipt("A", "1"));
        c.record(READ, &receipt("A", "2"));
        assert!(!c.cite(&json!({"checks":[READ],"observations":["1"]})));
    }
    #[test]
    fn of03_unplanned_reads_bind_only_real_sources() {
        let mut c = Checklist::default();
        assert!(!c.single_source());
        c.record(READ, &receipt("a", "1"));
        assert!(c.single_source());
        c.record(READ, &receipt("b", "2"));
        assert!(!c.single_source());
        assert!(c.cite(&c.references()));
        c.record(READ, &json!({"ok":true}));
        assert!(!c.cite(&c.references()));
    }
    #[test]
    fn of03_read_after_click_is_bound_and_ordered() {
        let mut c = Checklist::default();
        assert!(c.plan(&json!({"checks":["web_bg_snapshot","web_bg_click","web_bg_snapshot"],"targets":[{"position":3,"after":2}]}),&agent_tools()));
        c.record("web_bg_snapshot", &receipt("S", "o1"));
        c.record(
            "web_bg_click",
            &json!({"ok":true,"action_ref":11,"execution_status":"dispatched"}),
        );
        let v = receipt("S", "o2");
        c.settle_click(10, &v);
        assert_eq!(c.done, 1);
        c.settle_click(11, &v);
        c.record("web_bg_snapshot", &v);
        assert_eq!(c.done, 3);
    }
}
