//! Interoperable state persistence sharing `%LOCALAPPDATA%\bob-pilot` with Python BobPilot.

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_unix_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn default_state_root() -> PathBuf {
    if let Ok(env_root) = std::env::var("BOB_PILOT_STATE_DIR") {
        let trimmed = env_root.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        let trimmed = local_app.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("bob-pilot");
        }
    }
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".bob-pilot")
}

pub fn atomic_write_json(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let tmp_name = format!(
        ".{}.tmp.{}",
        path.file_name().and_then(|s| s.to_str()).unwrap_or("state"),
        std::process::id()
    );
    let tmp_path = path.with_file_name(tmp_name);
    let body = serde_json::to_string_pretty(value).map_err(|e| format!("serialize json: {e}"))?;
    {
        let mut f = fs::File::create(&tmp_path).map_err(|e| format!("create tmp: {e}"))?;
        f.write_all(body.as_bytes()).map_err(|e| format!("write tmp: {e}"))?;
        let _ = f.sync_all();
    }
    if fs::rename(&tmp_path, path).is_err() {
        let _ = fs::remove_file(path);
        fs::rename(&tmp_path, path).map_err(|e| format!("replace {}: {e}", path.display()))?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HudPrefs {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: i32,
    pub expanded_height: i32,
    pub theme: String,
    pub lang: String,
    pub control_mode: String,
    pub resource_mode: String,
    pub browser_mode: String,
    pub wechat_mode: String,
}

impl Default for HudPrefs {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: 400,
            expanded_height: 440,
            theme: "auto".to_string(),
            lang: "zh".to_string(),
            control_mode: "copilot".to_string(),
            resource_mode: "balanced".to_string(),
            browser_mode: "auto".to_string(),
            wechat_mode: "readonly".to_string(),
        }
    }
}

impl HudPrefs {
    pub fn clamp(mut self) -> Self {
        self.width = self.width.clamp(340, 760);
        self.expanded_height = self.expanded_height.clamp(260, 720);
        if !matches!(self.theme.as_str(), "auto" | "light" | "dark") {
            self.theme = "auto".to_string();
        }
        if !matches!(self.lang.as_str(), "zh" | "en") {
            self.lang = "zh".to_string();
        }
        if !matches!(self.control_mode.as_str(), "observe" | "tutor" | "copilot" | "auto") {
            self.control_mode = "copilot".to_string();
        }
        if !matches!(self.resource_mode.as_str(), "eco" | "balanced" | "live") {
            self.resource_mode = "balanced".to_string();
        }
        if !matches!(self.browser_mode.as_str(), "auto" | "user_edge" | "cdp_edge" | "isolated") {
            self.browser_mode = "auto".to_string();
        }
        if !matches!(self.wechat_mode.as_str(), "readonly" | "draft_assist" | "interactive_confirm") {
            self.wechat_mode = "readonly".to_string();
        }
        self
    }

    pub fn from_json_map(map: &Map<String, Value>) -> Self {
        let mut p = Self::default();
        if let Some(v) = map.get("x").and_then(|v| v.as_i64()) {
            p.x = Some(v as i32);
        }
        if let Some(v) = map.get("y").and_then(|v| v.as_i64()) {
            p.y = Some(v as i32);
        }
        if let Some(v) = map.get("width").and_then(|v| v.as_i64()) {
            p.width = v as i32;
        }
        if let Some(v) = map.get("expanded_height").and_then(|v| v.as_i64()) {
            p.expanded_height = v as i32;
        }
        if let Some(v) = map.get("theme").and_then(|v| v.as_str()) {
            p.theme = v.to_lowercase();
        }
        if let Some(v) = map.get("lang").and_then(|v| v.as_str()) {
            p.lang = v.to_lowercase();
        }
        if let Some(v) = map.get("control_mode").and_then(|v| v.as_str()) {
            p.control_mode = v.to_lowercase();
        }
        if let Some(v) = map.get("resource_mode").and_then(|v| v.as_str()) {
            p.resource_mode = v.to_lowercase();
        }
        if let Some(v) = map.get("browser_mode").and_then(|v| v.as_str()) {
            p.browser_mode = v.to_lowercase();
        }
        if let Some(v) = map.get("wechat_mode").and_then(|v| v.as_str()) {
            p.wechat_mode = v.to_lowercase();
        }
        p.clamp()
    }
}

pub fn load_prefs(root: &Path) -> HudPrefs {
    let path = root.join("hud_prefs.json");
    let raw = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(_) => return HudPrefs::default(),
    };
    let val: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(_) => return HudPrefs::default(),
    };
    match val.as_object() {
        Some(map) => HudPrefs::from_json_map(map),
        None => HudPrefs::default(),
    }
}

