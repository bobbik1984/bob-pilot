use super::*;
use tempfile::tempdir;

const SAMPLE: &[u8] = include_bytes!("../../../examples/models.example.json");
const URL: &str = "https://catalog.example.org/models.json";
fn settings() -> Settings {
    Settings {
        url: URL.into(),
        path: None,
    }
}
fn sample(_: &str) -> Result<Vec<u8>, String> {
    Ok(SAMPLE.to_vec())
}

#[test]
fn local_catalog_wins_without_network_and_reloads() {
    let td = tempdir().unwrap();
    let root = td.path();
    fs::write(root.join("models.json"), SAMPLE).unwrap();
    let catalog = choose(root, settings(), true, Some(|_| panic!("unexpected GET")));
    assert_eq!(catalog.source, "local");
    assert_eq!(
        catalog.preset("demo"),
        ("demo-v2", "https://api.example.org/v1")
    );
    assert_eq!(catalog.providers["demo"].models.len(), 2);
    assert_eq!(catalog.view()["models"][0]["vision"], true);
    assert_eq!(catalog.view()["models"][1]["vision"], false);
    assert!(!root.join(CACHE).exists());
    let mut alt = decode(SAMPLE).unwrap();
    alt["providers"]["demo"]["default_model"] = json!("demo-fast");
    fs::write(root.join("alt.json"), alt.to_string()).unwrap();
    let explicit = Settings {
        path: Some("alt.json".into()),
        ..settings()
    };
    assert_eq!(
        choose(root, explicit, false, None).preset("demo").0,
        "demo-fast"
    );
}

#[test]
fn migration_bounded_and_provider_scoped() {
    let td = tempdir().unwrap();
    let mut input = decode(SAMPLE).unwrap();
    input["replaces"] = json!({"old":"next","next":"last","last":"demo-v2","older":"old","cycle":"loop","loop":"cycle","self":"self","other":"unknown"});
    let cat = Catalog::parse(input, td.path(), "local").unwrap();
    let base = cat.preset("demo").1;
    assert_eq!(cat.migrate("demo", "old", base), "demo-v2");
    assert!(fs::read_to_string(td.path().join("logs/model_catalog.log"))
        .unwrap()
        .contains("info migrated model id: old -> demo-v2"));
    for id in ["custom/unchanged", "older", "cycle", "self", "other"] {
        assert_eq!(cat.migrate("demo", id, base), id)
    }
    assert_eq!(
        cat.migrate("demo", "old", "https://proxy.example.org"),
        "old"
    );
    assert_eq!(cat.migrate("elsewhere", "old", base), "old");
}

#[test]
fn bad_local_and_unreachable_subscription_degrade_without_poisoning_cache() {
    let td = tempdir().unwrap();
    let root = td.path();
    fs::write(root.join("models.json"), b"{").unwrap();
    assert_eq!(
        choose(root, Settings::default(), true, None).source,
        "builtin"
    );
    let cat = choose(root, settings(), true, Some(sample));
    assert_eq!(cat.source, "cache");
    let path = root.join(CACHE);
    let mut v = read(&path).unwrap();
    assert_eq!(
        choose(
            root,
            settings(),
            true,
            Some(|_| panic!("unexpected refresh"))
        )
        .source,
        "cache"
    );
    v["fetched_at"] = json!(now() - TTL);
    fs::write(&path, v.to_string()).unwrap();
    assert!(!cached(root, URL).unwrap().1);
    assert!(cached(root, "https://other.example.org/v1").is_none());
    subscription::refresh(root, URL, true, |_| Err("offline".into()), false);
    assert_eq!(read(&path), Some(v.clone()));
    assert_eq!(choose(root, settings(), true, None).source, "cache");
    assert_eq!(
        choose(root, Settings::default(), false, None).source,
        "builtin"
    );
    let cold = tempdir().unwrap();
    assert_eq!(
        choose(
            cold.path(),
            settings(),
            true,
            Some(|_| Err("offline".into()))
        )
        .source,
        "builtin"
    );
    assert!(cold.path().join("logs/model_catalog.log").exists());
}

#[test]
fn corrupt_remote_keeps_previous_cache() {
    let td = tempdir().unwrap();
    let cat = Catalog::parse(decode(SAMPLE).unwrap(), td.path(), "cache").unwrap();
    save_cache(td.path(), URL, &cat).unwrap();
    save_cache(td.path(), URL, &cat).unwrap();
    let before = fs::read(td.path().join(CACHE)).unwrap();
    subscription::refresh(td.path(), URL, true, |_| Ok(b"not json".to_vec()), false);
    assert_eq!(fs::read(td.path().join(CACHE)).unwrap(), before);
}

