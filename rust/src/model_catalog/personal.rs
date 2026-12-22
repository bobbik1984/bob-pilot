//! Local overlay. No endpoint, credential or authorization can be supplied by an entry.
//! Read paths are lock-free; a transaction locks only the per-user ledger writer.
use super::*;
mod schema;
#[cfg(test)]
mod tests;
pub use schema::{schema, Problem};
const FILE: &str = "model_catalog_personal.json";
const ENTRY_LIMIT: usize = 16 * 1024;
type Outcome<T> = Result<T, &'static str>;

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Row {
    origin: String,
    entry: Value,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Ledger {
    revision: u64,
    changes: Vec<Row>,
}

fn key(v: &Value) -> String {
    format!(
        "{}/{}",
        v["provider"].as_str().unwrap_or_default(),
        v["id"].as_str().unwrap_or_default()
    )
}
fn rows(log: &Ledger) -> BTreeMap<String, &Row> {
    log.changes
        .iter()
        .map(|row| (key(&row.entry), row))
        .collect()
}
fn base_provider<'a>(cat: &'a Catalog, id: &str) -> Option<&'a str> {
    cat.providers
        .get_key_value(id)
        .or_else(|| match id {
            "google" => cat.providers.get_key_value("gemini"),
            "gemini" => cat.providers.get_key_value("google"),
            _ => None,
        })
        .map(|(pid, _)| pid.as_str())
}

fn read_log(root: &Path) -> Outcome<Ledger> {
    let path = root.join(FILE);
    if !path.try_exists().map_err(|_| "personal_read_failed")? {
        return Ok(Ledger::default());
    }
    let value = read(&path).ok_or("corrupt_personal_catalog")?;
    let log: Ledger = serde_json::from_value(value).map_err(|_| "corrupt_personal_catalog")?;
    if log.revision < log.changes.len() as u64 || log.changes.len() > 2048 {
        return Err("corrupt_personal_catalog");
    }
    Ok(log)
}

fn origin(p: &Provider) -> Outcome<String> {
    if p.endpoint().is_empty() || !valid_url(p.endpoint()) {
        return Err("unsupported_provider_protocol");
    }
    let authority = crate::brain::origin_of(p.endpoint());
    if authority.is_empty() {
        return Err("unknown_origin");
    }
    Ok(p.endpoint().trim_end_matches('/').to_string())
}
fn prepare(cat: &Catalog, row: &Row) -> Outcome<Model> {
    let v = &row.entry;
    let mut model = schema::parse(v).map_err(|e| e.code)?;
    let pid = v["provider"].as_str().unwrap();
    let p = cat.providers.get(pid).ok_or("provider_not_configured")?;
    if origin(p)? != row.origin {
        return Err("provider_origin_changed");
    }
    if cat.replaces.contains_key(&model.id)
        || cat
            .replaces
            .values()
            .any(|id| id == &model.id && cat.model(pid, id).is_none())
    {
        return Err("migration_conflict");
    }
    if let Some(base) = cat.model(pid, &model.id) {
        if cat.responses(pid, &model.id) != (model.api_protocol == "responses") {
            return Err("protocol_conflict");
        }
        // Model metadata must not lower a known safety budget estimate.
        model.cost_floor = Some((
            base.input_usd.unwrap_or(1.),
            base.cached_input_usd
                .unwrap_or(base.input_usd.unwrap_or(1.)),
            base.output_usd.unwrap_or(4.),
        ));
    } else {
        if p.models.len() >= 1024 {
            return Err("provider_model_limit");
        }
        model.cost_floor = Some((1., 1., 4.));
    }
    if model.label.is_empty() {
        model.label = model.id.clone()
    }
    model.personal = true;
    Ok(model)
}
fn overlay(base: Arc<Catalog>, log: &Ledger) -> Arc<Catalog> {
    let mut result = base;
    if log.revision == 0 && log.changes.is_empty() {
        return result;
    }
    let cat = Arc::make_mut(&mut result);
    cat.personal_revision = log.revision;
    for row in rows(log).values() {
        match prepare(cat, row) {
            Ok(model) => {
                let pid = row.entry["provider"].as_str().unwrap();
                let list = &mut cat.providers.get_mut(pid).unwrap().models;
                if let Some(m) = list.iter_mut().find(|m| m.id == model.id) {
                    *m = model
                } else {
                    list.push(model)
                }
            }
            Err(_) => cat.personal_inactive += 1,
        }
    }
    result
}
pub(super) fn apply(root: &Path, base: Arc<Catalog>) -> Arc<Catalog> {
    match read_log(root) {
        Ok(log) => overlay(base, &log),
        Err(_) => {
            let mut cat = base;
            Arc::make_mut(&mut cat).personal_error = true;
            cat
        }
    }
}

