//! A successful dispatch is not proof that the application's state changed.
use serde_json::Value;

fn blocked(v: &Value) -> bool {
    if v["status"].as_str().is_some_and(|s| s.starts_with("continuation_")) {
        return true;
    }
    matches!(
        v["status"].as_str().unwrap_or(""),
        "denied"
            | "formula_not_supported"
            | "denied_browser_mode"
            | "HUMAN_EDITED"
            | "WAITING_FOR_HUMAN"
            | "replay_blocked" | "outside_review" | "verification_required"
            | "input_cleanup_pending"
            | "effect_storage_unavailable"
            | "anchor_unavailable"
            | "denied_sensitive_input"
            | "denied_sensitive_path"
            | "privacy_blacklist"
            | "requires_human_confirm"
            | "mode_observe_only"
            | "mode_tutor_only"
            | "tutor_guided"
            | "emergency_stopped"
            | "cancelled"
            | "desktop_busy"
            | "paused_user_busy"
            | "session_locked"
            | "human_takeover"
            | "focus_lost"
            | "target_changed" | "outside_cooperation" | "point_occluded"
            | "clipboard_changed"
            | "process_unverified" | "self_window" | "invalid_taskbar_request"
            | "screen_scope_required" | "permission_cancelled" | "permission_save_failed"
            | "elevated_window_uipi"
            | "uia_forbidden_process"
            | "uia_slow_blacklisted"
            | "skipped_by_user_steer"
            | "skipped_for_reobserve"
    ) || v["message"]
        .as_str()
        .is_some_and(|m| m.starts_with("privacy_blacklist:"))
        || v["allowed"] == false
}

fn classify(tool: &str, v: &Value) -> &'static str {
    if v["ok"] == false {
        // A later gate cannot undo an already dispatched prefix.
        if [
            "completed_steps",
            "filled_count",
            "completed_inputs",
            "completed_utf16_units",
            "drag_inputs_sent",
        ]
        .iter()
        .any(|&k| v[k].as_u64().unwrap_or(0) > 0)
        {
            return "partially_dispatched";
        }
        if v["status"] == "step_failed" {
            match v["results"][0]["result"]["execution_status"].as_str() {
                Some("partially_dispatched") => return "partially_dispatched",
                Some("not_executed") => return "not_executed",
                _ => {}
            }
        }
    }
    if tool == "clipboard_read_text" && v["message"] == "OpenClipboard failed" {
        return "failed";
    }
    if blocked(v) {
        return "not_executed";
    }
    if v["ok"] != true || v["navigation_failed"] == true {
        return "failed";
    }
    let read_back = matches!(tool, "sheet_read_tsv" | "clipboard_read_text")
        && v["clipboard_changed"] != false
        && v["text"]
            .as_str()
            .is_some_and(|text| !text.trim().is_empty());
    let confirmed_batch = tool == "desktop_batch"
        && v["results"].as_array().is_some_and(|steps| {
            !steps.is_empty()
                && steps
                    .iter()
                    .all(|step| step["result"]["execution_status"] == "confirmed")
        });
    if v["roi_changed"] == true
        || v["readback_verified"] == true
        || confirmed_batch
        || v["navigation_confirmed"] == true
        || tool == "desktop_focus_window"
        || read_back
    {
        "confirmed"
    } else {
        "dispatched"
    }
}

fn sanitize_strings(value: &mut Value) {
    match value {
        Value::String(s) => *s = crate::state::sanitize_text(s),
        Value::Array(values) => values.iter_mut().for_each(sanitize_strings),
        Value::Object(obj) => obj.values_mut().for_each(sanitize_strings),
        _ => {}
    }
}

pub fn finish(tool: &str, mut v: Value) -> Value {
    if !v.is_object() {
        return serde_json::json!({"ok": false, "status": "invalid_result", "execution_status": "failed"});
    }
    if tool == "desktop_batch" && v.get("completed_steps").is_none() {
        v["completed_steps"] = 0.into();
    }
    if tool == "sheet_fill_cells" && v.get("filled_count").is_none() {
        v["filled_count"] = 0.into();
    }
    v["execution_status"] = classify(tool, &v).into();
    if matches!(
        tool,
        "desktop_batch" | "sheet_read_tsv" | "sheet_fill_cells"
    ) {
        sanitize_strings(&mut v);
    }
    v
}