#[test]
fn background_lookup_never_waits_for_transport() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static READY: AtomicBool = AtomicBool::new(false);
    let td = tempdir().unwrap();
    let start = Instant::now();
    let cat = choose(
        td.path(),
        settings(),
        false,
        Some(|url| {
            let begin = Instant::now();
            while !READY.load(Ordering::Acquire) && begin.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(5));
            }
            sample(url)
        }),
    );
    READY.store(true, Ordering::Release);
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(cat.source, "builtin");
    assert_eq!(
        choose(td.path(), settings(), true, Some(sample)).source,
        "cache"
    );
}

#[test]
fn schema_and_secret_fields_rejected() {
    for (pointer, value) in [
        ("/schema_version", json!("2")),
        (
            "/providers/demo/base_url",
            json!("https://user@example.org"),
        ),
        ("/providers/demo/default_model", json!("missing")),
    ] {
        let mut v = decode(SAMPLE).unwrap();
        *v.pointer_mut(pointer).unwrap() = value;
        assert!(Catalog::parse(v, Path::new(""), "local").is_none());
    }
    let mut v = decode(SAMPLE).unwrap();
    v["providers"]["demo"]["api_key"] = Value::Null;
    assert!(Catalog::parse(v, Path::new(""), "local").is_none());
    assert!(decode(&vec![b' '; MAX_BYTES + 1]).is_none());
}

#[test]
fn explicit_file_from_settings_and_passive_mode() {
    let td = tempdir().unwrap();
    let root = td.path();
    fs::write(root.join("model_catalog.toml"),
        "model_catalog_path = \"selected.json\"\nmodel_catalog_url = \"https://catalog.example.org/models.json\"\n").unwrap();
    fs::write(root.join("selected.json"), SAMPLE).unwrap();
    assert_eq!(passive(root).source, "local");
    assert_eq!(Settings::get(root).url, URL);
    assert!(!root.join(CACHE).exists());
}

#[test]
fn route_specific_controls_and_unknown_models_fail_closed() {
    let mut input = decode(SAMPLE).unwrap();
    let m = &mut input["providers"]["demo"]["models"][0];
    m["api_protocol"] = json!("responses");
    m["thinking"] = json!({"verified":true,"verified_date":"2026-12-21","sources":["https://docs.example.org/models"],
        "parameter":"reasoning_effort","levels":["low","xhigh","max"],"default":"xhigh","recommended":"low","chat_levels":["low","xhigh"],"can_disable":false});
    let cat = Catalog::parse(input.clone(), Path::new(""), "local").unwrap();
    assert_eq!(
        cat.fields("demo", "demo-v2", "max", true),
        json!({"reasoning":{"effort":"max"}})
    );
    assert_eq!(
        cat.fields("demo", "demo-v2", "max", false),
        json!({"reasoning_effort":"xhigh"})
    );
    let view = cat.view();
    let row = &view["models"][0];
    assert!(row["chat_previews"].get("max").is_none());
    assert_eq!(row["chat_previews"]["xhigh"]["reasoning_effort"], "xhigh");
    assert_eq!(cat.fields("demo", "demo-v2", "auto", true), json!({}));
    assert_eq!(
        cat.fields("demo", "demo-v2", "off", true),
        json!({"reasoning":{"effort":"low"}})
    );
    for bad in [
        json!(null),
        json!({"verified":false}),
        json!({"verified":true,"parameter":"other","levels":["low"]}),
    ] {
        input["providers"]["demo"]["models"][0]["thinking"] = bad;
        let cat = Catalog::parse(input.clone(), Path::new(""), "local").unwrap();
        assert_eq!(cat.levels("demo", "demo-v2"), ["auto"]);
        assert_eq!(cat.fields("demo", "demo-v2", "low", false), json!({}));
    }
    assert_eq!(
        Catalog::builtin().levels("minimax", "future-model"),
        ["auto"]
    );
}

#[test]
fn switches_and_gateway_fields_stay_distinct() {
    for (param, lv, raw, expected) in [
        (
            "thinking.type",
            json!(["off", "on"]),
            "on",
            json!({"thinking":{"type":"enabled"}}),
        ),
        (
            "thinking.type",
            json!(["off", "on"]),
            "off",
            json!({"thinking":{"type":"disabled"}}),
        ),
        (
            "reasoning.effort",
            json!(["off", "low"]),
            "off",
            json!({"reasoning":{"effort":"none"}}),
        ),
        (
            "reasoning.effort",
            json!(["off", "low"]),
            "low",
            json!({"reasoning":{"effort":"low"}}),
        ),
        (
            "deepseek",
            json!(["off", "low", "high", "max"]),
            "low",
            json!({"thinking":{"type":"enabled"},"reasoning_effort":"low"}),
        ),
    ] {
        let mut input = decode(SAMPLE).unwrap();
        input["providers"]["demo"]["models"][0]["thinking"] = json!({"verified":true,"verified_date":"2026-12-21",
          "sources":["https://docs.example.org/models"],"parameter":param,"levels":lv,"can_disable":true});
        let cat = Catalog::parse(input, Path::new(""), "local").unwrap();
        assert_eq!(cat.fields("demo", "demo-v2", raw, false), expected);
        assert_eq!(cat.fields("demo", "demo-v2", "auto", false), json!({}));
    }
}

