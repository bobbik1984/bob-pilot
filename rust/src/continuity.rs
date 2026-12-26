//! Durable evidence only. The owner retains the goal, credentials and plan.
//! Opening a record gives no input authority and never replays a command.
use crate::{
    hitl::{hash, Frame, Session},
    local_seal::transform,
    state::now_unix_secs,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::Write,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::Mutex,
};

type R<T> = Result<T, &'static str>;
const TTL: u64 = 7200;
const MAX_RANGES: usize = 128;
const IO: &str = "continuation_unavailable";
const RECHECK: &str = "continuation_recheck_required";
const REVIEW: &str = "continuation_review_only";
const TARGET: &str = "target_changed";

#[derive(Serialize, Deserialize)]
struct Range {
    sheet: u64,
    address: String,
    digest: u64,
}
#[derive(Default, Serialize, Deserialize)]
struct Page {
    key: u64,
    fields: HashMap<String, u64>,
    // Protected fields and previous controls can only restrict future actions.
    protected: HashSet<String>,
    used: HashSet<u64>,
}
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    version: u8,
    id: String,
    updated: u64,
    host: bool,
    progress: Option<(u64, u64)>,
    observations: u64,
    writes: u64,
    confirmed: u64,
    inflight: bool,
    uncertain: bool,
    restricted: bool,
    last: Step,
    ranges: Vec<Range>,
    page: Option<Page>,
}

#[derive(Default, Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Step {
    #[default]
    Start,
    Sheet,
    Web,
    Window,
    Input,
    Other,
}

fn now() -> u64 {
    now_unix_secs() as u64
}
fn valid_id(s: &str) -> bool {
    s.len() == 16
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}
fn valid_time(s: &Saved, t: u64) -> bool {
    t.checked_sub(s.updated).is_some_and(|v| v < TTL)
}
fn folder(root: &Path) -> PathBuf {
    root.join("continuations-v1")
}

// The difference includes time spent asleep, unlike a pause caused by model latency.
fn sleep_clock() -> Option<u64> {
    #[link(name = "kernel32")]
    extern "system" {
        fn QueryUnbiasedInterruptTime(t: *mut u64) -> i32;
        fn GetTickCount64() -> u64;
    }
    let mut active = 0;
    unsafe {
        if QueryUnbiasedInterruptTime(&mut active) == 0 {
            return None;
        }
        Some(GetTickCount64().saturating_sub(active / 10000))
    }
}
fn woke(previous: Option<u64>, current: Option<u64>) -> bool {
    matches!((previous,current),(Some(a),Some(b)) if a.abs_diff(b)>1000)
}

struct Lease {
    path: PathBuf,
    _owner: File,
}
impl Lease {
    fn open(root: &Path, id: &str) -> R<Self> {
        if !valid_id(id) {
            return Err("invalid_args");
        }
        let base = folder(root);
        fs::create_dir_all(&base).map_err(|_| IO)?;
        let path = base.join(format!("{id}.dpapi"));
        // Exclusive OS handle released even on abort. No stale PID stealing.
        let owner = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(0x04000000)
            .open(path.with_extension("lock"))
            .map_err(|_| "continuation_busy")?;
        Ok(Self {
            path,
            _owner: owner,
        })
    }
    fn read(&self, id: &str) -> R<Saved> {
        if self.path.metadata().map_err(|_| IO)?.len() > 131072 {
            return Err(IO);
        }
        let mut bytes = fs::read(&self.path).map_err(|_| IO)?;
        let bytes = transform(&mut bytes, false).map_err(|_| IO)?;
        let s: Saved = serde_json::from_slice(&bytes).map_err(|_| IO)?;
        if s.id != id || s.version != 1 || s.ranges.len() > MAX_RANGES {
            return Err(IO);
        }
        if !valid_time(&s, now()) {
            let _ = fs::remove_file(&self.path);
            return Err("continuation_expired");
        }
        Ok(s)
    }
    fn save(&self, s: &Saved) -> R<()> {
        let mut plain = serde_json::to_vec(s).map_err(|_| IO)?;
        let data = transform(&mut plain, true).map_err(|_| IO)?;
        if data.len() > 131072 {
            return Err(IO);
        }
        let tmp = self.path.with_extension("tmp");
        let _ = fs::remove_file(&tmp);
        let mut f = File::create_new(&tmp).map_err(|_| IO)?;
        f.write_all(&data)
            .and_then(|_| f.sync_all())
            .map_err(|_| IO)?;
        drop(f);
        fs::rename(tmp, &self.path).map_err(|_| IO)
    }
}
fn summary(s: &Saved) -> Value {
    json!({"continuation_id":s.id,"updated":s.updated,"source":if s.host{"mcp"}else{"hud"},
           "agent_progress":s.progress.map(|(done,total)|json!({"done":done,"total":total})),
           "last":s.last,"observations":s.observations,"writes_dispatched":s.writes,
           "confirmed_writes":s.confirmed,"uncertain":s.inflight||s.uncertain,"restricted":s.restricted,
           "ranges":s.ranges.len(),"has_web":s.page.is_some()})
}