pub fn action(v: Value) -> Value {
    finish("", v)
}

/// Shared by both dispatchers, including early exits. Leave observations alone.
/// A click may acquire independent ROI evidence after the Win32 call returns.
pub fn tool_update(name: &str, v: &Value) -> Option<Value> {
    let tool = name.strip_prefix("pilot_").unwrap_or(name);
    if v.get("execution_status").is_some() && v["roi_changed"] != true {
        return None;
    }
    if v["ok"] == false
        || blocked(v)
        || v["roi_changed"] == true
        || matches!(
            tool,
            "desktop_focus_window"
                | "clipboard_read_text"
                | "clipboard_stage_draft"
                | "launch_clean_edge"
                | "browser_open_url"
                | "desktop_batch"
                | "sheet_read_tsv"
                | "sheet_fill_cells"
        )
    {
        Some(finish(tool, v.clone()))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn evidence_is_specific_to_the_action() {
        assert_eq!(
            classify(
                "sheet_read_tsv",
                &json!({"ok":true, "text":"old", "clipboard_changed":false})
            ),
            "dispatched"
        );
        assert_eq!(
            classify(
                "",
                &json!({"ok":false, "status":"input_failed", "completed_inputs":0})
            ),
            "failed"
        );
        assert_eq!(
            classify(
                "",
                &json!({"ok":false, "status":"input_failed", "completed_inputs":1})
            ),
            "partially_dispatched"
        );
        let mut click = action(json!({"ok": true, "status": "ok", "screen_changed": true}));
        assert_eq!(click["execution_status"], "dispatched");
        click["roi_changed"] = true.into();
        assert_eq!(
            tool_update("pilot_desktop_click", &click).unwrap()["execution_status"],
            "confirmed"
        );
        assert_eq!(
            classify("desktop_focus_window", &json!({"ok":true})),
            "confirmed"
        );
        assert_eq!(
            classify("sheet_read_tsv", &json!({"ok":true, "text":"a\tb"})),
            "confirmed"
        );
        assert_eq!(
            classify("sheet_read_tsv", &json!({"ok":true, "text":""})),
            "dispatched"
        );
        assert_eq!(
            classify("web_bg_click", &json!({"ok":true, "text":"button"})),
            "dispatched"
        );
        assert_eq!(
            classify("", &json!({"ok":false, "status":"element_not_found"})),
            "failed"
        );
        assert_eq!(
            classify("", &json!({"ok":true, "navigation_failed":true})),
            "failed"
        );
    }

    #[test]
    fn guards_keep_legacy_fields_even_for_guidance() {
        for status in [
            "tutor_guided",
            "outside_review",
            "verification_required",
            "mode_observe_only",
            "mode_tutor_only",
            "denied",
            "emergency_stopped",
            "paused_user_busy",
            "session_locked",
            "human_takeover",
            "focus_lost",
            "requires_human_confirm",
            "denied_sensitive_input",
            "privacy_blacklist",
            "desktop_busy",
        ] {
            let ok = status == "tutor_guided";
            let v = tool_update("desktop_click", &json!({"ok":ok, "status":status})).unwrap();
            assert_eq!(v["execution_status"], "not_executed");
            assert_eq!(v["ok"], ok);
            assert_eq!(v["status"], status);
        }
        assert_eq!(
            classify(
                "",
                &json!({"ok":false, "status":"cdp_unavailable", "message":"privacy_blacklist: blocked"})
            ),
            "not_executed"
        );
    }

    #[test]
    fn partial_progress_precedes_stop_and_nested_text_is_redacted() {
        let mut v = json!({"ok":false, "status":"step_failed", "completed_steps":0,
            "results":[{"op":"password=example", "result":{"execution_status":"not_executed", "message":"token=example"}}]});
        assert_eq!(classify("desktop_batch", &v), "not_executed");
        v["completed_steps"] = 1.into();
        let out = tool_update("pilot_desktop_batch", &v).unwrap();
        assert!(!out.to_string().contains("example"));
        assert_eq!(out["completed_steps"], 1);
        assert_eq!(out["execution_status"], "partially_dispatched");
        let cells = finish(
            "sheet_fill_cells",
            json!({"ok":false,"status":"emergency_stopped","filled_count":2,"message":"secret=example"}),
        );
        assert_eq!(cells["execution_status"], "partially_dispatched");
        assert_eq!(cells["filled_count"], 2);
        assert!(!cells.to_string().contains("example"));
    }
}

/// Count target outcomes separately from dispatch attempts. Never infer save/submit
/// from a changed rectangle or even from a successful cell readback.
pub fn summarize(name: &str, args: &Value, mut v: Value) -> Value {
    use serde_json::json;
    let (key, sheet) = match name.trim_start_matches("pilot_") {
        "sheet_fill_cells" => ("cells", true),
        "desktop_batch" => ("steps", false),
        _ => return v,
    };
    let Some(items) = args[key].as_array() else {
        return v;
    };
    let n = items.len() as u64;
    let count = |k: &str| v[k].as_u64().unwrap_or(0);
    let protected = count("skipped_human_edited").min(n);
    let mut sent = 0;
    let mut verified = 0;
    let mut failed = 0;
    if sheet {
        sent = count("filled_count") + u64::from(v["write_uncertain"] == true);
        verified = count("verified_count");
    } else if let Some(steps) = v["results"].as_array() {
        for step in steps {
            if step["skipped"] == true {
                continue;
            }
            let r = &step["result"];
            match r["execution_status"].as_str() {
                Some("confirmed" | "dispatched" | "partially_dispatched") => {
                    sent += 1;
                    if r["readback_verified"] == true
                        || step["op"] == "focus" && r["execution_status"] == "confirmed"
                    {
                        verified += 1;
                    }
                }
                Some("failed") if r["outcome_unknown"] == true => sent += 1,
                Some("failed") => failed += 1,
                _ => (),
            }
        }
    }
    sent = sent.min(n - protected);
    verified = verified.min(sent);
    if v["execution_status"] == "failed" && sent + protected < n && v["outcome_unknown"] != true {
        failed = failed.max(1);
    }
    failed = failed.min(n - protected - sent);
    let uncertain = sent - verified;
    let left = n - protected - sent - failed;
    let next = if uncertain > 0 {
        "check_result_only"
    } else if failed > 0 {
        "review_failure"
    } else if left > 0 {
        "reconcile_before_resume"
    } else if protected > 0 {
        "review_protected"
    } else {
        "review_evidence"
    };
    v["task_summary"] = json!({"planned":n,"verified":verified,"protected":protected,
        "uncertain":uncertain,"failed":failed,"not_started":left,"dispatched":sent,
        "next":next,"evidence":if sheet{"cell_values_only"}else{"step_results_only"}});
    v
}

#[test]
fn exclusive_counts_and_uncertain_inputs() {
    use serde_json::json;
    let v = summarize(
        "pilot_sheet_fill_cells",
        &json!({"cells":vec![0;36]}),
        json!({"filled_count":34,"verified_count":32,"skipped_human_edited":2}),
    );
    let s = &v["task_summary"];
    assert!(
        s["verified"] == 32
            && s["protected"] == 2
            && s["uncertain"] == 2
            && s["not_started"] == 0
            && s["next"] == "check_result_only"
    );
    let r = summarize(
        "desktop_batch",
        &json!({"steps":[1,2,3,4,5]}),
        json!({
        "skipped_human_edited":1,"results":[{"skipped":true},
        {"op":"focus","result":{"execution_status":"confirmed"}},
        {"op":"click","result":{"execution_status":"confirmed","roi_changed":true}},
        {"result":{"execution_status":"failed"}}]}),
    );
    for key in [
        "verified",
        "protected",
        "uncertain",
        "failed",
        "not_started",
    ] {
        assert_eq!(r["task_summary"][key], 1);
    }
}
