//! Local v1 recipes. All steps are preflighted before the first side effect.
use crate::safety::{ActionGate, ActionRequest, KillSwitch};
use crate::state::sanitize_text;
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

fn safe_name(name: &str) -> bool {
    (1..=61).contains(&name.len())
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && sanitize_text(name) == name
        && !matches!(
            name.to_ascii_lowercase().as_str(),
            "con" | "aux" | "prn" | "nul"
        )
}

fn load(root: &Path, name: &str) -> Result<Value, &'static str> {
    if !safe_name(name) {
        return Err("invalid_recipe_name");
    }
    let path = root.join("recipes").join(format!("{name}.json"));
    let meta = fs::symlink_metadata(&path).map_err(|_| "recipe_missing")?;
    if !meta.is_file() || meta.len() > 65536 {
        return Err("invalid_recipe");
    }
    let raw = fs::read_to_string(path).map_err(|_| "invalid_recipe")?;
    let v: Value = serde_json::from_str(&raw).map_err(|_| "invalid_recipe")?;
    if v["name"] != name
        || v.get("version").is_some_and(|n| n != 1)
        || sanitize_text(&v.to_string()) != v.to_string()
    {
        return Err("invalid_recipe");
    }
    Ok(v)
}

fn list(root: &Path) -> Value {
    let mut names = vec![];
    if let Ok(entries) = fs::read_dir(root.join("recipes")) {
        for entry in entries.flatten().take(500) {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if let Some(name) = path.file_stem().and_then(|s| s.to_str()) {
                if load(root, name).is_ok() {
                    names.push(name.to_owned());
                }
            }
        }
    }
    names.sort();
    json!({"ok":true,"status":"ok","recipes":names})
}

fn render(template: &str, params: &Value, url: bool) -> Result<String, &'static str> {
    let mut remaining = template;
    let mut value = String::new();
    while let Some((prefix, rest)) = remaining.split_once("{{") {
        let (name, tail) = rest.split_once("}}").ok_or("invalid_template")?;
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err("invalid_template");
        }
        let part = params[name].as_str().ok_or("invalid_params")?;
        if part.len() > 4096 || part.chars().any(char::is_control) {
            return Err("invalid_params");
        }
        value.push_str(prefix);
        if url {
            value.push_str(&crate::cdp::percent_encode_query(part));
        } else {
            value.push_str(part);
        }
        if value.len() > 8192 {
            return Err("invalid_params");
        }
        remaining = tail;
    }
    value.push_str(remaining);
    if value.len() > 8192 || sanitize_text(&value) != value || value.contains("}}") {
        return Err("invalid_params");
    }
    Ok(value)
}

fn plan(recipe: &Value, params: &Value) -> Result<Vec<Value>, &'static str> {
    let origin = recipe["origin"]
        .as_str()
        .ok_or("missing_origin")?
        .trim_end_matches('/');
    let host = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
        .ok_or("invalid_origin")?;
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'))
    {
        return Err("invalid_origin");
    }
    let steps = recipe["steps"].as_array().ok_or("invalid_steps")?;
    if !(1..=32).contains(&steps.len()) {
        return Err("invalid_steps");
    }
    steps
        .iter()
        .map(|s| {
            let action = s["action"].as_str().ok_or("invalid_step")?;
            let mut op = json!({"action":action,"origin":origin});
            match action {
                "goto" => {
                    let template = s["url_template"].as_str().ok_or("invalid_url")?;
                    if template != origin && !template.starts_with(&format!("{origin}/")) {
                        return Err("origin_mismatch");
                    }
                    let url = render(template, params, true)?;
                    if url.contains('\\')
                        || crate::win32_desktop::validate_http_url_for_browser(&url).is_err()
                    {
                        return Err("invalid_url");
                    }
                    op["url"] = json!(url);
                }
                "scroll" => op["dy"] = json!(s["dy"].as_i64().unwrap_or(500).clamp(-4000, 4000)),
                "type_label" | "click_label" => {
                    let label = s["target_label"].as_str().unwrap_or("").trim();
                    if label.is_empty() || label.len() > 320 || sanitize_text(label) != label {
                        return Err("invalid_label");
                    }
                    let low = label.to_lowercase();
                    if [
                        "支付",
                        "付款",
                        "提交",
                        "删除",
                        "发送",
                        "转账",
                        "购买",
                        "密码",
                        "验证码",
                        "send",
                        "delete",
                        "pay",
                        "submit",
                        "checkout",
                        "password",
                    ]
                    .iter()
                    .any(|k| low.contains(k))
                    {
                        return Err("requires_human_confirm");
                    }
                    op["label"] = json!(label);
                    op["role"] = json!(s["role_hint"].as_str().unwrap_or(""));
                    if action == "type_label" {
                        let val = render(
                            s["text_template"].as_str().ok_or("invalid_template")?,
                            params,
                            false,
                        )?;
                        if val.is_empty() || val.chars().count() > 1000 {
                            return Err("invalid_params");
                        }
                        op["text"] = json!(val);
                    }
                }
                _ => return Err("denied"),
            }
            Ok(op)
        })
        .collect()
}