fn input(file: &str) -> Outcome<Value> {
    let mut buf = Vec::new();
    if file == "-" {
        std::io::stdin()
            .lock()
            .take(ENTRY_LIMIT as u64 + 1)
            .read_to_end(&mut buf)
            .map_err(|_| "input_read_failed")?;
    } else {
        let path = Path::new(file);
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !name.ends_with(".json")
            || name.starts_with(".env")
            || name == "brain_config.json"
            || file.starts_with(r"\\")
            || file.starts_with("//")
            || !fs::symlink_metadata(path)
                .is_ok_and(|m| m.is_file() && m.len() <= ENTRY_LIMIT as u64)
        {
            return Err("expected_local_json_file");
        }
        fs::File::open(path)
            .map_err(|_| "input_read_failed")?
            .take(ENTRY_LIMIT as u64 + 1)
            .read_to_end(&mut buf)
            .map_err(|_| "input_read_failed")?;
    }
    if buf.len() > ENTRY_LIMIT {
        return Err("entry_too_large");
    }
    decode(&buf).ok_or("invalid_json")
}

fn save(root: &Path, log: &Ledger) -> Outcome<()> {
    let bytes = serde_json::to_vec(log).map_err(|_| "serialization_failed")?;
    if bytes.len() > MAX_BYTES || log.changes.len() > 2048 {
        return Err("personal_catalog_full");
    }
    let temp = root.join(format!(".af01-{}-{}.tmp", std::process::id(), log.revision));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|_| "write_failed")?;
    let result = (|| {
        f.write_all(&bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&temp, root.join(FILE))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
        return Err("write_failed");
    }
    if fs::read(root.join(FILE)).ok().as_deref() != Some(bytes.as_slice()) {
        return Err("readback_failed");
    }
    Ok(())
}
fn writer(root: &Path) -> Outcome<fs::File> {
    if crate::safety::KillSwitch::new(root).is_triggered() {
        return Err("emergency_stopped");
    }
    fs::create_dir_all(root).map_err(|_| "write_failed")?;
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("model_catalog_personal.lock"))
        .map_err(|_| "write_failed")?;
    f.try_lock().map_err(|_| "catalog_busy")?;
    Ok(f)
}
fn revision(text: &str) -> Outcome<u64> {
    text.parse().map_err(|_| "invalid_revision")
}

fn describe(cat: &Catalog, log: &Ledger, reference: &str) -> Outcome<Value> {
    let (pid, id) = reference
        .split_once('/')
        .ok_or("expected_provider_slash_id")?;
    let pid = base_provider(cat, pid).unwrap_or(pid);
    let k = format!("{pid}/{id}");
    let item = cat.model(pid, id);
    let personal = rows(log)
        .get(&k)
        .copied()
        .filter(|row| schema::parse(&row.entry).is_ok());
    if item.is_none() && personal.is_none() {
        return Err("model_not_found");
    }
    let active = item.is_some_and(|m| m.personal);
    let model = if active {
        personal.map(|r| r.entry.clone()).unwrap_or_default()
    } else {
        json!(item)
    };
    Ok(
        json!({"ok":true,"revision":log.revision,"provider":pid,"id":id,"personal":active,
     "inactive_personal":personal.is_some()&&!active,"model":model,
     "vision_status":item.map(Model::vision_status),
     "thinking_previews":item.map(|_|cat.previews(pid,id,cat.responses(pid,id))),
     "chat_previews":item.map(|_|cat.previews(pid,id,false)),
     "protocol":item.map(|_|if cat.responses(pid,id){"responses"}else{"chat"})}),
    )
}

