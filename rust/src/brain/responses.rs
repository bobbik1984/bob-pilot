//! OpenAI Responses API adapter for GPT-6 family tool calling & vision inputs.
//! Verified 2026-12-21: `gpt-6.1-terra` and `gpt-6.2-sol` require `/v1/responses`
//! when combining images and tool calls (Chat Completions returns HTTP 400).

use super::{Catalog, BrainConfig};
use serde_json::{json, Map, Value};

/// Returns true when the configured route should use OpenAI's `/responses` endpoint.
pub(crate) fn uses_responses_api(cfg: &BrainConfig) -> bool {
    route(&cfg.catalog, &cfg.provider, &cfg.model, &cfg.base_url)
}

pub(super) fn route(cat:&Catalog, pid:&str, id:&str, url:&str)->bool {
    let b=url.trim_end_matches('/').to_ascii_lowercase();
    !b.ends_with("/chat/completions") && (b.ends_with("/responses") || cat.responses(pid,id))
}

/// Resolves the Responses API endpoint URL from a configured OpenAI base URL.
pub(crate) fn responses_endpoint(cfg: &BrainConfig) -> String {
    let b = cfg.base_url.trim_end_matches('/');
    if b.ends_with("/responses") {
        b.to_string()
    } else if let Some(prefix) = b.strip_suffix("/chat/completions") {
        format!("{prefix}/responses")
    } else {
        format!("{b}/responses")
    }
}