pub fn pending(root: &Path, host: bool) -> Vec<Value> {
    let mut records = vec![];
    let Ok(entries) = fs::read_dir(folder(root)) else {
        return records;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !matches!(
            p.extension().and_then(|v| v.to_str()),
            Some("dpapi" | "tmp")
        ) {
            continue;
        }
        let Some(id) = p.file_stem().and_then(|v| v.to_str()) else {
            continue;
        };
        let Ok(lease) = Lease::open(root, id) else {
            continue;
        };
        let _ = fs::remove_file(lease.path.with_extension("tmp"));
        if let Ok(s) = lease.read(id) {
            if s.host == host {
                records.push(summary(&s))
            }
        }
    }
    records.sort_by_key(|s| std::cmp::Reverse(s["updated"].as_u64()));
    records
}

struct Journal {
    lease: Lease,
    data: Saved,
    resumed: bool,
    checked: HashSet<usize>,
    web_checked: bool,
    clock: Option<u64>,
    changed: HashSet<usize>,
    broken: bool,
}
impl Journal {
    fn open(root: &Path, host: bool, id: Option<&str>) -> R<Self> {
        let (lease, data) = if let Some(key) = id {
            let lease = Lease::open(root, key)?;
            let mut saved = lease.read(key)?;
            if saved.host != host {
                return Err(IO);
            }
            saved.uncertain |= saved.inflight;
            saved.inflight = false;
            (lease, saved)
        } else {
            if pending(root, host).len() >= 32 {
                return Err("continuation_limit");
            }
            let id = format!(
                "{:016x}",
                hash((
                    std::process::id(),
                    std::thread::current().id(),
                    std::time::SystemTime::now()
                ))
            );
            let lease = Lease::open(root, &id)?;
            if lease.path.exists() {
                return Err(IO);
            }
            let saved = Saved {
                version: 1,
                id,
                host,
                updated: now(),
                ..Default::default()
            };
            lease.save(&saved)?;
            (lease, saved)
        };
        Ok(Self {
            lease,
            data,
            resumed: id.is_some(),
            checked: Default::default(),
            changed: Default::default(),
            clock: sleep_clock(),
            web_checked: false,
            broken: false,
        })
    }
    fn save(&mut self) -> R<()> {
        self.data.updated = now();
        let r = self.lease.save(&self.data);
        self.broken |= r.is_err();
        r
    }
    fn suspend(&mut self) {
        self.resumed = true;
        self.checked.clear();
        self.web_checked = false;
        self.changed.clear();
        self.clock = sleep_clock();
    }
    fn status(&self) -> Value {
        let mut v = summary(&self.data);
        v["recovered"] = json!(self.resumed);
        v["review_only"] = json!(self.data.uncertain || self.data.restricted || self.broken);
        v["recheck_ranges"] = json!(self
            .data
            .ranges
            .iter()
            .enumerate()
            .filter(|(i, _)| !self.checked.contains(i))
            .map(|(_, r)| json!({"sheet":format!("w{:016x}",r.sheet),"range":r.address}))
            .collect::<Vec<_>>());
        v["recheck_page"] = json!(self.data.page.is_some() && !self.web_checked);
        v["changed_ranges"] = json!(self.changed.len());
        v["protected_fields"] = json!(self.data.page.as_ref().map_or(0, |p| p.protected.len()));
        v["write_permission_restored"] = json!(false);
        v
    }
}
#[derive(Default)]
pub struct Lane(Mutex<Option<Journal>>);
impl Lane {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Journal>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    // Graceful app exit has the same evidence rules as unexpected process
    // loss. Leave the last atomic record (including any in-flight intent).
    pub fn detach(&self) {
        self.lock().take();
    }
    pub fn close(&self) -> R<()> {
        let mut lane = self.lock();
        if let Some(j) = lane.as_ref() {
            fs::remove_file(&j.lease.path).map_err(|_| IO)?;
        }
        *lane = None;
        Ok(())
    }
    pub fn status(&self) -> Option<Value> {
        self.lock().as_ref().map(Journal::status)
    }
    pub fn start(&self, root: &Path, host: bool, id: Option<&str>) -> R<Value> {
        let mut lane = self.lock();
        if lane.is_some() {
            return Err("continuation_active");
        }
        let j = Journal::open(root, host, id)?;
        let v = j.status();
        *lane = Some(j);
        Ok(v)
    }
    fn run<T>(&self, f: impl FnOnce(&mut Journal) -> R<T>) -> R<Option<T>> {
        let mut guard = self.lock();
        let Some(j) = guard.as_mut() else {
            return Ok(None);
        };
        if j.broken {
            return Err(IO);
        }
        if !valid_time(&j.data, now()) {
            return Err("continuation_expired");
        }
        if woke(j.clock, sleep_clock()) {
            j.suspend()
        }
        f(j).map(Some)
    }
}
pub fn with_current<T>(f: impl FnOnce(&Lane) -> R<T>) -> R<Option<T>> {
    crate::hitl::current().map(|s| f(&s.1)).transpose()
}
fn writing(action: &str) -> bool {
    !crate::hitl::background(action) && action != "sheet_read_tsv"
        || matches!(
            action,
            "web_bg_open"
                | "web_bg_type"
                | "web_bg_click"
                | "recipe_replay"
                | "browser_open_url"
                | "launch_clean_edge"
                | "clipboard_stage_draft"
        )
}
impl Journal {
    fn guard(&self, kind: &str) -> R<()> {
        if !self.resumed {
            return Ok(());
        }
        match kind {
            "sheet_read_tsv"
            | "web_bg_snapshot"
            | "desktop_list_windows"
            | "desktop_capture_window"
            | "desktop_inspect_html"
            | "desktop_zoom_crop"
            | "doctor"
            | "budget_status"
            | "audit_tail"
            | "policy_check" => Ok(()),
            "web_bg_type" | "web_bg_click"
                if !self.data.restricted && !self.data.uncertain && self.data.page.is_some() =>
            {
                if !self.web_checked || self.checked.len() != self.data.ranges.len() {
                    Err(RECHECK)
                } else if !self.changed.is_empty() {
                    Err(REVIEW)
                } else {
                    Ok(())
                }
            }
            _ => Err(REVIEW),
        }
    }
    fn begin(&mut self, kind: &str) -> R<()> {
        self.guard(kind)?;
        if writing(kind) {
            if self.data.inflight {
                return Err(REVIEW);
            }
            self.data.inflight = true;
            self.save()?;
        }
        Ok(())
    }
    fn end(&mut self, kind: &str, v: &Value) -> R<Value> {
        let write = writing(kind);
        self.data.last = match kind {
            "sheet_read_tsv" | "sheet_fill_cells" => Step::Sheet,
            k if k.starts_with("web_bg_") => Step::Web,
            k if crate::observation::native_read(k) => Step::Window,
            _ if write => Step::Input,
            _ => Step::Other,
        };
        if write {
            self.data.inflight = false;
            let status = v["execution_status"].as_str();
            if status != Some("not_executed") {
                self.data.writes += u64::from(matches!(
                    status,
                    Some("dispatched" | "partially_dispatched" | "confirmed")
                ));
                self.data.confirmed += u64::from(status == Some("confirmed"));
                self.data.uncertain |= v["outcome_unknown"] == true
                    || v["write_uncertain"] == true
                    || v["ok"] != true
                    || status.is_none()
                    || status == Some("partially_dispatched");
                self.data.restricted |= !matches!(kind, "web_bg_type" | "web_bg_click");
            }
        } else if v["ok"] == true {
            self.data.observations += 1
        }
        self.save()?;
        Ok(
            json!({"id":self.data.id,"recovered":self.resumed,"changed_ranges":self.changed.len(),
          "recheck_remaining":self.data.ranges.len()-self.checked.len(),
          "protected_fields":self.data.page.as_ref().map_or(0,|p|p.protected.len()),
          "uncertain":self.data.uncertain}),
        )
    }
    fn sheet(&mut self, sheet: u64, addr: String, digest: u64) -> R<()> {
        let ranges = &mut self.data.ranges;
        let i = if let Some(i) = ranges
            .iter()
            .position(|r| r.sheet == sheet && r.address == addr)
        {
            if self.resumed && ranges[i].digest != digest {
                self.changed.insert(i);
                self.data.restricted = true;
            }
            ranges[i].digest = digest;
            i
        } else {
            if ranges.len() >= MAX_RANGES {
                return Err("continuation_range_limit");
            }
            ranges.push(Range {
                sheet,
                address: addr,
                digest,
            });
            ranges.len() - 1
        };
        self.checked.insert(i);
        Ok(())
    }
    fn frame(&mut self, key: u64, frame: &Frame, post: bool, field: Option<&str>) -> R<()> {
        if frame.blocked || frame.sensitive || frame.login {
            self.web_checked = false;
            self.data.restricted = true;
            return Ok(());
        }
        if self.data.page.as_ref().is_some_and(|p| p.key != key) {
            if self.resumed {
                self.web_checked = false;
                if post {
                    self.data.restricted = true
                }
                return Err(TARGET);
            }
            if self.data.writes > 0 {
                self.data.restricted = true
            }
            self.data.page = None
        }
        if self.resumed && self.data.page.is_none() {
            self.data.restricted = true;
        }
        let page = self.data.page.get_or_insert_with(|| Page {
            key,
            ..Default::default()
        });
        if frame.fields.len() > 128 {
            self.data.restricted = true;
            return Err(REVIEW);
        }
        if !post && (self.resumed || self.data.writes > 0) {
            for k in page.fields.keys().chain(frame.fields.keys()) {
                if page.fields.get(k) != frame.fields.get(k) {
                    page.protected.insert(k.clone());
                }
            }
        }
        if page.protected.len() > 256 {
            self.data.restricted = true;
            return Err(REVIEW);
        }
        if self.resumed && !post && field.is_some_and(|k| page.protected.contains(k)) {
            return Err("HUMAN_EDITED");
        }
        page.fields = frame.fields.clone();
        Ok(())
    }
    fn control(&mut self, id: Option<&str>, submit: bool, kind: &str) -> R<()> {
        if self.resumed {
            self.guard(kind)?;
            if submit || id.is_none() {
                return Err(REVIEW);
            }
        }
        let Some(p) = self.data.page.as_mut() else {
            self.data.restricted = true;
            return if self.resumed { Err(REVIEW) } else { Ok(()) };
        };
        let Some(id) = id else {
            self.data.restricted = true;
            return Ok(());
        };
        let signature = hash((p.key, id));
        if self.resumed && p.used.contains(&signature) {
            return Err("replay_blocked");
        }
        if p.used.len() >= 128 {
            return Err("continuation_action_limit");
        }
        p.used.insert(signature);
        self.data.restricted |= submit;
        Ok(())
    }
}

