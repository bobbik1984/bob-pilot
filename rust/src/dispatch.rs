//! Local action facts. Nothing in the caller's arguments is evidence of dispatch.
use crate::{effects, hitl, observation, receipt, safety::ActionGate};
use serde_json::{json, Value};
use std::path::Path;

pub fn action<'a>(name: &'a str, args: &Value) -> &'a str {
    match name.trim_start_matches("pilot_") {
        "browser_act" => match args["action"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "goto" => "web_bg_open",
            "type" => "web_bg_type",
            "click" | "scroll_list" => "web_bg_click",
            "recipe_replay" => "recipe_replay",
            "recipe_list" => "recipe_list",
            "recipe_validate" => "recipe_validate",
            _ => "browser_act",
        },
        "browser_snapshot" => "web_bg_snapshot",
        "browser_open" if args["channel"] == "default" => "browser_open_url",
        "browser_open" => "web_bg_open",
        other => other,
    }
}

pub struct Attempt {
    source: observation::Source,
    effect: Option<effects::Attempt>,
}
impl Attempt {
    pub fn begin(
        root: &Path,
        gate: &ActionGate,
        name: &str,
        args: &Value,
        stopped: bool,
    ) -> Result<Self, Value> {
        if let Some(v) = crate::safety::reject_external_grant(name, args) {
            return Err(v);
        }
        if name == "pilot_browser_open"
            && args.get("channel").is_some()
            && !(args["channel"] == "work"
                || args["channel"] == "default" && args.get("port").is_none())
        {
            return Err(
                json!({"ok":false,"status":"invalid_browser_channel","execution_status":"not_executed"}),
            );
        }
        let kind = action(name, args);
        let web = kind.starts_with("web_bg_") || kind == "recipe_replay";
        if stopped
            && (!hitl::background(kind)
                || web
                || matches!(
                    kind,
                    "clipboard_stage_draft" | "browser_open_url" | "launch_clean_edge"
                ))
        {
            return Err(hitl::reject("emergency_stopped"));
        }
        if web {
            if let Some(v) = gate
                .check_control_mode(kind)
                .or_else(|| gate.check_browser_mode(kind))
            {
                return Err(v);
            }
        }
        if !stopped {
            if let Some(v) = hitl::current()
                .and_then(|s| s.before(if kind == "recipe_replay" { kind } else { name }, args))
            {
                return Err(v);
            }
        }
        #[cfg(windows)]
        if let Err(code) = crate::continuity::begin(kind,args) {
            return Err(hitl::reject(code));
        }
        let effect = effects::Attempt::desktop(root, name, args).map_err(|mut v| {
            #[cfg(windows)]
            crate::continuity::finish(kind, &mut v);
            v
        })?;
        Ok(Self {
            source: observation::Source::before(name, args),
            effect,
        })
    }
    pub fn finish(self, name: &str, args: &Value, mut v: Value) -> Value {
        v = receipt::tool_update(name, &v).unwrap_or(v);
        v = receipt::summarize(name, args, v);
        effects::complete(self.effect, &mut v);
        self.source.attach(name, args, &mut v);
        facts(name, args, &mut v, false);
        #[cfg(windows)]
        crate::continuity::finish(action(name, args), &mut v);
        v
    }
}
// A fallback is a new observation. Retain the original UIA result separately.
// Never convert an action receipt, an unbound image or a privacy denial to success.
pub(crate) fn recovered_image(v: &mut Value) -> bool {
    if v["ok"]!=true || v["status"]!="window_image" || v["evidence_kind"]!="window_image"
        || !v["subject_ref"].is_string() || !v["window_ref"].is_string() || !v["observation_id"].is_string()
        || v["value_redacted"]==true || v["outcome_unknown"]==true
        || !matches!(v["uia_status"].as_str(),Some("uia_timeout"|"uia_slow_blacklisted"|"ok")) {
        return false;
    }
    if let Some(previous)=v.get("execution_status").cloned(){v["uia_execution_status"]=previous;}
    v["execution_status"]=json!("confirmed");
    facts("desktop_inspect_html",&Value::Null,v,false);
    true
}

#[test]
fn of04_image_gets_its_own_receipt() {
    let mut v=json!({"ok":true,"uia_status":"uia_timeout","execution_status":"failed","status":"window_image",
        "evidence_kind":"window_image","subject_ref":"s","window_ref":"w"});
    assert!(!recovered_image(&mut v));
    v["observation_id"]=json!("o");
    v["uia_status"]=json!("privacy_blacklist");
    assert!(!recovered_image(&mut v));
    v["uia_status"]=json!("uia_timeout");
    assert!(recovered_image(&mut v));
    assert_eq!(v["execution_status"],"confirmed");
    assert_eq!(v["uia_execution_status"],"failed");
    assert_eq!(v["action_facts"]["phase"],"observed");
}

pub fn denied(name: &str, args: &Value, mut v: Value) -> Value {
    v = receipt::tool_update(name, &v).unwrap_or(v);
    facts(name, args, &mut v, true);
    v
}

// A modal may appear *after* an action. Drop the frame and private data,
// while retaining the local receipt so a handoff cannot look like zero input.
pub fn handoff(value: &Value) -> Value {
    let mut r = hitl::reject("WAITING_FOR_HUMAN");
    for key in [
        "action_facts",
        "execution_status",
        "review_required",
        "outcome_unknown",
        "do_not_replay",
        "completed_steps",
        "button_events",
        "dispatch_count",
    ] {
        if let Some(v) = value.get(key) {
            r[key] = v.clone();
        }
    }
    r
}