#[test]
fn manual_refresh_skips_ttl_and_backoff_without_evicting_good_data() {
    let td = tempdir().unwrap();
    let root = td.path();
    choose(root, settings(), true, Some(sample));
    let old = fs::read(root.join(CACHE)).unwrap();
    let (cat, status) = select_catalog(root, settings(), true, Some(|_| Ok(b"{".to_vec())), true);
    assert_eq!(status, "failed");
    assert_eq!(cat.source, "cache");
    assert_eq!(fs::read(root.join(CACHE)).unwrap(), old);
    let (cat, status) = select_catalog(
        root,
        settings(),
        true,
        Some(|_| {
            let mut value = decode(SAMPLE).unwrap();
            value["updated_at"] = json!("2026-12-22T00:00:00Z");
            Ok(value.to_string().into_bytes())
        }),
        true,
    );
    assert_eq!(status, "updated");
    assert_eq!(cat.updated_at, "2026-12-22T00:00:00Z");
    assert_eq!(cat.view()["subscription_status"], "fresh");
    fs::write(root.join("models.json"), SAMPLE).unwrap();
    let (_, status) = select_catalog(
        root,
        settings(),
        true,
        Some(|_| panic!("local must win")),
        true,
    );
    assert_eq!(status, "local");
    assert_eq!(refresh_view(root)["refresh_status"], "local");
}

#[test]
fn vision_unknown_is_distinct_from_negative_or_conflicting_evidence() {
    let mut data = decode(SAMPLE).unwrap();
    let get = |v: &Value| {
        Catalog::parse(v.clone(), Path::new(""), "local")
            .unwrap()
            .view()["models"][1]
            .clone()
    };
    assert_eq!(get(&data)["vision_status"], "unknown");
    let item = &mut data["providers"]["demo"]["models"][1];
    item["vision"] = json!({"verified":true,"image_input":false,"verified_date":"2026-12-22","sources":["https://docs.example.org/models"]});
    assert_eq!(get(&data)["vision_status"], "unsupported");
    data["providers"]["demo"]["models"][1]["capabilities"] = json!(["vision"]);
    assert_eq!(get(&data)["vision_status"], "unknown");
    assert_eq!(get(&data)["vision"], false);
    data["providers"]["demo"]["models"][1]["vision"]["image_input"] = json!(true);
    assert_eq!(get(&data)["vision_status"], "supported");
    data["providers"]["demo"]["models"][1]["vision"]["verified"] = json!(false);
    assert_eq!(get(&data)["vision"], false);
}

#[test]
fn starter_is_public_editable_and_never_pins_a_later_subscription() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let path = root.join("models.json");
    assert_eq!(passive(root).source, "builtin");
    assert!(!path.exists());
    assert!(ensure_starter(root).unwrap());
    let mut data = read(&path).unwrap();
    assert!(!forbidden(&data));
    assert_eq!(data["schema_version"], "1.0.0");
    assert_eq!(data["providers"], decode(BUNDLED.as_bytes()).unwrap()["providers"]);
    assert_eq!(passive(root).source, "builtin");
    assert_eq!(choose(root, settings(), true, Some(sample)).source, "cache");
    let explicit = Settings {path:Some("models.json".into()), ..settings()};
    assert_eq!(choose(root, explicit, true, None).source, "local");
    data["updated_at"] = json!("custom");
    fs::write(&path, data.to_string()).unwrap();
    assert!(!ensure_starter(root).unwrap());
    let result = choose(root, settings(), true, Some(|_| panic!("unexpected GET")));
    assert_eq!(result.source, "local");
    assert_eq!(result.updated_at, "custom");
    assert_eq!(read(&path).unwrap(), data);
}

#[test]
fn starter_respects_custom_sources_and_preserves_malformed_files() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    for setting in [format!("model_catalog_url = {URL:?}"), "model_catalog_path = \"custom.json\"".to_string()] {
        fs::write(root.join("model_catalog.toml"), setting).unwrap();
        assert!(!ensure_starter(root).unwrap());
        assert!(!root.join("models.json").exists());
    }
    let other = tempdir().unwrap();
    let path = other.path().join("models.json");
    fs::write(&path, b"{").unwrap();
    assert!(!ensure_starter(other.path()).unwrap());
    assert_eq!(fs::read(path).unwrap(), b"{");
}
