//! Explicit account inspection. Never print account-specific IDs or gateway responses.
use super::*;

fn summarize(pid: &str, cat: &Catalog, body: &Value) -> Result<Value, &'static str> {
    let rows = body["data"].as_array().ok_or("invalid_response")?;
    if rows
        .iter()
        .any(|m| m["id"].as_str().is_none_or(str::is_empty))
        || !body["error"].is_null()
    {
        return Err("invalid_response");
    }
    let mut found = vec![];
    let mut absent = vec![];
    for m in &cat.provider(pid).ok_or("no_catalog")?.models {
        if rows.iter().any(|item| item["id"] == m.id) {
            found.push(&m.id);
        } else {
            absent.push(&m.id);
        }
    }
    Ok(
        json!({"ok":true,"provider":pid,"visible_count":rows.len(),"catalog_matches":found,
              "not_listed":absent,"inference_tested":false,"credit_coverage":"unknown"}),
    )
}

pub fn account_models(root: &Path, pid: &str) -> Value {
    if !matches!(pid, "openai" | "deepseek") {
        return json!({"ok":false,"status":"unsupported_provider"});
    }
    let builtin = Catalog::builtin();
    let base = builtin.preset(pid).1;
    let Some((origin, _, key)) = speech_route(root, pid) else {
        return json!({"ok":false,"status":"missing_credentials"});
    };
    if !base.starts_with("https://") || origin != origin_of(base) {
        return json!({"ok":false,"status":"invalid_origin"});
    }
    let url = format!("{}/models", base.trim_end_matches('/'));
    match winhttp_request("GET", &url, &key, "application/json", &[], 10000, |_| {
        Ok(false)
    }) {
        Ok((200, body)) => serde_json::from_str::<Value>(&body)
            .map_err(|_| "invalid_response")
            .and_then(|v| summarize(pid, &model_catalog::passive(root), &v))
            .unwrap_or_else(|status| json!({"ok":false,"status":status})),
        Ok((code, _)) => json!({"ok":false,"http_status":code}),
        Err(_) => json!({"ok":false,"status":"network_error"}),
    }
}

#[test]
fn no_remote_ids_or_billing_claims() {
    let cat = Catalog::builtin();
    let id = cat.preset("openai").0;
    let result = summarize(
        "openai",
        &cat,
        &json!({"data":[{"id":id},{"id":"private-deployment"}]}),
    )
    .unwrap();
    assert_eq!(result["catalog_matches"], json!([id]));
    assert_eq!(result["credit_coverage"], "unknown");
    assert!(!result.to_string().contains("private-deployment"));
    assert!(summarize("openai", &cat, &json!({"data":[{}]})).is_err());
    assert_eq!(
        account_models(Path::new("."), "other")["status"],
        "unsupported_provider"
    );
}

#[test]
#[ignore = "paid explicit synthetic comparison"]
fn paid_catalog_pair() {
    assert_eq!(
        std::env::var("BOB_PILOT_PAID_PAIR").as_deref(),
        Ok("synthetic-only")
    );
    let root = crate::state::default_state_root();
    let catalog = model_catalog::passive(&root);
    let official = Catalog::builtin();
    let mut attempted = 0;
    let mut passed = 0;
    for pid in ["openai", "deepseek"] {
        let high = std::env::var("BP_DEEPSEEK_HIGH").as_deref() == Ok("yes");
        if high && pid != "deepseek" {
            continue;
        }
        let base = official.preset(pid).1;
        let models = &catalog.provider(pid).unwrap().models;
        assert!(!models.is_empty() && models.len() <= 6);
        for entry in models {
            let model = entry.id.as_str();
            for trial in 1..=3 {
                attempted += 1;
                let mut cfg = probe_config(&root, pid, model, base, "auto")
                    .expect("missing official profile");
                assert_eq!(origin_of(&cfg.base_url), origin_of(base));
                let limit = catalog.cost(pid, model, 2048, 0, 512);
                assert!(limit > 0. && limit <= 0.10 && check_budget_allowed(&root, limit).is_ok());
                assert!(
                    cfg.model == model && !crate::safety::KillSwitch::new(&root).is_triggered()
                );
                cfg.thinking_level = route_level(
                    &cfg.catalog,
                    pid,
                    model,
                    base,
                    if pid == "openai" {
                        "low"
                    } else if high {
                        "high"
                    } else {
                        "off"
                    },
                );
                let mut body = probe_payload(&cfg);
                let prompt="Only answer the number. Synthetic table. Counts for A=12 B=19 C=6. Sum the two largest counts.";
                if body.get("input").is_some() {
                    body["input"] = json!(prompt);
                    body["max_output_tokens"] = json!(512);
                } else {
                    body["messages"] = json!([{"role":"user","content":prompt}]);
                    body["max_tokens"] = json!(512);
                }
                let start = std::time::Instant::now();
                let Ok(res) = WinHttpTransport.post_chat(&cfg, &body) else {
                    println!("{pid} unavailable");
                    continue;
                };
                let count = |k: &str| res["usage"][k].as_u64().unwrap_or_default();
                let (pt, ct) = (count("prompt_tokens"), count("completion_tokens"));
                let cost = cfg.catalog.cost(pid, &cfg.model, pt, 0, ct);
                record_budget_spend(&root, cost);
                let pass = res["choices"][0]["message"]["content"]
                    .as_str()
                    .is_some_and(|s| s.trim() == "31");
                println!(
                    "{pid} {} pass={pass} in={pt} out={ct} usd={cost:.7} elapsed_ms={}",
                    cfg.model,
                    start.elapsed().as_millis()
                );
                let numeric = res["choices"][0]["message"]["content"]
                    .as_str()
                    .and_then(|s| s.trim().parse::<u16>().ok());
                println!("trial={trial} synthetic_integer={numeric:?}");
                passed += usize::from(pass && pt > 0 && ct > 0);
            }
        }
    }
    assert_eq!(passed, attempted);
}