// Keep the original five grades. For example an interrupted click can have a
// known prefix even though the later focus check failed.
fn facts(name: &str, args: &Value, v: &mut Value, refused: bool) {
    if !v.is_object() {
        return;
    }
    let kind = action(name, args);
    let channel = if kind.starts_with("web_bg_") || kind.starts_with("recipe_") {
        "cdp"
    } else if kind == "browser_open_url" {
        "shell"
    } else if v["status"] == "tutor_guided" {
        "guide"
    } else if kind.starts_with("sheet_") && v["channel"] == "excel_native" {
        "worksheet"
    } else if !hitl::background(kind) {
        "desktop"
    } else if observation::tracked(kind)
        || matches!(kind, "desktop_list_windows" | "desktop_capture_screen")
    {
        "observation"
    } else {
        return;
    };
    let unknown = v["outcome_unknown"] == true || v["write_uncertain"] == true;
    let prefix = [
        "completed_inputs",
        "completed_steps",
        "drag_inputs_sent",
        "filled_count",
        "completed_utf16_units",
    ]
    .iter()
    .any(|&k| v[k].as_u64().is_some_and(|n| n > 0));
    let phase = if refused {
        "not_sent"
    } else if v["execution_status"] == "partially_dispatched" || (prefix && v["ok"] == false) {
        "prefix"
    } else if kind == "sheet_read_tsv"
        && channel == "worksheet"
        && v["ok"] == true
        && v["readback_verified"] == true
    {
        "observed"
    } else if channel=="observation" && v["ok"]==true && v["evidence_kind"]=="window_image"
        && v["observation_id"].is_string() && !unknown {
        "observed"
    } else if v["clicked_px"].is_array() && v["ok"] == true {
        "sent"
    } else if unknown {
        "unknown"
    } else if v["dispatch_count"] == 0 || v["button_events"] == 0 || v["status"] == "tutor_guided" {
        "not_sent"
    } else if matches!(
        v["execution_status"].as_str(),
        Some("confirmed" | "dispatched")
    ) {
        "sent"
    } else if v["execution_status"] == "not_executed"
        && !matches!(
            v["status"].as_str(),
            Some("session_locked" | "focus_lost" | "human_takeover" | "paused_user_busy" | "target_changed")
        )
    {
        "not_sent"
    } else if v["ok"] == true && (observation::tracked(kind) || channel == "observation") {
        "observed"
    } else {
        "unknown"
    };
    v["action_facts"] = json!({"channel":channel,"phase":phase,
        "readback":v["readback_verified"]==true || v["selection_verified"]==true,
        "return_unverified":v["return_unverified"]==true || v["focus_returned"]==false || v["pointer_returned"]==false,
        "cleanup_pending":v["input_cleanup_pending"]==true||v["release_pending"].as_u64().unwrap_or(0)>0,
        "hold":v["review_required"]==true||v["replay_hold"]==true});
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn of02_dispatch_prefix_and_handback_are_independent() {
        for (mut r, expected) in [
            (json!({"ok":false,"status":"focus_lost"}), "unknown"),
            (
                json!({"ok":false,"status":"focus_lost","dispatch_count":0}),
                "not_sent",
            ),
            (
                json!({"ok":false,"status":"focus_lost","completed_inputs":1}),
                "prefix",
            ),
            (
                json!({"ok":true,"clicked_px":[1,1],"return_unverified":true,"selection_verified":true,"review_required":true,"outcome_unknown":true}),
                "sent",
            ),
        ] {
            facts("pilot_desktop_click", &Value::Null, &mut r, false);
            assert_eq!(r["action_facts"]["phase"], expected);
            if expected == "sent" {
                for k in ["return_unverified", "readback", "hold"] {
                    assert_eq!(r["action_facts"][k], true)
                }
            }
        }
    }
    #[test]
    fn of02_handoff_and_passive_sheet_keep_local_facts() {
        for name in ["pilot_sheet_read_tsv", "sheet_read_tsv"] {
            let mut r = json!({"ok":true,"channel":"excel_native","execution_status":"confirmed","readback_verified":true});
            facts(name, &json!({}), &mut r, false);
            assert_eq!(r["action_facts"]["phase"], "observed");
            assert_eq!(r["action_facts"]["channel"], "worksheet");
        }
        let mut r =
            json!({"ok":true,"execution_status":"dispatched","text":"fixture","button_events":2});
        facts("desktop_click", &json!({}), &mut r, false);
        let safe = handoff(&r);
        assert_eq!(safe["action_facts"]["phase"], "sent");
        assert_eq!(safe["execution_status"], "dispatched");
        assert_eq!(safe["status"], "WAITING_FOR_HUMAN");
        assert!(safe.get("text").is_none());
    }
    #[test]
    fn of02_same_gate_for_both_entries() {
        let root = tempfile::tempdir().unwrap();
        let mut gate = ActionGate::new();
        gate.control_mode = "observe".into();
        for (name, args) in [
            ("pilot_browser_act", json!({"action":" CLICK "})),
            ("web_bg_click", json!({})),
        ] {
            for stop in [false, true] {
                let v = Attempt::begin(root.path(), &gate, name, &args, stop)
                    .err()
                    .unwrap();
                let r = denied(name, &args, v);
                assert_eq!(r["execution_status"], "not_executed");
                assert_eq!(r["action_facts"]["phase"], "not_sent");
                assert_eq!(effects::status(root.path())["pending_operations"], 0);
            }
        }
    }
}