fn stopped(status: &str, results: Vec<Value>) -> Value {
    let n = results.len();
    let note = if n > 0 {
        "partially_dispatched"
    } else if matches!(
        status,
        "denied"
            | "requires_human_confirm"
            | "origin_mismatch"
            | "privacy_blacklist"
            | "cancelled"
            | "emergency_stopped"
            | "denied_browser_mode"
            | "mode_observe_only"
            | "mode_tutor_only"
            | "denied_sensitive_input"
    ) {
        "not_executed"
    } else {
        "failed"
    };
    json!({"ok":false,"status":status,"execution_status":note,"completed_steps":n,"stopped_at_step":n+1,"results":results})
}

fn replay(
    root: &Path,
    plan: &[Value],
    cancel: Option<&AtomicBool>,
    mut execute: impl FnMut(&Value, &ActionGate) -> Result<bool, &'static str>,
) -> Value {
    let ks = KillSwitch::new(root);
    let mut results = vec![];
    let mut verified = true;
    for step in plan {
        if ks.is_triggered() {
            return stopped("emergency_stopped", results);
        }
        if cancel.is_some_and(|f| f.load(Ordering::Acquire)) {
            return stopped("cancelled", results);
        }
        let gate = ActionGate::from_state_root(root);
        if let Some(err) = gate.check_control_mode("recipe_replay").or_else(||gate.check_browser_mode("recipe_replay")) {
            return stopped(err["status"].as_str().unwrap_or("denied"), results);
        }
        let action = match step["action"].as_str().unwrap_or("") {
            "goto" => "navigate",
            "type_label" => "type_draft",
            "scroll" => "scroll",
            _ => "click_element",
        };
        let url = step["url"]
            .as_str()
            .or(step["origin"].as_str())
            .unwrap_or("");
        let dec = gate.evaluate(
            &ActionRequest {
                channel: "browser".into(),
                action: action.into(),
                origin_or_process: url.into(),
                target: step["label"].as_str().unwrap_or("").into(),
                ..Default::default()
            },
            false,
        );
        if !dec.allowed {
            return stopped("denied", results);
        }
        // Reserve before the first possible effect. A partial recipe cannot
        // be restarted by changing its name or by going through browser_act.
        let route=match crate::effects::Attempt::web_route(root,url){
            Ok(a)=>a,
            Err(e)=>{
                let mut r=stopped(e["status"].as_str().unwrap_or("replay_blocked"),results);
                r["review_required"]=json!(true);
                r["next"]=json!("check_result_only");
                return r
            }
        };
        match execute(step, &gate) {
            Err(s) => {
                let mut r=stopped(s,results);
                if matches!(s,"cdp_eval_error"|"readback_mismatch"|"navigation_failed"|"navigation_unverified"|"page_not_ready"){
                    r["outcome_unknown"]=json!(true);
                }
                route.finish(&mut r);
                return r
            },
            Ok(confirmed) => {
                let mut receipt=json!({"ok":true});
                route.finish(&mut receipt);
                verified &= confirmed;
                results.push(
                    json!({"step":results.len()+1,"action":step["action"],"ok":true,
                    "execution_status":if confirmed {"confirmed"}else{"dispatched"}}),
                );
                if receipt["review_required"]==true {
                    let mut r=stopped("effect_storage_unavailable",results);
                    r["review_required"]=json!(true);
                    return r
                }
            }
        }
    }
    json!({"ok":true,"status":"ok","execution_status":if verified{"confirmed"}else{"dispatched"},
        "completed_steps":results.len(),"results":results,"model_calls":0})
}