pub fn save_prefs_patch(root: &Path, patch: &Map<String, Value>) -> Result<HudPrefs, String> {
    let path = root.join("hud_prefs.json");
    let mut map = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    for (k, v) in patch {
        map.insert(k.clone(), v.clone());
    }
    let prefs = HudPrefs::from_json_map(&map);
    if let Some(v) = serde_json::to_value(&prefs).ok().and_then(|v| v.as_object().cloned()) {
        for (k, val) in v {
            map.insert(k, val);
        }
    }
    atomic_write_json(&path, &Value::Object(map))?;
    Ok(prefs)
}

pub fn sanitize_text(input: &str) -> String {
    static SECRET_PATTERNS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    let pats = SECRET_PATTERNS.get_or_init(|| {
        vec![
            (Regex::new(r"(?i)sk-[a-z0-9_-]{8,}").unwrap(), "sk-[REDACTED]"),
            (Regex::new(r"AIza[0-9A-Za-z_-]{12,}").unwrap(), "AIza[REDACTED]"),
            (Regex::new(r"(?i)(Bearer\s+)[A-Za-z0-9._-]{8,}").unwrap(), "${1}[REDACTED]"),
            (
                Regex::new(r"(?i)((?:api[_-]?key|password|token|secret)\s*[:=]\s*)[^\s,;'\x22]+").unwrap(),
                "${1}[REDACTED]",
            ),
        ]
    });
    let mut out = input.to_string();
    for (re, rep) in pats {
        out = re.replace_all(&out, *rep).into_owned();
    }
    out
}

pub struct AuditLogger {
    path: PathBuf,
}

impl AuditLogger {
    pub fn new(root: &Path) -> Self {
        Self {
            path: root.join("logs").join("audit.jsonl"),
        }
    }

    pub fn record(&self, event: &str, fields: Value) {
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut obj = Map::new();
        obj.insert("ts".to_string(), json!(now_unix_secs()));
        obj.insert("event".to_string(), json!(event));
        obj.insert("runtime".to_string(), json!("rust"));
        if let Some(map) = fields.as_object() {
            for (k, v) in map {
                let clean = match v {
                    Value::String(s) => Value::String(sanitize_text(s)),
                    other => other.clone(),
                };
                obj.insert(k.clone(), clean);
            }
        }
        if let Ok(line) = serde_json::to_string(&Value::Object(obj)) {
            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&self.path) {
                let _ = writeln!(f, "{line}");
            }
        }
    }

    pub fn tail(&self, limit: usize) -> Vec<Value> {
        let max_n = limit.clamp(1, 200);
        let raw = match fs::read_to_string(&self.path) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let mut items: Vec<Value> = raw
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .collect();
        if items.len() > max_n {
            items = items.split_off(items.len() - max_n);
        }
        items
    }
}

pub fn read_budget_status(root: &Path) -> Value {
    let path = root.join("budget_ledger.json");
    let raw = fs::read_to_string(&path).ok();
    let parsed = raw.and_then(|s| serde_json::from_str::<Value>(&s).ok());
    let obj = parsed.as_ref().and_then(|v| v.as_object());
    let daily = obj
        .and_then(|m| m.get("daily_spend_usd"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let monthly = obj
        .and_then(|m| m.get("monthly_spend_usd"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let day = obj
        .and_then(|m| m.get("day"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let month = obj
        .and_then(|m| m.get("month"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    json!({
        "currency": "USD",
        "day": day,
        "month": month,
        "daily_spend_usd": daily,
        "monthly_spend_usd": monthly,
        "daily_soft_usd": 2.8,
        "monthly_degrade_usd": 80.0,
        "monthly_hard_stop_usd": 95.0,
        "hard_stopped": monthly >= 95.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_redacts_common_keys() {
        let s = "key=sk-1234567890abcdef token=AIzaSyAbCdEfGhIjKlMnOp Bearer mysecretvalue123";
        let out = sanitize_text(s);
        assert!(!out.contains("sk-1234567890abcdef"));
        assert!(!out.contains("AIzaSyAbCdEfGhIjKlMnOp"));
        assert!(!out.contains("mysecretvalue123"));
    }

    #[test]
    fn prefs_patch_preserves_unknown_keys_and_clamps() {
        let td = tempfile::tempdir().unwrap();
        let path = td.path().join("hud_prefs.json");
        fs::write(&path, r#"{"custom_key":"keep_me","width":120,"wechat_mode":"bad"}"#).unwrap();
        let mut patch = Map::new();
        patch.insert("browser_mode".to_string(), json!("user_edge"));
        let prefs = save_prefs_patch(td.path(), &patch).unwrap();
        assert_eq!(prefs.width, 340);
        assert_eq!(prefs.wechat_mode, "readonly");
        assert_eq!(prefs.browser_mode, "user_edge");
        let saved: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved.get("custom_key").and_then(|v| v.as_str()), Some("keep_me"));
    }
}
