//! Declarative per-model controls. No model-family inference or arbitrary JSON templates.
use super::*;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Thinking {
    pub verified: bool,
    pub parameter: String,
    pub levels: Vec<String>,
    pub default: String,
    pub recommended: String,
    pub can_disable: bool,
    pub verified_date: String,
    pub sources: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_levels: Option<Vec<String>>,
}

pub(super) fn read_rule<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Thinking, D::Error> {
    let rule = serde_json::from_value::<Thinking>(Value::deserialize(d)?).unwrap_or_default();
    Ok(if rule.valid() {
        rule
    } else {
        Thinking::default()
    })
}

impl Thinking {
    fn valid(&self) -> bool {
        self.verified && self.issue().is_none()
    }

    // Shared by tolerant full-catalog loading and strict single-entry diagnostics.
    pub(super) fn issue(&self) -> Option<(&'static str, &'static str)> {
        let lv = &self.levels;
        let has = |k: &str| lv.iter().any(|s| s == k);
        if self.sources.is_empty()
            || self.sources.len() > 5
            || self
                .sources
                .iter()
                .any(|v| !v.starts_with("https://") || !valid_url(v))
        {
            return Some(("sources", "Supply 1 to 5 public HTTPS links"));
        }
        if self.verified_date.len() != 10 {
            return Some(("verified_date", "Use YYYY-MM-DD"));
        }
        if self.can_disable != has("off") {
            return Some(("can_disable", "Set true exactly when levels includes off"));
        }
        if lv.len() > 8 || lv.iter().collect::<HashSet<_>>().len() != lv.len() {
            return Some(("levels", "Use up to eight unique levels"));
        }
        if !matches!(self.default.as_str(), "" | "unknown") && !has(&self.default) {
            return Some((
                "default",
                "Use a declared level or unknown. Store none as off",
            ));
        }
        if !matches!(self.recommended.as_str(), "" | "auto") && !has(&self.recommended) {
            return Some((
                "recommended",
                "Use a declared level or auto. Store none as off",
            ));
        }
        if self
            .chat_levels
            .as_ref()
            .is_some_and(|s| s.len() > lv.len() || s.iter().any(|x| !has(x)))
        {
            return Some(("chat_levels", "Choose a subset of levels for Chat"));
        }
        match self.parameter.as_str() {
            "none" if !lv.is_empty() => Some(("levels", "Use an empty array for parameter none")),
            "thinking.type" if !(lv.len() == 2 && has("on") && has("off")) => {
                Some(("levels", "Use exactly off and on for thinking.type"))
            }
            "none" | "thinking.type" => None,
            "reasoning_effort" | "reasoning.effort" | "deepseek" | "output_config.effort" => {
                if !lv.iter().any(|s| s != "off")
                    || (self.parameter == "output_config.effort" && has("off"))
                    || !lv.iter().all(|s| {
                        matches!(
                            s.as_str(),
                            "off" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
                        )
                    })
                {
                    Some((
                        "levels",
                        "Declare at least one supported effort. Use on only for thinking.type",
                    ))
                } else {
                    None
                }
            }
            _ => Some((
                "parameter",
                "Select a documented parameter from catalog schema",
            )),
        }
    }

    fn choices(&self, responses: bool) -> &[String] {
        if !self.verified {
            return &[];
        }
        if !responses {
            if let Some(lv) = &self.chat_levels {
                return lv;
            }
        }
        &self.levels
    }

    fn select(&self, raw: &str, responses: bool) -> String {
        let lv = self.choices(responses);
        let has = |k: &str| lv.iter().any(|s| s == k);
        let preferred = match raw {
            "auto" => "auto",
            value if has(value) => value,
            "max" if has("xhigh") => "xhigh",
            "xhigh" if has("max") => "max",
            "minimal" if has("off") => "off",
            "medium" if has("high") => "high",
            _ if has(&self.recommended) => &self.recommended,
            _ => "auto",
        };
        preferred.into()
    }

    fn fields(&self, raw: &str, responses: bool, flat_chat: bool) -> Value {
        let mode = self.select(raw, responses);
        if mode == "auto" {
            return json!({});
        }
        let off = mode == "off";
        let effort = if off { "none" } else { mode.as_str() };
        if responses {
            return match self.parameter.as_str() {
                "reasoning_effort" | "reasoning.effort" => json!({"reasoning":{"effort":effort}}),
                _ => json!({}),
            };
        }
        match self.parameter.as_str() {
            "reasoning_effort" => json!({"reasoning_effort":effort}),
            // A gateway that explicitly declares nested Chat keeps its own dialect.
            "reasoning.effort" if flat_chat => json!({"reasoning_effort":effort}),
            "reasoning.effort" => json!({"reasoning":{"effort":effort}}),
            "thinking.type" => json!({"thinking":{"type":if off {"disabled"}else{"enabled"}}}),
            "deepseek" if off => json!({"thinking":{"type":"disabled"}}),
            "deepseek" => json!({"thinking":{"type":"enabled"},"reasoning_effort":effort}),
            // Native Messages is metadata only. Never inject it into a Chat endpoint.
            _ => json!({}),
        }
    }
}

impl Catalog {
    pub fn levels(&self, pid: &str, id: &str) -> Vec<String> {
        self.route_levels(pid, id, self.responses(pid, id))
    }
    pub fn route_levels(&self, pid: &str, id: &str, responses: bool) -> Vec<String> {
        let mut lv = self
            .model(pid, id)
            .map(|m| m.thinking.choices(responses).to_vec())
            .unwrap_or_default();
        lv.push("auto".into());
        lv
    }
    pub fn level(&self, pid: &str, id: &str, raw: &str, responses: bool) -> String {
        self.model(pid, id)
            .map(|m| m.thinking.select(raw, responses))
            .unwrap_or_else(|| "auto".into())
    }
    pub fn fields(&self, pid: &str, id: &str, level: &str, responses: bool) -> Value {
        self.model(pid, id)
            .map(|m| {
                // A Responses model can be pinned to /chat/completions.
                let flat_chat = pid == "openai" || self.responses(pid, id);
                m.thinking.fields(level, responses, flat_chat)
            })
            .unwrap_or_else(|| json!({}))
    }
}