pub fn run(root: &Path, action: &str, args: &Value, cancel: Option<&AtomicBool>) -> Value {
    if action == "recipe_list" {
        return list(root);
    }
    if KillSwitch::new(root).is_triggered() {
        return stopped("emergency_stopped", vec![]);
    }
    if action == "recipe_replay" {
        let gate=ActionGate::from_state_root(root);
        if let Some(err) = gate.check_control_mode("recipe_replay").or_else(||gate.check_browser_mode("recipe_replay")) {
            return stopped(err["status"].as_str().unwrap_or("denied"), vec![]);
        }
    }
    let name = args["recipe_name"].as_str().unwrap_or("");
    let plan = match load(root, name).and_then(|r| plan(&r, &args["params"])) {
        Ok(p) => p,
        Err(s) => return stopped(s, vec![]),
    };
    if action == "recipe_validate" {
        return json!({"ok":true,"status":"validated","step_count":plan.len()});
    }
    if action != "recipe_replay" {
        return stopped("invalid_action", vec![]);
    }
    let port = args["port"]
        .as_u64()
        .and_then(|v| u16::try_from(v).ok())
        .unwrap_or(crate::cdp::DEFAULT_CDP_PORT);
    let mut tab = crate::cdp::RecipeTab::default();
    let result = replay(root, &plan, cancel, |step, gate| {
        tab.execute(step, gate, port)
    });
    crate::state::AuditLogger::new(root).record(
        "recipe_replay",
        json!({"status":result["status"],"completed_steps":result["completed_steps"]}),
    );
    result
}

pub fn command(root: &Path, text: &str, cancel: Option<&AtomicBool>) -> Value {
    let mut parts = text.trim().splitn(3, ' ');
    let action = match parts.next() {
        Some("list") => "recipe_list",
        Some("replay") => "recipe_replay",
        Some("validate") => "recipe_validate",
        _ => {
            return stopped(
                "usage: /recipe list | validate NAME [JSON] | replay NAME [JSON]",
                vec![],
            )
        }
    };
    let name = parts.next().unwrap_or("");
    let Ok(params) = serde_json::from_str::<Value>(parts.next().unwrap_or("{}")) else {
        return stopped("invalid_params", vec![]);
    };
    if !params.is_object() {
        return stopped("invalid_params", vec![]);
    }
    run(
        root,
        action,
        &json!({"recipe_name":name,"params":params}),
        cancel,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_template_stays_on_origin_and_cannot_escape_the_store() {
        let spec = json!({"origin":"https://demo.invalid","steps":[{"action":"goto","url_template":"https://demo.invalid/search?q={{q}}"}]});
        assert_eq!(
            plan(&spec, &json!({"q":"a &b"})).unwrap()[0]["url"],
            "https://demo.invalid/search?q=a%20%26b"
        );
        assert!(plan(&spec, &json!({})).is_err());
        assert!(!safe_name("../outside"));
        let mut bad = spec;
        bad["steps"][0]["url_template"] = json!("https://demo.invalid.other/path");
        assert!(plan(&bad, &json!({})).is_err());
    }
    #[test]
    fn stop_between_recipe_steps_keeps_count_without_replay() {
        let temp = tempfile::tempdir().unwrap();
        crate::state::save_prefs_patch(temp.path(),json!({"control_mode":"copilot"}).as_object().unwrap()).unwrap();
        let plan = vec![json!({"action":"scroll","origin":"https://demo.invalid"}); 3];
        let mut calls = 0;
        let v = replay(temp.path(), &plan, None, |_, _| {
            calls += 1;
            KillSwitch::new(temp.path()).trigger("test").unwrap();
            Ok(true)
        });
        assert_eq!(calls, 1);
        assert_eq!(v["completed_steps"], 1);
        assert_eq!(v["execution_status"], "partially_dispatched");
    }

    #[test]
    fn of02_recipe_rechecks_channel_before_each_step() {
        let td=tempfile::tempdir().unwrap();
        let root=td.path();
        crate::state::save_prefs_patch(root,json!({"control_mode":"copilot","browser_mode":"auto"}).as_object().unwrap()).unwrap();
        let mut calls=0;
        let r=replay(root,&vec![json!({"action":"scroll","origin":"https://demo.invalid"});2],None,|_,_|{
            calls+=1;
            crate::state::save_prefs_patch(root,json!({"browser_mode":"user_edge"}).as_object().unwrap()).unwrap();
            Ok(true)
        });
        assert_eq!(calls,1);
        assert_eq!(r["status"],"denied_browser_mode");
        assert_eq!(r["completed_steps"],1);
        assert_eq!(run(root,"recipe_replay",&json!({}),None)["status"],"denied_browser_mode");
    }
    #[test]
    fn of02_recipe_lost_reply_is_not_a_clean_failure() {
        let td=tempfile::tempdir().unwrap();
        crate::state::save_prefs_patch(td.path(),json!({"control_mode":"copilot"}).as_object().unwrap()).unwrap();
        let steps=[json!({"action":"click_label","origin":"https://demo.invalid"})];
        let r=replay(td.path(),&steps,None,|_,_|Err("cdp_eval_error"));
        assert_eq!(r["outcome_unknown"],true);
        let r=replay(td.path(),&steps,None,|_,_|panic!("replayed"));
        assert_eq!(r["status"],"replay_blocked");
    }
}
