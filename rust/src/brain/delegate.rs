//! One explicitly delegated text turn. No desktop tools, history, retries or settings writes.
use super::*;

struct Route {
    reference: String,
    config: BrainConfig,
}

fn routes(root: &Path) -> Vec<Route> {
    let Some(saved) = fs::read_to_string(root.join("brain_config.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .filter(Value::is_object)
    else {
        return vec![];
    }; // Never auto-discover an unsaved environment credential.
    let current = BrainConfig::from_saved(&saved);
    let mut result = vec![];
    let mut add = |reference: String, mut cfg: BrainConfig| {
        if cfg.api_key.is_empty() || origin_of(&cfg.base_url).is_empty() || cfg.model.is_empty() {
            return;
        }
        cfg.allow_fallback = false;
        cfg.fallback_api_key.clear();
        result.push(Route {
            reference,
            config: cfg,
        });
    };
    add("active".into(), current.clone());
    if let Some(fallback) = current.fallback_config() {
        add("fallback".into(), fallback);
    }
    let catalog = curated_model_catalog();
    for model in catalog["models"].as_array().into_iter().flatten() {
        let (Some(provider), Some(id)) = (model["provider"].as_str(), model["id"].as_str()) else {
            continue;
        };
        let Some(p) = catalog["providers"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["id"] == provider)
        else {
            continue;
        };
        let base = selected_provider_base(&current, &saved, p);
        if let Ok(cfg) = resolve_model(
            &saved,
            current.clone(),
            provider,
            id,
            base,
            saved["thinking_level"].as_str().unwrap_or("off"),
        ) {
            add(format!("{provider}/{id}"), cfg);
        }
    }
    result
}

fn denied(reason: &str) -> Value {
    json!({"ok":false,"status":reason,"execution_status":"not_executed"})
}

fn blocked(root: &Path) -> Option<&'static str> {
    if KillSwitch::new(root).is_triggered() {
        Some("emergency_stopped")
    } else {
        crate::hitl::blocked()
    }
}

pub(crate) fn handle(root: &Path, args: &Value, transport: &dyn ChatTransport) -> Value {
    let Some(fields) = args.as_object() else {
        return denied("invalid_request");
    };
    if args["model_action"] == "list" && fields.len() == 1 {
        let models: Vec<_> = routes(root)
            .into_iter()
            .map(|r| {
                json!({
                    "model_ref":r.reference,"provider":sanitize_text(&r.config.provider),
                    "model":sanitize_text(&r.config.model),"thinking_level":r.config.thinking_level
                })
            })
            .collect();
        return json!({"ok":true,"default_inference":"host","models":models});
    }
    if args["model_action"] != "ask"
        || fields.keys().any(|k| {
            !matches!(
                k.as_str(),
                "model_action"
                    | "model_ref"
                    | "prompt"
                    | "allow_paid"
                    | "max_output_tokens"
                    | "thinking_level"
            )
        })
    {
        return denied("invalid_request");
    }
    if args["allow_paid"] != true {
        return denied("paid_opt_in_required");
    }
    let Some(prompt) = args["prompt"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 2000)
    else {
        return denied("invalid_prompt");
    };
    if sanitize_text(prompt) != prompt {
        return denied("sensitive_prompt");
    }
    if let Some(reason) = blocked(root) {
        return denied(reason);
    }
    let reference = args.get("model_ref").map_or(Some("active"), Value::as_str);
    let Some(route) = routes(root)
        .into_iter()
        .find(|r| {
            if Some(r.reference.as_str()) == reference {
                return true;
            }
            // Resolve a previously listed Ark reference only against the catalog route.
            reference.and_then(|s| s.strip_prefix("doubao/")).is_some_and(|id| {
                r.reference.starts_with("doubao/")
                    && r.config.model == ARK_TURBO
                    && serving_model("doubao", id, &r.config.base_url) == ARK_TURBO
            })
        })
    else {
        return denied("model_unavailable");
    };
    let mut cfg = route.config;
    if let Some(level) = args.get("thinking_level") {
        // Preserve the previous Turbo preset's medium override on migrated routes.
        let level = if cfg.provider == "doubao" && cfg.model == ARK_TURBO && level == "medium" {
            &json!("high")
        } else {
            level
        };
        let supported = curated_model_catalog()["models"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|m| {
                m["provider"] == cfg.provider
                    && m["id"] == cfg.model
                    && m["thinking_levels"]
                        .as_array()
                        .is_some_and(|levels| levels.contains(level))
            });
        if !supported {
            return denied("unsupported_thinking_level");
        }
        cfg.thinking_level = effective_thinking(
            &cfg.provider,
            &cfg.model,
            level.as_str().unwrap_or_default(),
        );
    }
    let default = if cfg.thinking_level == "off" {
        512
    } else {
        2048
    };
    let Some(limit) = args
        .get("max_output_tokens")
        .map_or(Some(default), Value::as_u64)
        .filter(|n| (64..=4096).contains(n))
    else {
        return denied("invalid_token_limit");
    };
    let estimate = compute_usage_cost_with_cache(&cfg.model, prompt.len() as u64 + 64, 0, limit);
    if estimate > cfg.max_task_usd || check_budget_allowed(root, estimate).is_err() {
        return denied("budget_exceeded");
    }
    let mut body = build_chat_payload(&cfg, &[json!({"role":"user","content":prompt})], &[]);
    body[if cfg.provider == "openai" {
        "max_completion_tokens"
    } else {
        "max_tokens"
    }] = json!(limit);
    let start = std::time::Instant::now();
    let resp = match transport.post_chat(&cfg, &body) {
        Ok(resp) => resp,
        Err(err) => {
            let http = err
                .strip_prefix("HTTP ")
                .and_then(|s| s.get(..3))
                .and_then(|s| s.parse::<u16>().ok());
            return json!({"ok":false,"status":"model_request_failed","execution_status":"failed","http_status":http,"retry_safe":false});
        }
    };
    let u = &resp["usage"];
    let pt = u["prompt_tokens"].as_u64();
    let ct = u["completion_tokens"].as_u64();
    let cached = u["prompt_cache_hit_tokens"]
        .as_u64()
        .or_else(|| u["prompt_tokens_details"]["cached_tokens"].as_u64());
    let gap = u["total_tokens"]
        .as_u64()
        .and_then(|total| total.checked_sub(pt?.checked_add(ct?)?));
    let usage = json!({"prompt_tokens":pt,"completion_tokens":ct,"unattributed_tokens":gap,
        "total_tokens":u["total_tokens"].as_u64().or_else(||pt?.checked_add(ct?)),
        "cached_tokens":cached,"reasoning_tokens":u["completion_tokens_details"]["reasoning_tokens"].as_u64()});
    let cost = pt
        .zip(ct)
        .map(|(p, c)| compute_usage_cost_with_cache(&cfg.model, p, cached.unwrap_or_default(), c));
    if let Some(amount) = cost {
        record_budget_spend(root, amount)
    }
    AuditLogger::new(root).record(
        "mcp_model_turn",
        json!({"model_ref":route.reference,"usage":usage,"cost_usd":cost}),
    );
    let content = resp["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_default();
    let answer = content
        .rsplit_once("</think>")
        .map_or(content, |(_, text)| text)
        .trim();
    let status = if let Some(reason) = blocked(root) {
        reason
    } else if resp["choices"][0]["finish_reason"] == "length" {
        "output_truncated"
    } else if answer.is_empty() || answer.contains("<think>") {
        "no_answer"
    } else {
        "answered"
    };
    let ok = status == "answered";
    json!({"ok":ok,"status":status,"execution_status":if ok {"confirmed"}else{"failed"},
        "model_ref":route.reference,"provider":sanitize_text(&cfg.provider),"model":sanitize_text(&cfg.model),
        "thinking_level":cfg.thinking_level,"max_output_tokens":limit,
        "elapsed_ms":start.elapsed().as_millis(),"usage":usage,"estimated_usd":cost,
        "answer":ok.then(||sanitize_text(answer))})
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fake;
    impl ChatTransport for Fake {
        fn post_chat(&self, cfg: &BrainConfig, payload: &Value) -> Result<Value, String> {
            assert!(!cfg.allow_fallback);
            assert!(payload.get("tools").is_none());
            assert_eq!(
                payload["messages"],
                json!([{"role":"user","content":"fixture question"}])
            );
            assert_eq!(payload["max_tokens"], 128);
            if cfg.provider == "minimax" {
                assert_eq!(cfg.base_url, "https://regional.invalid/v1");
                assert_eq!(cfg.api_key, "regional-only");
                return Err("HTTP 401: private-error".into());
            }
            assert_eq!(cfg.model, "deepseek-flash");
            Ok(
                json!({"choices":[{"message":{"content":"<think>private</think>fixture answer","reasoning_content":"private"}}],
                "usage":{"prompt_tokens":100,"completion_tokens":50,"prompt_tokens_details":{"cached_tokens":20},"secret":"private"}}),
            )
        }
    }

    fn fixture() -> tempfile::TempDir {
        let td = tempfile::tempdir().unwrap();
        atomic_write_json(&td.path().join("brain_config.json"),&json!({
            "provider":"deepseek","model":"deepseek-flash","base_url":"https://active.invalid/v1","api_key":"local-only",
            "provider_base_urls":{"minimax":"https://regional.invalid/v1","zhipu":"https://other.invalid"},
            "provider_keys":{"minimax@https://regional.invalid":"regional-only","zhipu@https://unused.invalid":"unused"},
            "allow_fallback":true,"fallback_api_key":"fallback-only"
        })).unwrap();
        td
    }

    fn request() -> Value {
        json!({"model_action":"ask","prompt":"fixture question","max_output_tokens":128,"allow_paid":true})
    }

    #[test]
    fn ark_previous_reference_uses_current_catalog_route_and_reports_effective_level() {
        struct Ark;
        impl ChatTransport for Ark {
            fn post_chat(&self, cfg: &BrainConfig, payload: &Value) -> Result<Value, String> {
                assert_eq!(cfg.model, ARK_TURBO);
                assert_eq!(payload["model"], ARK_TURBO);
                assert_eq!(payload["reasoning_effort"], "high");
                assert!(payload.get("thinking").is_none());
                Ok(json!({"choices":[{"message":{"content":"OK"}}]}))
            }
        }
        let td = fixture();
        let root = td.path();
        let base = provider_preset("doubao").1;
        save_brain_config_update(root, "doubao", "doubao-seed-2-1-turbo", base, "fixture", false).unwrap();
        let mut ask = request();
        ask["model_ref"] = json!("doubao/doubao-seed-2-1-turbo-260628");
        ask["thinking_level"] = json!("medium");
        let result = handle(root, &ask, &Ark);
        assert_eq!(result["ok"], true);
        assert_eq!(result["model_ref"], format!("doubao/{ARK_TURBO}"));
        assert_eq!(result["thinking_level"], "high");
        save_brain_config_update(root, "doubao", "ep-private", "https://proxy.invalid", "fixture", false).unwrap();
        assert_eq!(handle(root, &ask, &Ark)["status"], "model_unavailable");
    }

    #[test]
    fn saved_routes_keep_origin_and_never_expose_credentials() {
        let td = fixture();
        let list = handle(td.path(), &json!({"model_action":"list"}), &Fake);
        for forbidden in ["invalid", "only", "key_hint", "zhipu", "base_url"] {
            assert!(!list.to_string().contains(forbidden))
        }
        assert!(list["models"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["model_ref"] == "fallback"));
        let mut ask = request();
        ask["model_ref"] = json!("minimax/MiniMax-M4");
        let error = handle(td.path(), &ask, &Fake);
        assert_eq!(error["http_status"], 401);
        assert!(!error.to_string().contains("private"));
        assert!(!td.path().join("budget_ledger.json").exists());
    }

    #[test]
    fn active_turn_counts_usage_without_logging_content_or_switching_models() {
        let td = fixture();
        let path = td.path().join("brain_config.json");
        let before = fs::read(&path).unwrap();
        let result = handle(td.path(), &request(), &Fake);
        assert_eq!(result["answer"], "fixture answer");
        assert_eq!(result["usage"]["total_tokens"], 150);
        assert_eq!(result["usage"]["cached_tokens"], 20);
        assert!(result["usage"]["reasoning_tokens"].is_null());
        assert!(!result.to_string().contains("private"));
        assert!(
            read_budget_status(td.path())["monthly_spend_usd"]
                .as_f64()
                .unwrap()
                > 0.0
        );
        let audit = fs::read_to_string(td.path().join("logs/audit.jsonl")).unwrap();
        assert!(!audit.contains("fixture") && !audit.contains("only"));
        assert_eq!(before, fs::read(path).unwrap());
    }

    #[test]
    fn binary_thinking_is_scoped_and_explicit_caps_win() {
        struct Inspect;
        impl ChatTransport for Inspect {
            fn post_chat(&self, cfg: &BrainConfig, body: &Value) -> Result<Value, String> {
                assert_eq!(
                    body["thinking"]["type"] == "disabled",
                    cfg.thinking_level == "off"
                );
                assert_eq!(
                    body["max_tokens"],
                    if cfg.thinking_level == "off" {
                        512
                    } else {
                        2048
                    }
                );
                Ok(
                    json!({"choices":[{"finish_reason":"length","message":{"content":"partial"}}],
                    "usage":{"prompt_tokens":100,"completion_tokens":10,"total_tokens":150}}),
                )
            }
        }
        let td = fixture();
        let mut args = request();
        args.as_object_mut().unwrap().remove("max_output_tokens");
        for level in ["high", "off"] {
            args["thinking_level"] = json!(level);
            let reply = handle(td.path(), &args, &Inspect);
            assert_eq!(reply["status"], "output_truncated");
            assert!(reply["answer"].is_null());
            assert_eq!(reply["usage"]["unattributed_tokens"], 40);
        }
        assert_eq!(
            effective_thinking("deepseek", "deepseek-flash", "low"),
            "high"
        );
        assert_eq!(effective_thinking("qwen", "qwen3.8-flash", "low"), "high");
        assert_eq!(
            preview_thinking_params("qwen", "qwen3.8-flash", "off")["enable_thinking"],
            false
        );
        assert_eq!(
            handle(td.path(), &request(), &Fake)["max_output_tokens"],
            128
        );
    }

    #[test]
    fn invalid_delegations_stop_before_transport() {
        let td = fixture();
        for patch in [
            json!({"allow_paid":false}),
            json!({"model_ref":"zhipu/glm-5.4"}),
            json!({"base_url":"https://unsafe.invalid"}),
            json!({"prompt":"password=example"}),
            json!({"handoff":"resume"}),
            json!({"max_output_tokens":4097}),
            json!({"thinking_level":"low"}),
            json!({"model_ref":null}),
        ] {
            let mut args = request();
            args.as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            assert_eq!(
                handle(td.path(), &args, &Fake)["execution_status"],
                "not_executed"
            );
        }
        atomic_write_json(
            &td.path().join("budget_ledger.json"),
            &json!({"monthly_spend_usd":95}),
        )
        .unwrap();
        assert_eq!(
            handle(td.path(), &request(), &Fake)["status"],
            "budget_exceeded"
        );
        KillSwitch::new(td.path()).trigger("hold").unwrap();
        assert_eq!(
            handle(td.path(), &request(), &Fake)["status"],
            "emergency_stopped"
        );
    }
}

#[cfg(all(test, windows))]
mod vision;