fn commit(root: &Path, log: &mut Ledger) -> Outcome<()> {
    log.revision = log.revision.checked_add(1).ok_or("revision_overflow")?;
    if crate::safety::KillSwitch::new(root).is_triggered() {
        return Err("emergency_stopped");
    }
    save(root, log)
}

pub fn run(root: &Path, args: &[&str]) -> Result<Value, Problem> {
    let (op, file, expected) = match args {
        ["schema"] => return Ok(schema()),
        ["example"] => {
            return serde_json::from_str(crate::agent::EXAMPLE)
                .map_err(|_| "invalid_example".into())
        }
        ["list"] | ["list", "--brief"] => ("list", "", None),
        ["describe", rf] => ("describe", *rf, None),
        ["validate", "--file", f] => ("validate", *f, None),
        ["diff", "--file", f] => ("diff", *f, None),
        ["merge", "--file", f, "--if-revision", n] => ("merge", *f, Some(revision(n)?)),
        ["rollback", "--if-revision", n] => ("rollback", "", Some(revision(n)?)),
        _ => return Err("see_catalog_guide".into()),
    };
    let data = if matches!(op, "validate" | "diff" | "merge") {
        Some(input(file)?)
    } else {
        None
    };
    let _lock = expected.map(|_| writer(root)).transpose()?;
    let mut log = read_log(root)?;
    if expected.is_some_and(|n| n != log.revision) {
        return Err("revision_conflict".into());
    }
    if op == "rollback" {
        let previous = log.changes.pop().ok_or("nothing_to_rollback")?;
        schema::parse(&previous.entry)?;
        commit(root, &mut log)?;
        return Ok(
            json!({"ok":true,"operation":"rollback","reference":key(&previous.entry),"revision":log.revision,"written":true,"execution_status":"confirmed"}),
        );
    }
    let base = select_catalog(root, Settings::get(root), false, None, false).0;
    let cat = overlay(base.clone(), &log);
    if op == "describe" {
        return describe(&cat, &log, file).map_err(Into::into);
    }
    if op == "list" {
        let mut models = vec![];
        for (pid, p) in &cat.providers {
            for m in &p.models {
                models.push(json!({"reference":format!("{}/{}",pid,m.id),"vision":m.vision_status(),"personal":m.personal}))
            }
        }
        return Ok(
            json!({"ok":true,"revision":log.revision,"source":cat.source,"personal_inactive":cat.personal_inactive,"models":models}),
        );
    }
    let mut v = data.ok_or("missing_entry")?;
    schema::parse(&v)?;
    let pid =
        base_provider(&base, v["provider"].as_str().unwrap()).ok_or("provider_not_configured")?;
    v["provider"] = json!(pid);
    let row = Row {
        origin: origin(&base.providers[pid])?,
        entry: v,
    };
    let model = prepare(&base, &row)?;
    let reference = key(&row.entry);
    let before = describe(&cat, &log, &reference).ok();
    let same = rows(&log)
        .get(&reference)
        .is_some_and(|old| old.origin == row.origin && old.entry == row.entry)
        && cat.model(pid, &model.id).is_some_and(|m| m.personal);
    let operation = if same {
        "unchanged"
    } else if cat.model(pid, &model.id).is_some() {
        "update"
    } else {
        "add"
    };
    let mut reply = json!({"ok":true,"operation":operation,"revision":log.revision,"reference":reference,"written":false,
    "source_verified_by_program":false,"activated":false});
    if op == "diff" {
        reply["before"] = before.map(|v| v["model"].clone()).unwrap_or_default();
        reply["after"] = row.entry.clone();
        reply["provider_origin"] = json!(crate::brain::origin_of(&row.origin));
    }
    if !same && cat.providers[pid].models.len() >= 1024 && cat.model(pid, &model.id).is_none() {
        return Err("provider_model_limit".into());
    }
    if op == "merge" && !same {
        log.changes.push(row);
        // Validate the effective catalog before committing a new revision.
        let preview = overlay(base.clone(), &log);
        if !preview.model(pid, &model.id).is_some_and(|m| m.personal)
            || preview.personal_inactive > cat.personal_inactive
        {
            return Err("personal_conflict".into());
        }
        commit(root, &mut log)?;
        reply["revision"] = json!(log.revision);
        reply["written"] = json!(true);
        reply["execution_status"] = json!("confirmed");
    }
    Ok(reply)
}
