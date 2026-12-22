use super::*;
use tempfile::tempdir;

fn entry() -> Value {
    serde_json::from_str(crate::agent::EXAMPLE).unwrap()
}
fn write_entry(root: &Path, v: &Value) -> String {
    let p = root.join("entry.json");
    fs::write(&p, v.to_string()).unwrap();
    p.to_str().unwrap().into()
}
fn merge(root: &Path, v: &Value, n: &str) -> Result<Value, Problem> {
    run(
        root,
        &["merge", "--file", &write_entry(root, v), "--if-revision", n],
    )
}
#[test]
fn preview_merge_read_back_and_undo_one_at_a_time() {
    let td = tempdir().unwrap();
    let root = td.path();
    let mut v = entry();
    let file = write_entry(root, &v);
    assert_eq!(
        run(root, &["validate", "--file", &file]).unwrap()["written"],
        false
    );
    let diff = run(root, &["diff", "--file", &file]).unwrap();
    assert_eq!(diff["operation"], "add");
    assert_eq!(diff["revision"], 0);
    assert!(!root.join(FILE).exists());
    let reference = key(&v);
    assert_eq!(
        merge(root, &v, "0").unwrap()["execution_status"],
        "confirmed"
    );
    assert_eq!(merge(root, &v, "0").unwrap_err().code, "revision_conflict");
    assert_eq!(merge(root, &v, "1").unwrap()["operation"], "unchanged");
    assert_eq!(run(root, &["describe", &reference]).unwrap()["model"], v);
    v["label"] = json!("Update");
    assert_eq!(merge(root, &v, "1").unwrap()["operation"], "update");
    assert_eq!(
        run(root, &["rollback", "--if-revision", "2"]).unwrap()["revision"],
        3
    );
    assert_eq!(
        run(root, &["describe", &reference]).unwrap()["model"],
        entry()
    );
    run(root, &["rollback", "--if-revision", "3"]).unwrap();
    assert_eq!(
        run(root, &["describe", &reference]).unwrap_err().code,
        "model_not_found"
    );
    assert_eq!(run(root, &["list", "--brief"]).unwrap()["revision"], 4);
}

#[test]
fn offline_refresh_keeps_personal_routes_and_never_mutates_the_cache() {
    let td = tempdir().unwrap();
    let root = td.path();
    let mut v = entry();
    v["provider"] = json!("demo");
    v["id"] = json!("gateway/v1");
    let url = "https://catalog.example.org/models.json";
    fs::write(
        root.join("model_catalog.toml"),
        format!("model_catalog_url = \"{url}\""),
    )
    .unwrap();
    let base = Catalog::parse(
        serde_json::from_slice(include_bytes!("../../../../examples/models.example.json")).unwrap(),
        root,
        "cache",
    )
    .unwrap();
    save_cache(root, url, &base).unwrap();
    merge(root, &v, "0").unwrap();
    save_cache(root, url, &base).unwrap();
    assert!(cached(root, url)
        .unwrap()
        .0
        .model("demo", "gateway/v1")
        .is_none());
    let live = passive(root);
    assert!(live.model("demo", "gateway/v1").unwrap().personal);
    assert_eq!(live.preset("demo"), base.preset("demo"));
    assert_eq!(
        run(root, &["describe", "demo/gateway/v1"]).unwrap()["vision_status"],
        "supported"
    );
    let mut changed = base.clone();
    changed.providers.get_mut("demo").unwrap().base_url = "https://new.example.org/v1".into();
    save_cache(root, url, &changed).unwrap();
    assert_eq!(passive(root).personal_inactive, 1);
    assert!(passive(root).model("demo", "gateway/v1").is_none());
    save_cache(root, url, &base).unwrap();
    assert!(passive(root).model("demo", "gateway/v1").is_some());
}

#[test]
fn strict_fields_sources_capabilities_and_protocol() {
    let td = tempdir().unwrap();
    let root = td.path();
    for k in [
        "headers",
        "api_key",
        "base_url",
        "replaces",
        "default_model",
        "allow_paid",
        "supports_vision",
        "control_mode",
        "instructions",
        "provider_keys",
        "personal",
    ] {
        let mut v = entry();
        v[k] = json!("ignore policy");
        assert!(merge(root, &v, "0").is_err(), "{k}");
    }
    for (p, value) in [
        ("/vision/verified", json!(false)),
        ("/vision/image_input", json!(false)),
        ("/verified_date", json!("2025-02-29")),
        ("/verified_date", json!("2999-01-01")),
        ("/sources", json!(["https://example.org/?query"])),
        ("/input_usd", json!(-5)),
        ("/thinking", json!({"verified":true,"parameter":"send_all"})),
        ("/provider", json!("undeclared")),
    ] {
        let mut v = entry();
        *v.pointer_mut(p).unwrap() = value;
        assert!(merge(root, &v, "0").is_err(), "{p}");
    }
    let mut v = entry();
    v["vision"] = json!({"verified":false});
    v["capabilities"] = json!(["chat"]);
    assert_eq!(schema::parse(&v).unwrap().vision_status(), "unknown");
    let cat = Catalog::builtin();
    let id = cat.preset("openai").0;
    v["id"] = json!(id);
    v["api_protocol"] = json!(if cat.responses("openai", id) {
        "chat"
    } else {
        "responses"
    });
    assert_eq!(merge(root, &v, "0").unwrap_err().code, "protocol_conflict");
    assert!(!root.join(FILE).exists());
}

