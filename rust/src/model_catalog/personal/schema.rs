//! A small, closed JSON Schema vocabulary. The published contract and input
//! validation share field lists, required keys, length bounds and enums.
use super::*;

fn object(required: &[&str], properties: Value) -> Value {
    json!({"type":"object","additionalProperties":false,"properties":properties,"required":required})
}
fn levels() -> Value {
    json!({"type":"array","uniqueItems":true,"maxItems":8,
        "description":"Use off for vendor none. Exclude auto (provider default). Use on only with thinking.type.",
        "items":{"enum":["off","on","minimal","low","medium","high","xhigh","max"]}})
}
fn evidence(mut properties: Value, required: &[&str]) -> Value {
    properties["verified"] = json!({"const":true});
    properties["sources"] = sources();
    properties["verified_date"] = date();
    let mut keys = vec!["verified", "sources", "verified_date"];
    keys.extend(required);
    json!({"oneOf":[object(&["verified"],json!({"verified":{"const":false}})),object(&keys,properties)]})
}
fn sources() -> Value {
    json!({"type":"array","minItems":1,"maxItems":5,"uniqueItems":true,
     "items":{"type":"string","maxLength":512,"pattern":r"^https://[a-zA-Z0-9.-]+(:[0-9]+)?(/[a-zA-Z0-9._~%+:/=-]*)?$"}})
}
fn date() -> Value {
    json!({"type":"string","pattern":"^[0-9]{4}-[0-9]{2}-[0-9]{2}$","format":"date"})
}