/// Converts internal Chat-format messages & tools into an OpenAI Responses API request payload.
pub(crate) fn build_responses_payload(
    cfg: &BrainConfig,
    messages: &[Value],
    tools: &[Value],
    max_output_tokens: Option<u64>,
) -> Value {
    let mut instructions: Vec<String> = Vec::new();
    let mut input: Vec<Value> = Vec::new();

    for msg in messages {
        let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("");
        match role {
            "system" => {
                if let Some(s) = msg.get("content").and_then(|v| v.as_str()) {
                    if !s.is_empty() {
                        instructions.push(s.to_string());
                    }
                }
            }
            "user" => {
                let mut parts: Vec<Value> = Vec::new();
                if let Some(s) = msg.get("content").and_then(|v| v.as_str()) {
                    parts.push(json!({ "type": "input_text", "text": s }));
                } else if let Some(arr) = msg.get("content").and_then(|v| v.as_array()) {
                    for p in arr {
                        match p.get("type").and_then(|v| v.as_str()) {
                            Some("text") => {
                                if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                                    parts.push(json!({ "type": "input_text", "text": t }));
                                }
                            }
                            Some("image_url") => {
                                if let Some(url) = p
                                    .get("image_url")
                                    .and_then(|v| v.get("url"))
                                    .and_then(|v| v.as_str())
                                {
                                    parts.push(json!({
                                        "type": "input_image",
                                        "image_url": url
                                    }));
                                } else if let Some(url) = p.get("image_url").and_then(|v| v.as_str()) {
                                    parts.push(json!({
                                        "type": "input_image",
                                        "image_url": url
                                    }));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                if !parts.is_empty() {
                    input.push(json!({ "role": "user", "content": parts }));
                }
            }
            "assistant" => {
                if let Some(s) = msg.get("content").and_then(|v| v.as_str()) {
                    if !s.is_empty() {
                        input.push(json!({
                            "type": "message",
                            "role": "assistant",
                            "content": [{ "type": "output_text", "text": s }]
                        }));
                    }
                }
                if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                    for tc in tcs {
                        let call_id = tc.get("id").and_then(|v| v.as_str()).unwrap_or("");
                        let name = tc
                            .get("function")
                            .and_then(|f| f.get("name"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let args = tc
                            .get("function")
                            .and_then(|f| f.get("arguments"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("{}");
                        if !name.is_empty() {
                            input.push(json!({
                                "type": "function_call",
                                "call_id": call_id,
                                "name": name,
                                "arguments": args
                            }));
                        }
                    }
                }
            }
            "tool" => {
                let call_id = msg.get("tool_call_id").and_then(|v| v.as_str()).unwrap_or("");
                let output = msg.get("content").and_then(|v| v.as_str()).unwrap_or("");
                input.push(json!({
                    "type": "function_call_output",
                    "call_id": call_id,
                    "output": output
                }));
            }
            _ => {}
        }
    }

    let mut obj = Map::new();
    obj.insert("model".to_string(), json!(cfg.model));
    obj.insert("store".to_string(), json!(false));
    if !instructions.is_empty() {
        obj.insert("instructions".to_string(), json!(instructions.join("\n\n")));
    }
    obj.insert("input".to_string(), Value::Array(input));

    if !tools.is_empty() {
        let flat_tools: Vec<Value> = tools
            .iter()
            .filter_map(|t| {
                let f = t.get("function")?;
                let name = f.get("name")?.as_str()?;
                let mut item = Map::new();
                item.insert("type".to_string(), json!("function"));
                // Tool schemas deliberately use optional fields (e.g. tutor-only arguments).
                item.insert("strict".to_string(), json!(false));
                item.insert("name".to_string(), json!(name));
                if let Some(d) = f.get("description") {
                    item.insert("description".to_string(), d.clone());
                }
                if let Some(p) = f.get("parameters") {
                    item.insert("parameters".to_string(), p.clone());
                }
                Some(Value::Object(item))
            })
            .collect();
        if !flat_tools.is_empty() {
            obj.insert("tools".to_string(), Value::Array(flat_tools));
        }
    }

    if let Value::Object(extra)=cfg.catalog.fields(&cfg.provider,&cfg.model,&cfg.thinking_level,true) {
        obj.extend(extra);
    }
    if let Some(max_tok) = max_output_tokens {
        obj.insert("max_output_tokens".to_string(), json!(max_tok));
    }

    Value::Object(obj)
}

/// Normalizes an OpenAI Responses API JSON body into the Chat-compatible shape
/// expected by `run_agent_turn` and `ping_model_connectivity`.
pub(crate) fn normalize_responses_output(resp: &Value) -> Result<Value, String> {
    if let Some(err) = resp.get("error").filter(|v| !v.is_null()) {
        let msg = err
            .get("message")
            .and_then(|v| v.as_str())
            .or_else(|| err.as_str())
            .unwrap_or("responses_error");
        return Err(format!("Responses API error: {msg}"));
    }

    if resp["status"]=="incomplete" && resp["incomplete_details"]["reason"]!="max_output_tokens"
        || resp["status"].as_str().is_some_and(|s| !matches!(s,"completed"|"incomplete")) {
        return Err("response_not_completed".into());
    }
    let mut calls=std::collections::HashSet::new();
    let mut texts: Vec<String> = Vec::new();
    let mut tool_calls: Vec<Value> = Vec::new();

    if let Some(items) = resp.get("output").and_then(|v| v.as_array()) {
        for item in items {
            match item.get("type").and_then(|v| v.as_str()) {
                Some("message") => {
                    if let Some(parts) = item.get("content").and_then(|v| v.as_array()) {
                        for p in parts {
                            if p.get("type").and_then(|v| v.as_str()) == Some("output_text") {
                                if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                                    texts.push(t.to_string());
                                }
                            }
                        }
                    }
                }
                Some("function_call") => {
                    let call_id = item
                        .get("call_id")
                        .or_else(|| item.get("id"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let arguments = match item.get("arguments") {
                        Some(Value::String(s)) => s.clone(),
                        Some(other) => serde_json::to_string(other).unwrap_or_else(|_| "{}".into()),
                        None => "{}".into(),
                    };
                    if resp["status"]!="completed" || item["status"].as_str().is_some_and(|s|s!="completed")
                        || name.is_empty() || call_id.is_empty() || !calls.insert(call_id)
                        || item.get("arguments").is_none()
                        || !serde_json::from_str::<Value>(&arguments).is_ok_and(|v|v.is_object()) {
                        return Err("invalid_response_tool_call".into());
                    }
                    {
                        tool_calls.push(json!({
                            "id": call_id,
                            "type": "function",
                            "function": {
                                "name": name,
                                "arguments": arguments
                            }
                        }));
                    }
                }
                _ => {}
            }
        }
    }

    let finish_reason = if resp.get("status").and_then(|v| v.as_str()) == Some("incomplete")
        && resp
            .get("incomplete_details")
            .and_then(|d| d.get("reason"))
            .and_then(|v| v.as_str())
            == Some("max_output_tokens")
    {
        "length"
    } else if !tool_calls.is_empty() {
        "tool_calls"
    } else {
        "stop"
    };

    let mut message = Map::new();
    message.insert("role".to_string(), json!("assistant"));
    message.insert("content".to_string(), json!(texts.join("")));
    if !tool_calls.is_empty() {
        message.insert("tool_calls".to_string(), Value::Array(tool_calls));
    }

    let mut out = Map::new();
    if let Some(m) = resp.get("model") {
        out.insert("model".to_string(), m.clone());
    }
    out.insert(
        "choices".to_string(),
        json!([{
            "index": 0,
            "finish_reason": finish_reason,
            "message": Value::Object(message)
        }]),
    );

    if let Some(u) = resp.get("usage").and_then(|v| v.as_object()) {
        let pt = u.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
        let ct = u.get("output_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
        let cached = u
            .get("input_tokens_details")
            .and_then(|d| d.get("cached_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let total = u
            .get("total_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(pt + ct);
        out.insert(
            "usage".to_string(),
            json!({
                "prompt_tokens": pt,
                "completion_tokens": ct,
                "total_tokens": total,
                "prompt_tokens_details": { "cached_tokens": cached }
            }),
        );
    }

    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_cfg(provider: &str, model: &str, base_url: &str, thinking: &str) -> BrainConfig {
        BrainConfig {
            catalog: crate::model_catalog::Catalog::builtin(),
            provider: provider.into(),
            model: model.into(),
            base_url: base_url.into(),
            api_key: "sk-test".into(),
            supports_vision: true,
            thinking_level: thinking.into(),
            max_steps: 25,
            max_task_secs: 180,
            max_task_usd: 0.2,
            max_image_edge: 0,
            allow_fallback: false,
            fallback_provider: String::new(),
            fallback_model: String::new(),
            fallback_base_url: String::new(),
            fallback_api_key: String::new(),
        }
    }

    #[test]
    fn uses_responses_only_for_openai_gpt6_not_explicit_chat() {
        let terra = test_cfg("openai", "gpt-6.1-terra", "https://api.openai.com/v1", "low");
        let sol = test_cfg("openai", "gpt-6.2-sol", "https://api.openai.com/v1", "off");
        let explicit_chat = test_cfg(
            "openai",
            "gpt-6.1-terra",
            "https://api.openai.com/v1/chat/completions",
            "low",
        );
        let gemini = test_cfg("gemini", "gemini-helium", "https://generativelanguage.googleapis.com/v1beta/openai", "low");
        assert!(uses_responses_api(&terra));
        assert!(uses_responses_api(&sol));
        assert!(!uses_responses_api(&explicit_chat));
        assert!(!uses_responses_api(&gemini));
        assert_eq!(responses_endpoint(&terra), "https://api.openai.com/v1/responses");
    }

    #[test]
    fn builds_multiturn_responses_payload_with_image_and_tools() {
        let cfg = test_cfg("openai", "gpt-6.1-terra", "https://api.openai.com/v1", "low");
        let msgs = vec![
            json!({ "role": "system", "content": "Be safe." }),
            json!({
                "role": "user",
                "content": [
                    { "type": "text", "text": "Find button" },
                    { "type": "image_url", "image_url": { "url": "data:image/png;base64,AA==" } }
                ]
            }),
            json!({
                "role": "assistant",
                "content": "",
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": { "name": "desktop_click", "arguments": "{\"x_norm\":100,\"y_norm\":200}" }
                }]
            }),
            json!({
                "role": "tool",
                "tool_call_id": "call_1",
                "content": "{\"ok\":true}"
            }),
        ];
        let tools = vec![json!({
            "type": "function",
            "function": {
                "name": "desktop_click",
                "description": "Click normalized coords",
                "parameters": { "type": "object", "properties": {} }
            }
        })];
        let payload = build_responses_payload(&cfg, &msgs, &tools, Some(512));
        assert_eq!(payload["model"], "gpt-6.1-terra");
        assert_eq!(payload["store"], false);
        assert_eq!(payload["instructions"], "Be safe.");
        assert_eq!(payload["reasoning"]["effort"], "low");
        assert_eq!(payload["max_output_tokens"], 512);
        assert_eq!(payload["tools"][0]["name"], "desktop_click");
        assert_eq!(payload["input"][0]["content"][1]["type"], "input_image");
        assert_eq!(payload["input"][1]["type"], "function_call");
        assert_eq!(payload["input"][1]["call_id"], "call_1");
        assert_eq!(payload["input"][2]["type"], "function_call_output");
        assert_eq!(payload["input"][2]["call_id"], "call_1");
    }

    #[test]
    fn normalizes_tool_calls_usage_and_truncation() {
        let ok_resp = json!({
            "model": "gpt-6.1-terra",
            "status": "completed",
            "output": [
                { "type": "message", "content": [{ "type": "output_text", "text": "Clicking now." }] },
                { "type": "function_call", "call_id": "fc_9", "name": "desktop_click", "arguments": "{\"x_norm\":50,\"y_norm\":60}" }
            ],
            "usage": {
                "input_tokens": 200,
                "output_tokens": 40,
                "total_tokens": 240,
                "input_tokens_details": { "cached_tokens": 120 }
            }
        });
        let norm = normalize_responses_output(&ok_resp).unwrap();
        assert_eq!(norm["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(norm["choices"][0]["message"]["content"], "Clicking now.");
        assert_eq!(norm["choices"][0]["message"]["tool_calls"][0]["id"], "fc_9");
        assert_eq!(norm["usage"]["prompt_tokens"], 200);
        assert_eq!(norm["usage"]["completion_tokens"], 40);
        assert_eq!(norm["usage"]["prompt_tokens_details"]["cached_tokens"], 120);

        let trunc = json!({
            "model": "gpt-6.2-sol",
            "status": "incomplete",
            "incomplete_details": { "reason": "max_output_tokens" },
            "output": []
        });
        let norm_t = normalize_responses_output(&trunc).unwrap();
        assert_eq!(norm_t["choices"][0]["finish_reason"], "length");
    }
}

#[test]
fn reject_unfinished_invalid_and_duplicate_calls() {
    let call=json!({"type":"function_call","name":"desktop_click","call_id":"a","arguments":"{}"});
    for status in ["incomplete","failed","cancelled","in_progress"] {
        assert!(normalize_responses_output(&json!({"status":status,"output":[call]})).is_err());
    }
    assert!(normalize_responses_output(&json!({"status":"completed","output":[call,call]})).is_err());
    let mut bad=call;
    bad["arguments"]=json!("[]");
    assert!(normalize_responses_output(&json!({"status":"completed","output":[bad]})).is_err());
}