pub fn begin(kind: &str, args: &Value) -> R<()> {
    if matches!(kind, "kill_switch" | "modes") {
        return Ok(());
    }
    with_current(|l| {
        l.run(|j| {
            if j.resumed
                && kind == "web_bg_click"
                && args.get("action").is_some_and(|a| a != "click")
            {
                return Err(REVIEW);
            }
            j.begin(kind)
        })
    })?;
    Ok(())
}
pub fn finish(kind: &str, v: &mut Value) {
    if matches!(kind, "kill_switch" | "modes") || !v.is_object() {
        return;
    }
    match with_current(|l| {
        l.run(|j| {
            if kind == "web_bg_snapshot" {
                j.web_checked = v["ok"] == true && j.data.page.is_some();
            }
            j.end(kind, v)
        })
    }) {
        Ok(Some(Some(info))) => v["continuity"] = info,
        Err(_) => v["continuity"] = json!({"saved":false,"next":"check_result_only"}),
        _ => (),
    }
}
pub fn sheet_target(sheet: u64) -> R<()> {
    with_current(|l| {
        l.run(|j| {
            if j.resumed && !j.data.ranges.iter().any(|r| r.sheet == sheet) {
                return Err(TARGET);
            }
            Ok(())
        })
    })?;
    Ok(())
}
pub fn sheet(sheet: u64, range: &str, digest: u64) -> R<()> {
    with_current(|l| l.run(|j| j.sheet(sheet, range.to_ascii_uppercase(), digest)))?;
    Ok(())
}
pub fn clipboard() -> R<()> {
    with_current(|l| {
        l.run(|j| {
            if j.resumed {
                return Err(REVIEW);
            }
            j.data.restricted = true;
            j.save()
        })
    })?;
    Ok(())
}
pub fn frame(port: u16, target: &str, f: &Frame, post: bool, field: Option<&str>) -> R<()> {
    with_current(|l| {
        l.run(|j| {
            j.frame(
                hash((port, target, f.origin, f.page, f.controls)),
                f,
                post,
                field,
            )
        })
    })?;
    Ok(())
}
pub fn control(id: Option<&str>, submit: bool, typing: bool) -> R<()> {
    with_current(|l| {
        l.run(|j| {
            j.control(
                id,
                submit,
                if typing {
                    "web_bg_type"
                } else {
                    "web_bg_click"
                },
            )
        })
    })?;
    Ok(())
}
pub fn recovering() -> bool {
    crate::hitl::current().is_some_and(|s| s.1.lock().as_ref().is_some_and(|j| j.resumed))
}
pub fn manage(root: &Path, task: &Session, args: &Value, stopped: bool) -> R<Value> {
    let cmd = args["handoff"].as_str().ok_or("invalid_args")?;
    let n = args.as_object().ok_or("invalid_args")?.len();
    if cmd == "pending" && n == 1 {
        return Ok(json!({"ok":true,"pending":pending(root,true)}));
    }
    if stopped || task.mode() != crate::hitl::Mode::Running {
        return Err("continuation_blocked");
    }
    if matches!(cmd, "track" | "recover") && !task.fresh_for_continuation() {
        return Err("continuation_requires_fresh_session");
    }
    let current = match cmd {
        "track" if n == 1 => task.1.start(root, true, None)?,
        "recover" if n == 2 => task.1.start(
            root,
            true,
            Some(args["continuation_id"].as_str().ok_or("invalid_args")?),
        )?,
        "finish" if n == 1 => {
            if task.1.status().is_none() {
                return Err(IO);
            }
            task.1.close()?;
            task.stop();
            return Ok(json!({"ok":true,"closed":true,"handoff":"Stopped"}));
        }
        "mark" if n == 3 => {
            let done = args["done"].as_u64().ok_or("invalid_args")?;
            let total = args["total"].as_u64().ok_or("invalid_args")?;
            if total == 0 || done > total || total > 1_000_000 {
                return Err("invalid_args");
            }
            task.1
                .run(|j| {
                    j.data.progress = Some((done, total));
                    j.save()?;
                    Ok(j.status())
                })?
                .ok_or(IO)?
        }
        "suspend" if n == 1 => task
            .1
            .run(|j| {
                j.suspend();
                j.save()?;
                Ok(j.status())
            })?
            .ok_or(IO)?,
        _ => return Err("invalid_args"),
    };
    Ok(json!({"ok":true,"continuity":current,"reobserve":matches!(cmd,"recover"|"suspend")}))
}
pub fn hud_request(text: &str) -> Option<(&str, &str)> {
    if let Some(goal) = text.strip_prefix("/track ") {
        return (!goal.trim().is_empty()).then_some(("", goal.trim()));
    }
    let (id, goal) = text.strip_prefix("/recover ")?.split_once(' ')?;
    (valid_id(id) && !goal.trim().is_empty()).then_some((id, goal.trim()))
}
pub fn hud_error(en: bool) -> String {
    if en {
        "Checkpoint unavailable. No action was taken. Use /recover to check pending work."
    } else {
        "断点不可用，未发起操作。输入 /recover 查看可核对的任务。"
    }
    .into()
}
pub fn hud_list(root: &Path, en: bool) -> String {
    let mut out = if en {
        "Start with /track <goal>. When idle, use /recover <id> <goal> to recheck. No automatic retries."
    } else {
        "以 /track 任务内容 开始。空闲时输入 /recover 编号 当前目标 重新核对。不会自动重做。"
    };
    let rows = pending(root, false);
    if rows.is_empty() {
        out = if en {
            "No pending checkpoints. Use /track <goal> for a long task."
        } else {
            "没有待接回的任务。长任务可输入 /track 任务内容。"
        };
    }
    let mut text = out.to_owned();
    for r in rows {
        let id = r["continuation_id"].as_str().unwrap_or("");
        let minutes = now().saturating_sub(r["updated"].as_u64().unwrap_or(0)) / 60;
        let n = r["observations"].as_u64().unwrap_or(0);
        let m = r["writes_dispatched"].as_u64().unwrap_or(0);
        let flag = if r["uncertain"] == true {
            if en {
                " · review only"
            } else {
                " · 仅核对"
            }
        } else {
            ""
        };
        text.push_str(&if en {
            format!("\n{id} · {minutes} min ago · {n} observations / {m} actions{flag}")
        } else {
            format!("\n{id} · {minutes} 分钟前 · 观察 {n} 次 / 操作 {m} 次{flag}")
        });
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rc6_crash_intent_is_review_only_and_exclusive() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let mut j = Journal::open(root, true, None).unwrap();
        let id = j.data.id.clone();
        j.begin("web_bg_click").unwrap();
        assert!(pending(root, true).is_empty());
        assert!(Journal::open(root, true, Some(&id)).is_err());
        drop(j);
        assert!(pending(root, false).is_empty());
        assert!(Journal::open(root, false, Some(&id)).is_err());
        assert_eq!(pending(root, true)[0]["uncertain"], true);
        let mut j = Journal::open(root, true, Some(&id)).unwrap();
        j.begin("web_bg_snapshot").unwrap();
        j.end("web_bg_snapshot", &json!({"ok":true})).unwrap();
        assert_eq!(j.begin("desktop_click"), Err(REVIEW));
        assert_eq!(j.begin("web_bg_click"), Err(REVIEW));
        assert!(j.data.uncertain);
    }
    #[test]
    fn rc6_receipts_are_sealed_expiring_and_bound_to_id() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let mut j = Journal::open(root, true, None).unwrap();
        let id = j.data.id.clone();
        let path = j.lease.path.clone();
        j.sheet(8, "C135:D138".into(), 42).unwrap();
        j.end(
            "sheet_read_tsv",
            &json!({"ok":true,"text":"DO_NOT_SAVE_ANY_USER_INPUT"}),
        )
        .unwrap();
        let mut bytes = std::fs::read(&path).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("C135:D138"));
        let plain = String::from_utf8(transform(&mut bytes, false).unwrap()).unwrap();
        assert!(!plain.contains("DO_NOT_SAVE"));
        assert!(valid_time(&j.data, j.data.updated + TTL - 1));
        assert!(!valid_time(&j.data, j.data.updated + TTL));
        assert!(!valid_time(&j.data, j.data.updated - 1));
        drop(j);
        let other = "0123456789abcdef";
        fs::copy(&path, path.with_file_name(format!("{other}.dpapi"))).unwrap();
        assert!(Journal::open(root, true, Some(other)).is_err());
        bytes[0] ^= 1;
        fs::write(path, bytes).unwrap();
        assert!(Journal::open(root, true, Some(&id)).is_err());
        assert!(Journal::open(root, true, Some("../abc")).is_err());
    }
    #[test]
    fn rc6_resume_requires_fresh_scoped_evidence() {
        let t = tempfile::tempdir().unwrap();
        let mut j = Journal::open(t.path(), true, None).unwrap();
        let id = j.data.id.clone();
        let mut f = Frame::default();
        f.fields.insert("x".into(), 12);
        j.frame(42, &f, false, None).unwrap();
        j.sheet(44, "A1".into(), 88).unwrap();
        j.begin("web_bg_click").unwrap();
        j.control(Some("first"), false, "web_bg_click").unwrap();
        j.end(
            "web_bg_click",
            &json!({"ok":true,"execution_status":"dispatched"}),
        )
        .unwrap();
        drop(j);
        let mut j = Journal::open(t.path(), true, Some(&id)).unwrap();
        assert_eq!(j.begin("web_bg_type"), Err(RECHECK));
        assert_eq!(j.frame(9, &f, false, None), Err(TARGET));
        f.fields.insert("x".into(), 13);
        j.frame(42, &f, false, None).unwrap();
        j.web_checked = true;
        assert_eq!(j.begin("web_bg_type"), Err(RECHECK));
        j.sheet(44, "A1".into(), 88).unwrap();
        assert_eq!(j.frame(42, &f, false, Some("x")), Err("HUMAN_EDITED"));
        assert_eq!(
            j.control(Some("first"), false, "web_bg_click"),
            Err("replay_blocked")
        );
        assert_eq!(j.control(Some("fresh"), true, "web_bg_click"), Err(REVIEW));
        j.control(Some("fresh"), false, "web_bg_type").unwrap();
        j.sheet(44, "A1".into(), 89).unwrap();
        assert_eq!(j.guard("web_bg_click"), Err(REVIEW));
        assert_eq!(j.status()["changed_ranges"], 1);
    }
    #[test]
    fn rc6_hud_exit_preserves_work_stop_discards_it() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let task = Session::default();
        let info = task.1.start(root, false, None).unwrap();
        let id = info["continuation_id"].as_str().unwrap();
        task.1.run(|j| j.begin("desktop_click")).unwrap();
        task.shutdown();
        assert_eq!(task.mode(), crate::hitl::Mode::Stopped);
        assert!(pending(root, true).is_empty());
        assert!(hud_list(root, false).contains(id));
        let next = Session::default();
        let record = next.1.start(root, false, Some(id)).unwrap();
        assert_eq!(record["review_only"], true);
        assert_eq!(record["writes_dispatched"], 0);
        next.stop();
        assert!(pending(root, false).is_empty());
    }
    #[test]
    fn rc6_sleep_and_stop_never_grant_permission() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let task = Session::default();
        let v = manage(root, &task, &json!({"handoff":"track"}), false).unwrap();
        let id = &v["continuity"]["continuation_id"];
        assert_eq!(
            manage(
                root,
                &task,
                &json!({"handoff":"mark","done":4,"total":3}),
                false
            ),
            Err("invalid_args")
        );
        assert!(manage(
            root,
            &task,
            &json!({"handoff":"track","prompt":"ignored"}),
            false
        )
        .is_err());
        assert!(woke(Some(100), Some(2100)));
        assert!(!woke(Some(100), Some(103)));
        task.1.lock().as_mut().unwrap().clock = Some(u64::MAX);
        assert_eq!(task.1.run(|j| j.begin("desktop_type")), Err(REVIEW));
        task.stop();
        let cmd = json!({"handoff":"recover","continuation_id":id});
        assert!(manage(root, &task, &cmd, false).is_err());
        assert!(manage(root, &Session::default(), &cmd, false).is_err());
        assert!(pending(root, true).is_empty());
        assert!(hud_request("/recover abc prompt").is_none());
        assert_eq!(
            hud_request("/recover 0123456789abcdef current task"),
            Some(("0123456789abcdef", "current task"))
        );
    }
}