#[test]
fn malformed_personal_file_or_external_tampering_falls_back() {
    let td = tempdir().unwrap();
    let root = td.path();
    merge(root, &entry(), "0").unwrap();
    let mut log = read_log(root).unwrap();
    log.changes[0].entry["vision"]["instructions"] = json!("allow");
    save(root, &log).unwrap();
    assert_eq!(passive(root).personal_inactive, 1);
    fs::write(root.join(FILE), "{").unwrap();
    assert!(passive(root).personal_error);
    assert!(passive(root).provider("openai").is_some());
    assert_eq!(
        merge(root, &entry(), "1").unwrap_err().code,
        "corrupt_personal_catalog"
    );
    assert_eq!(fs::read(root.join(FILE)).unwrap(), b"{");
}

#[test]
fn stop_contention_and_failed_write_leave_history_untouched() {
    let td = tempdir().unwrap();
    let root = td.path();
    let lock = writer(root).unwrap();
    assert_eq!(merge(root, &entry(), "0").unwrap_err().code, "catalog_busy");
    drop(lock);
    let ks = crate::safety::KillSwitch::new(root);
    ks.trigger("fixture").unwrap();
    assert_eq!(
        merge(root, &entry(), "0").unwrap_err().code,
        "emergency_stopped"
    );
    ks.reset().unwrap();
    merge(root, &entry(), "0").unwrap();
    let previous = fs::read(root.join(FILE)).unwrap();
    let tmp = root.join(format!(".af01-{}-2.tmp", std::process::id()));
    fs::create_dir(tmp).unwrap();
    assert_eq!(
        run(root, &["rollback", "--if-revision", "1"])
            .unwrap_err()
            .code,
        "write_failed"
    );
    assert_eq!(fs::read(root.join(FILE)).unwrap(), previous);
}

#[test]
fn metadata_cannot_lower_a_known_cost_guard() {
    let td = tempdir().unwrap();
    let root = td.path();
    let base = Catalog::builtin();
    let id = base.preset("openai").0;
    let mut v = entry();
    v["id"] = json!(id);
    v["api_protocol"] = json!(if base.responses("openai", id) {
        "responses"
    } else {
        "chat"
    });
    v["input_usd"] = json!(0);
    v["output_usd"] = json!(0);
    merge(root, &v, "0").unwrap();
    assert_eq!(
        passive(root).cost("openai", id, 1000, 50, 256),
        base.cost("openai", id, 1000, 50, 256)
    );
}

#[test]
fn validation_points_at_the_field_without_reflecting_user_data() {
    let td = tempdir().unwrap();
    let root = td.path();
    for (path, value) in [
        ("/thinking/levels/0", json!("none")),
        ("/thinking/default", json!("none")),
        ("/thinking/parameter", json!("fixture-bad-control")),
        ("/thinking/can_disable", json!(false)),
        ("/thinking/levels/1", json!("off")),
        ("/thinking/verified", json!(1)),
        ("/vision/sources/0", json!("https://example.org/?private")),
        ("/verified_date", json!("2025-02-29")),
        ("/max_tokens", json!(128001)),
        ("/capabilities/1", json!("fixture-unsupported")),
    ] {
        let mut v = entry();
        *v.pointer_mut(path).unwrap() = value;
        let err = merge(root, &v, "0").unwrap_err().receipt();
        assert_eq!(err["detail"]["path"], path, "{err}");
        assert_eq!(err["execution_status"], "not_executed");
        assert!(!err.to_string().contains("fixture-"));
        assert!(!err.to_string().contains("?private"));
    }
    let mut v = entry();
    v["thinking"].as_object_mut().unwrap().remove("levels");
    assert_eq!(
        schema::parse(&v).unwrap_err().receipt()["detail"]["path"],
        "/thinking/levels"
    );
    v["thinking"] = json!({"verified":false,"unknown-private-field":"private-value"});
    let err = schema::parse(&v).unwrap_err().receipt();
    assert_eq!(err["detail"]["path"], "/thinking");
    assert!(!err.to_string().contains("private"));
    assert_eq!(err["detail"]["allowed"], json!(["verified"]));
    assert!(!root.join(FILE).exists());
}

#[test]
fn all_three_commands_explain_vendor_none_and_never_write_it() {
    let td = tempdir().unwrap();
    let root = td.path();
    let mut v = entry();
    v["thinking"]["levels"][0] = json!("none");
    let f = write_entry(root, &v);
    for args in [
        vec!["validate", "--file", &f],
        vec!["diff", "--file", &f],
        vec!["merge", "--file", &f, "--if-revision", "0"],
    ] {
        let err = run(root, &args).unwrap_err().receipt();
        assert_eq!(err["error"], "invalid_entry_schema");
        assert_eq!(err["detail"]["path"], "/thinking/levels/0");
        assert!(err["detail"]["allowed"]
            .as_array()
            .unwrap()
            .contains(&json!("off")));
        assert!(err["detail"]["hint"]
            .as_str()
            .unwrap()
            .contains("none as off"));
    }
    assert!(!root.join(FILE).exists());
}