pub fn schema() -> Value {
    let price = json!({"type":"number","minimum":0,"maximum":1_000_000_000});
    let limit = json!({"type":"integer","minimum":1,"maximum":1000000000});
    let mut s = object(
        &[
            "provider",
            "id",
            "api_protocol",
            "capabilities",
            "verified_date",
            "sources",
        ],
        json!({
           "provider":{"type":"string","maxLength":128,"pattern":"^[a-z0-9][a-z0-9_.-]*$"},
           "id":{"type":"string","maxLength":256,"pattern":"^[A-Za-z0-9][A-Za-z0-9._+:/-]*$"},
           "label":{"type":"string","minLength":1,"maxLength":128},
           "tier":{"type":"string","maxLength":32,"pattern":"^[a-zA-Z0-9_.-]+$"},
           "api_protocol":{"enum":["chat","responses"]},
           "context_window":limit,"max_tokens":limit,
           "input_usd":price,"cached_input_usd":price,"output_usd":price,
           "sources":sources(),"verified_date":date(),
           "capabilities":{"type":"array","minItems":1,"maxItems":10,"uniqueItems":true,
               "items":{"enum":["chat","code","vision","image_input","reasoning","tool_use","tool_calls","agent","computer_use"]}},
           "vision":evidence(json!({"image_input":{"type":"boolean"}}),&["image_input"]),
           "thinking":evidence(json!({
               "parameter":{"description":"Standard Chat uses reasoning_effort. Responses uses reasoning.effort. Explicit nested Chat gateways use reasoning.effort.", "enum":["reasoning_effort","reasoning.effort","deepseek","thinking.type","none"]},
               "levels":levels(),"chat_levels":levels(),"can_disable":{"type":"boolean"},
               "recommended":{"type":"string","maxLength":12},"default":{"type":"string","maxLength":12}
           }),&["parameter","levels","can_disable"])
        }),
    );
    s["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
    s["title"] = json!("BobPilot AF-01 personal model entry v1");
    s["description"]=json!("One complete model record plus provider. See catalog guide. Use catalog validate for semantic constraints and current provider availability.");
    s
}

fn date_ok(s: &str) -> bool {
    let (Ok(y), Ok(m), Ok(d)) = (
        s[..4].parse::<u32>(),
        s[5..7].parse::<u32>(),
        s[8..].parse::<u32>(),
    ) else {
        return false;
    };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    if y < 2000 || d == 0 || d > days {
        return false;
    }
    let years = y - 1;
    let ordinal = years * 365 + years / 4 - years / 100
        + years / 400
        + [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][m as usize - 1]
        + u32::from(leap && m > 2)
        + d;
    u64::from(ordinal) <= 719163 + now() / 86400
}

/// Paths are built only from schema-owned names and numeric array offsets.
/// Do not echo arbitrary keys, input values or provider responses.
#[derive(Debug)]
pub struct Problem {
    pub code: &'static str,
    pub detail: Option<Value>,
}
impl From<&'static str> for Problem {
    fn from(code: &'static str) -> Self {
        let info = match code {
            "provider_not_configured" => {
                Some(("/provider", "Use a provider shown by catalog list --brief"))
            }
            "protocol_conflict" => Some((
                "/api_protocol",
                "Match the existing route shown by catalog describe",
            )),
            "migration_conflict" => {
                Some(("/id", "Check the current provider ID and replacement rules"))
            }
            "forbidden_field" => Some((
                "",
                "Remove credential or authentication fields. Only public metadata is permitted",
            )),
            "invalid_json" => Some(("", "Provide one UTF-8 JSON object")),
            _ => None,
        };
        Self {
            code,
            detail: info.map(|(path, hint)| json!({"path":path,"hint":hint})),
        }
    }
}
impl Problem {
    fn at(code: &'static str, path: &str, hint: &str) -> Self {
        Self {
            code,
            detail: Some(json!({"path":path,"hint":hint})),
        }
    }
    fn allowed(mut self, values: &Value) -> Self {
        if let Some(d) = &mut self.detail {
            d["allowed"] = values.clone();
        }
        self
    }
    pub fn receipt(&self) -> Value {
        let status = match self.code {
            "write_failed" | "readback_failed" | "serialization_failed" => "failed",
            _ => "not_executed",
        };
        let mut v = json!({"ok":false,"error":self.code,"execution_status":status});
        if let Some(d) = &self.detail {
            v["detail"] = d.clone()
        }
        v
    }
}
fn check(v: &Value, s: &Value, path: &str) -> Result<(), Problem> {
    let bad = |hint: &str| Problem::at("invalid_entry_schema", path, hint);
    if let Some(c) = s.get("const") {
        return if v == c {
            Ok(())
        } else {
            Err(bad("Use the required constant").allowed(&json!([c])))
        };
    }
    if let Some(opts) = s["enum"].as_array() {
        if opts.contains(v) {
            return Ok(());
        }
        let hint = if path.starts_with("/thinking/levels/")
            || path.starts_with("/thinking/chat_levels/")
        {
            "Use a supported level. Store vendor none as off. Omit auto from explicit levels"
        } else {
            "Choose one of the allowed values"
        };
        return Err(bad(hint).allowed(&s["enum"]));
    }
    if let Some(choices) = s["oneOf"].as_array() {
        // Both evidence alternatives are closed objects discriminated by verified.
        let verified = v["verified"].as_bool().ok_or_else(|| {
            Problem::at(
                "invalid_entry_schema",
                &format!("{path}/verified"),
                "Set verified to a boolean",
            )
            .allowed(&json!([false, true]))
        })?;
        let branch = choices
            .iter()
            .find(|o| o["properties"]["verified"]["const"] == verified)
            .expect("evidence schema");
        return check(v, branch, path);
    }
    match s["type"].as_str() {
        Some("object") => {
            let map = v.as_object().ok_or_else(|| bad("Expected an object"))?;
            let props = &s["properties"];
            for key in s["required"].as_array().unwrap() {
                let k = key.as_str().unwrap();
                if !map.contains_key(k) {
                    return Err(Problem::at(
                        "invalid_entry_schema",
                        &format!("{path}/{k}"),
                        "Required field missing",
                    ));
                }
            }
            for (k, x) in map {
                let sub =
                    props.get(k).ok_or_else(|| {
                        bad("Remove fields outside this object's allowed keys").allowed(&json!(
                            props.as_object().unwrap().keys().collect::<Vec<_>>()
                        ))
                    })?;
                check(x, sub, &format!("{path}/{k}"))?;
            }
        }
        Some("array") => {
            let a = v.as_array().ok_or_else(|| bad("Expected an array"))?;
            let min = s["minItems"].as_u64().unwrap_or(0);
            let max = s["maxItems"].as_u64().unwrap();
            if !(min..=max).contains(&(a.len() as u64)) {
                return Err(bad(&format!("Provide {min} to {max} items")));
            }
            for (i, x) in a.iter().enumerate() {
                let child = format!("{path}/{i}");
                if a[..i].contains(x) {
                    return Err(Problem::at(
                        "invalid_entry_schema",
                        &child,
                        "Remove duplicate item",
                    ));
                }
                check(x, &s["items"], &child)?;
            }
        }
        Some("boolean") => {
            if !v.is_boolean() {
                return Err(bad("Expected a boolean"));
            }
        }
        Some("integer" | "number") => {
            let min = s["minimum"].as_f64().unwrap();
            let max = s["maximum"].as_f64().unwrap();
            if (s["type"] == "integer" && !v.is_u64())
                || !v.as_f64().is_some_and(|x| (min..=max).contains(&x))
            {
                return Err(bad(&format!(
                    "Expected {} in range {min} to {max}",
                    s["type"].as_str().unwrap()
                )));
            }
        }
        Some("string") => {
            let t = v.as_str().ok_or_else(|| bad("Expected a string"))?;
            let min = s["minLength"].as_u64().unwrap_or(0);
            let max = s["maxLength"].as_u64().unwrap_or(512);
            if !(min..=max).contains(&(t.chars().count() as u64)) {
                return Err(bad(&format!("Expected {min} to {max} characters")));
            }
            if t.chars().any(char::is_control) || crate::state::sanitize_text(t) != t {
                return Err(bad(
                    "Use public text without credentials or control characters",
                ));
            }
            if let Some(pattern) = s["pattern"].as_str() {
                static PATTERNS: OnceLock<BTreeMap<String, regex::Regex>> = OnceLock::new();
                let pats = PATTERNS.get_or_init(|| {
                    fn collect(v: &Value, patterns: &mut BTreeMap<String, regex::Regex>) {
                        if let Some(p) = v["pattern"].as_str() {
                            patterns.insert(p.to_string(), regex::Regex::new(p).unwrap());
                        }
                        if let Some(obj) = v.as_object() {
                            for child in obj.values() {
                                collect(child, patterns)
                            }
                        }
                        if let Some(a) = v.as_array() {
                            for child in a {
                                collect(child, patterns)
                            }
                        }
                    }
                    let mut result = BTreeMap::new();
                    collect(&schema(), &mut result);
                    result
                });

                if !pats.get(pattern).is_some_and(|re| re.is_match(t)) {
                    let hint = if path.contains("/sources/") {
                        "Use a public HTTPS URL without query, fragment or credentials"
                    } else if s["format"] == "date" {
                        "Use YYYY-MM-DD"
                    } else {
                        "Check the field pattern in catalog schema"
                    };
                    return Err(bad(hint));
                }
            }
            if s["format"] == "date" && !date_ok(t) {
                return Err(bad("Use a valid YYYY-MM-DD from 2000 through today (UTC)"));
            }
        }
        _ => return Err(bad("Unsupported schema type")),
    }
    Ok(())
}
pub(super) fn parse(entry: &Value) -> Result<Model, Problem> {
    static SPEC: OnceLock<Value> = OnceLock::new();
    if forbidden(entry) {
        return Err("forbidden_field".into());
    }
    check(entry, SPEC.get_or_init(schema), "")?;
    let record: Model = serde_json::from_value(entry.clone()).map_err(|_| "invalid_model")?;
    if record.id.ends_with('/')
        || record.id.contains("..")
        || record.id.contains("//")
        || record.id.to_ascii_lowercase().starts_with("sk-")
    {
        return Err(Problem::at(
            "invalid_id",
            "/id",
            "Use an exact public model ID without empty path components or credentials",
        ));
    }
    if !record.capabilities.iter().any(|s| s == "chat") {
        return Err(Problem::at(
            "chat_required",
            "/capabilities",
            "Include chat",
        ));
    }
    for (i, u) in entry["sources"].as_array().unwrap().iter().enumerate() {
        if !valid_url(u.as_str().unwrap()) {
            return Err(Problem::at(
                "invalid_source",
                &format!("/sources/{i}"),
                "Use a valid public HTTPS source",
            ));
        }
    }
    if record.context_window > 0 && record.max_tokens > record.context_window {
        return Err(Problem::at(
            "invalid_token_limits",
            "/max_tokens",
            "Must not exceed context_window",
        ));
    }
    if record
        .cached_input_usd
        .is_some_and(|n| record.input_usd.is_none_or(|input| input < n))
    {
        return Err(Problem::at(
            "invalid_cached_price",
            "/cached_input_usd",
            "Supply input_usd and keep the cached price at or below it",
        ));
    }
    let positive = record
        .capabilities
        .iter()
        .any(|s| s == "vision" || s == "image_input");
    if positive && entry["vision"]["verified"] != true
        || entry["vision"]["verified"] == true && record.vision_status() == "unknown"
    {
        return Err(Problem::at("vision_evidence_mismatch","/vision","Verified image_input must match the vision or image_input capability. Omit both flags if unknown"));
    }
    if entry["thinking"]["verified"] == true {
        if !record.thinking.verified {
            let raw: super::super::thinking::Thinking =
                serde_json::from_value(entry["thinking"].clone())
                    .map_err(|_| "invalid_thinking")?;
            if let Some((field, hint)) = raw.issue() {
                let mut problem =
                    Problem::at("invalid_thinking", &format!("/thinking/{field}"), hint);
                if matches!(field, "default" | "recommended" | "chat_levels") {
                    let mut allowed = entry["thinking"]["levels"].clone();
                    if field != "chat_levels" {
                        allowed
                            .as_array_mut()
                            .unwrap()
                            .push(json!(if field == "default" {
                                "unknown"
                            } else {
                                "auto"
                            }))
                    }
                    problem = problem.allowed(&allowed);
                }
                return Err(problem);
            }
            return Err("invalid_thinking".into());
        }
        if record.api_protocol == "responses"
            && !matches!(
                record.thinking.parameter.as_str(),
                "reasoning_effort" | "reasoning.effort" | "none"
            )
        {
            return Err(Problem::at(
                "invalid_thinking",
                "/thinking/parameter",
                "Use a Responses-compatible control",
            )
            .allowed(&json!(["reasoning_effort", "reasoning.effort", "none"])));
        }
    }
    Ok(record)
}
