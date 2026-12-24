//! First-time standalone setup. No model requests, task submission or secret echo.
use super::{save_console_brain_config, save_prefs_patch};
use crate::{brain::BrainConfig, model_catalog::Catalog};
use serde_json::{json, Value};
use std::path::Path;

// A valid partial profile can be completed via the normal slot-preserving save.
// Never silently replace a malformed or inaccessible file.
fn editable(root: &Path) -> bool {
    match std::fs::read(root.join("brain_config.json")) {
        Ok(raw) => serde_json::from_slice::<Value>(&raw).is_ok_and(|v| v.is_object()),
        Err(err) => err.kind() == std::io::ErrorKind::NotFound,
    }
}

pub(super) fn needs_setup(root: &Path) -> bool {
    BrainConfig::load(root).api_key.trim().is_empty()
}

// The current catalog supplies model IDs; an untrusted subscription cannot name
// a new destination for a beginner's key, even if it copies a known provider ID.
fn routes(catalog: &Value) -> Vec<Value> {
    let trusted = Catalog::builtin().view();
    let mut out = Vec::new();
    for p in catalog["providers"].as_array().into_iter().flatten() {
        let Some(official) = trusted["providers"].as_array().and_then(|list| {
            list.iter()
                .find(|b| b["id"] == p["id"] && b["supported"] == true)
        }) else {
            continue;
        };
        if !catalog["models"].as_array().is_some_and(|models| {
            models.iter().any(|m| {
                m["provider"] == p["id"] && m["supported"] == true && m["personal"] != true
            })
        }) {
            continue;
        }
        for field in ["default_base_url", "alt_base_url"] {
            let Some(url) = p[field].as_str().filter(|u| u.starts_with("https://")) else {
                continue;
            };
            if official[field] == url {
                out.push(json!({"provider":p["id"], "name":official["name"],
                    "base_url":url, "default_model":p["default_model"]}));
            }
        }
    }
    out
}

pub(super) fn choices(root: &Path, brain: &Value, catalog: &Value) -> Vec<Value> {
    if brain["has_key"] != false || !editable(root) {
        return Vec::new();
    }
    routes(catalog)
}

pub(super) fn save(root: &Path, body: &Value) -> Result<(), &'static str> {
    apply_setup(root, body, !needs_setup(root))
}

fn apply_setup(root: &Path, body: &Value, has_key: bool) -> Result<(), &'static str> {
    if has_key {
        return Err("already_configured");
    }
    if !editable(root) {
        return Err("check_settings");
    }
    let key = body["api_key"].as_str().unwrap_or_default().trim();
    if key.is_empty()
        || key.len() > 4096
        || !key.is_ascii()
        || key.starts_with("env:")
        || key.bytes().any(|c| !c.is_ascii_graphic())
    {
        return Err("invalid_key");
    }
    let cat = crate::model_catalog::load(root);
    let route = routes(&cat.view())
        .into_iter()
        .find(|r| r["provider"] == body["provider"] && r["base_url"] == body["base_url"])
        .ok_or("invalid_route")?;
    let provider = route["provider"].as_str().ok_or("invalid_route")?;
    let id = body["model"].as_str().ok_or("invalid_route")?;
    let model = cat
        .model(provider, id)
        .filter(|m| !m.personal)
        .ok_or("invalid_route")?;
    let vision = model.vision() && body["supports_vision"] == true;
    // A user returning after clearing a provider keeps their explicit local choices.
    if !root.join("hud_prefs.json").try_exists().map_err(|_| "check_settings")? {
        let mut prefs = serde_json::Map::new();
        prefs.insert("control_mode".into(), json!("observe"));
        save_prefs_patch(root, &prefs).map_err(|_| "save_failed")?;
    } else {
        let prefs = std::fs::read(root.join("hud_prefs.json")).map_err(|_| "check_settings")?;
        let previous: serde_json::Map<String, Value> = serde_json::from_slice(&prefs).map_err(|_| "check_settings")?;
        if !previous.contains_key("control_mode") {
            save_prefs_patch(root, json!({"control_mode":"observe"}).as_object().unwrap()).map_err(|_|"save_failed")?;
        }
    }
    let state = save_console_brain_config(
        root,
        &json!({
            "provider":provider, "base_url":route["base_url"], "model":id, "api_key":key,
            "thinking_level":"auto", "allow_fallback":false, "supports_vision":vision,
        }),
    )
    .map_err(|_| "save_failed")?;
    if state["provider"] != provider
        || state["model"] != id
        || state["base_url"] != route["base_url"]
        || state["has_key"] != true
        || state["supports_vision"] != vision
    {
        return Err("check_settings");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_depends_on_current_credentials_not_visits_or_file_presence() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let cat = Catalog::builtin().view();
        assert!(choices(root, &json!({"has_key":true}), &cat).is_empty());
        let path = root.join("brain_config.json");
        std::fs::write(&path, b"{}").unwrap();
        std::fs::write(root.join("hud_prefs.json"), br#"{"onboarding_seen":true}"#).unwrap();
        for _ in 0..2 {
            assert!(needs_setup(root));
            assert!(!choices(root, &json!({"has_key":false}), &cat).is_empty());
        }
        std::fs::write(&path, b"invalid").unwrap();
        assert!(choices(root, &json!({"has_key":false}), &cat).is_empty());
        assert_eq!(apply_setup(root, &json!({}), false), Err("check_settings"));
        assert_eq!(std::fs::read(path).unwrap(), b"invalid");
    }

    #[test]
    fn completing_and_clearing_a_partial_profile_rechecks_the_active_slot() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let path = root.join("brain_config.json");
        std::fs::write(&path, br#"{"max_steps":17,"provider_keys":{"fixture@https://example.invalid":"other-fixture"}}"#).unwrap();
        let route = routes(&Catalog::builtin().view()).remove(0);
        let request = json!({"provider":route["provider"],"base_url":route["base_url"],
            "model":route["default_model"],"api_key":"local-fixture-only"});
        assert!(needs_setup(root));
        save(root, &request).unwrap();
        assert!(!needs_setup(root));
        assert_eq!(save(root, &request), Err("already_configured"));
        let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["max_steps"], 17);
        assert!(saved["provider_keys"]["fixture@https://example.invalid"] == "other-fixture");
        crate::brain::save_provider_key_slot(
            root,
            route["provider"].as_str().unwrap(),
            route["base_url"].as_str().unwrap(),
            None,
            true,
        )
        .unwrap();
        assert!(needs_setup(root));
        assert!(!super::super::build_console_state(root)["setup"]
            .as_array()
            .unwrap()
            .is_empty());
    }

    #[test]
    fn first_setup_rejects_substituted_destinations_and_personal_models() {
        let mut catalog = Catalog::builtin().view();
        assert!(!routes(&catalog).is_empty());
        for p in catalog["providers"].as_array_mut().unwrap() {
            p["default_base_url"] = json!("https://example.invalid/v1");
            p["alt_base_url"] = json!("https://example.invalid/v2");
        }
        assert!(routes(&catalog).is_empty());
        let mut catalog = Catalog::builtin().view();
        for m in catalog["models"].as_array_mut().unwrap() {
            m["personal"] = json!(true);
        }
        assert!(routes(&catalog).is_empty());
    }

    #[test]
    fn first_setup_validates_and_saves_only_the_selected_route() {
        let cat = Catalog::builtin().view();
        let options = routes(&cat);
        for enabled in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path();
            let m = cat["models"]
                .as_array()
                .unwrap()
                .iter()
                .find(|m| {
                    m["vision"] == true && options.iter().any(|p| p["provider"] == m["provider"])
                })
                .unwrap();
            let r = options
                .iter()
                .find(|p| p["provider"] == m["provider"])
                .unwrap();
            let mut request = json!({"provider":r["provider"],"model":m["id"],"base_url":r["base_url"],
                "api_key":"  ", "supports_vision":enabled,"allow_fallback":true,"control_mode":"auto"});
            for bad in ["  ", "env:NOT_A_KEY", "abc\ndef"] {
                request["api_key"] = json!(bad);
                assert_eq!(apply_setup(root, &request, false), Err("invalid_key"));
            }
            request["api_key"] = json!("local-fixture-only");
            assert_eq!(apply_setup(root, &request, true), Err("already_configured"));
            request["base_url"] = json!("https://example.invalid/v1");
            assert_eq!(apply_setup(root, &request, false), Err("invalid_route"));
            assert!(!root.join("brain_config.json").exists());
            request["base_url"] = r["base_url"].clone();
            apply_setup(root, &request, false).unwrap();
            let cfg = BrainConfig::load(root);
            assert_eq!(cfg.supports_vision, enabled);
            assert!(!cfg.allow_fallback);
            assert_eq!(super::super::load_prefs(root).control_mode, "observe");
            assert!(!needs_setup(root));
            assert_eq!(save(root, &request), Err("already_configured"));
            let sanitized = super::super::build_console_state(root);
            assert!(!sanitized.to_string().contains("local-fixture-only"));
            assert_eq!(sanitized["setup"], json!([]));
        }
    }
}
