//! Runtime model inventory. Contains no credentials or model request transport.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
pub mod personal;
mod subscription;
#[cfg(test)]
mod tests;
mod thinking;
type Fetch = fn(&str) -> Result<Vec<u8>, String>;
const BUNDLED: &str = include_str!("models.default.json");
const MAX_BYTES: usize = 2 * 1024 * 1024;
const CACHE: &str = "model_catalog_cache.json";
const TTL: u64 = 6 * 3600;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Model {
    #[serde(skip)]
    pub personal: bool,
    #[serde(skip)]
    cost_floor: Option<(f64, f64, f64)>,
    pub id: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    tier: String,
    #[serde(default)]
    context_window: u64,
    #[serde(default)]
    pub max_tokens: u64,
    #[serde(default)]
    capabilities: Vec<String>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    vision: Value,
    input_usd: Option<f64>,
    cached_input_usd: Option<f64>,
    output_usd: Option<f64>,
    #[serde(default, deserialize_with = "thinking::read_rule")]
    pub thinking: thinking::Thinking,
    #[serde(default)]
    api_protocol: String,
    #[serde(default)]
    replaces: Vec<String>,
}
impl Model {
    pub fn vision_status(&self) -> &'static str {
        let declared = self
            .capabilities
            .iter()
            .any(|s| matches!(s.as_str(), "vision" | "image_input"));
        // Older catalogs may explicitly opt in through capabilities alone.
        if self.vision.is_null() && declared {
            return "supported";
        }
        if self.vision["verified"] != true
            || !self.vision["sources"].as_array().is_some_and(|list| {
                !list.is_empty()
                    && list.len() <= 5
                    && list.iter().all(|v| {
                        v.as_str()
                            .is_some_and(|url| url.starts_with("https://") && valid_url(url))
                    })
            })
            || !self.vision["verified_date"]
                .as_str()
                .is_some_and(|d| d.len() == 10)
        {
            return "unknown";
        }
        match (self.vision["image_input"].as_bool(), declared) {
            (Some(true), true) => "supported",
            (Some(false), false) => "unsupported",
            _ => "unknown",
        }
    }
    pub fn vision(&self) -> bool {
        self.vision_status() == "supported"
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Provider {
    name: String,
    api: String,
    base_url: String,
    #[serde(default)]
    openai_base_url: String,
    #[serde(default)]
    alt_base_url: String,
    #[serde(default)]
    region: String,
    #[serde(default)]
    pub transcription_model: String,
    #[serde(default)]
    pub realtime_transcription_model: String,
    pub default_model: String,
    pub models: Vec<Model>,
}
impl Provider {
    fn endpoint(&self) -> &str {
        if self.api == "anthropic-messages" {
            &self.openai_base_url
        } else {
            &self.base_url
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Catalog {
    #[serde(skip)]
    personal_revision: u64,
    #[serde(skip)]
    personal_inactive: usize,
    #[serde(skip)]
    personal_error: bool,
    schema_version: String,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    verified_date: String,
    #[serde(default)]
    replaces: BTreeMap<String, String>,
    pub providers: BTreeMap<String, Provider>,
    #[serde(skip)]
    root: PathBuf,
    #[serde(skip)]
    pub source: &'static str,
    #[serde(skip)]
    fetched_at: Option<u64>,
}
fn safe_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 256 && !s.chars().any(|c| c.is_control() || c.is_whitespace())
}
fn valid_url(s: &str) -> bool {
    !s.contains(['\\', '@', '#', '?'])
        && !s.chars().any(|c| c.is_control() || c.is_whitespace())
        && crate::brain::parse_http_url(s).is_ok_and(|p| {
            p.port != 0
                && p.host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
        })
}
fn forbidden(v: &Value) -> bool {
    match v {
        Value::Object(map) => map.iter().any(|(k, v)| {
            matches!(
                k.to_ascii_lowercase().replace(['_', '-'], "").as_str(),
                "apikey"
                    | "apikeys"
                    | "providerkeys"
                    | "authorization"
                    | "password"
                    | "secret"
                    | "headers"
                    | "accesstoken"
                    | "token"
            ) || forbidden(v)
        }),
        Value::Array(a) => a.iter().any(forbidden),
        _ => false,
    }
}
fn resolve<'a>(map: &'a BTreeMap<String, String>, start: &'a str) -> &'a str {
    let mut id = start;
    for _ in 0..3 {
        let Some(next) = map.get(id) else { return id };
        id = next;
    }
    // Never apply part of a cycle or an overlong chain.
    if map.contains_key(id) {
        start
    } else {
        id
    }
}

impl Catalog {
    fn parse(value: Value, root: &Path, source: &'static str) -> Option<Self> {
        if forbidden(&value) {
            return None;
        }
        let mut cat: Self = serde_json::from_value(value).ok()?;
        if cat.schema_version != "1.0.0" || cat.providers.is_empty() || cat.providers.len() > 128 {
            return None;
        }
        cat.root = root.into();
        cat.source = source;
        for (id, p) in &mut cat.providers {
            if !safe_id(id)
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-.".contains(&b))
                || p.name.trim().is_empty()
                || !valid_url(&p.base_url)
                || !matches!(
                    p.api.as_str(),
                    "openai-completions" | "openai-responses" | "anthropic-messages"
                )
                || [&p.alt_base_url, &p.openai_base_url]
                    .iter()
                    .any(|u| !u.is_empty() && !valid_url(u))
                || (!p.realtime_transcription_model.is_empty() && !safe_id(&p.realtime_transcription_model))
                || (!p.transcription_model.is_empty() && !safe_id(&p.transcription_model))
                || p.models.is_empty()
                || p.models.len() > 1024
            {
                return None;
            }
            if !safe_id(&p.default_model) {
                return None;
            }
            let mut ids = HashSet::new();
            for m in &mut p.models {
                if !safe_id(&m.id)
                    || !ids.insert(m.id.clone())
                    || [m.input_usd, m.cached_input_usd, m.output_usd]
                        .iter()
                        .flatten()
                        .any(|v| *v < 0. || !v.is_finite())
                    || !matches!(m.api_protocol.as_str(), "" | "responses" | "chat")
                {
                    return None;
                }
                if m.label.is_empty() {
                    m.label = m.id.clone()
                }
                for old in &m.replaces {
                    cat.replaces
                        .entry(old.clone())
                        .or_insert_with(|| m.id.clone());
                }
            }
        }
        if cat.replaces.iter().any(|(a, b)| !safe_id(a) || !safe_id(b)) {
            return None;
        }
        for p in cat.providers.values_mut() {
            let target = resolve(&cat.replaces, &p.default_model);
            if !p.models.iter().any(|m| m.id == target) {
                return None;
            }
            if target != p.default_model {
                log(
                    root,
                    &format!("info migrated model id: {} -> {target}", p.default_model),
                );
                p.default_model = target.into();
            }
        }
        Some(cat)
    }
    pub fn builtin() -> Arc<Self> {
        static DEFAULT: OnceLock<Arc<Catalog>> = OnceLock::new();
        DEFAULT
            .get_or_init(|| {
                Arc::new(
                    Self::parse(
                        serde_json::from_str(BUNDLED).unwrap(),
                        Path::new(""),
                        "builtin",
                    )
                    .expect("bundled catalog"),
                )
            })
            .clone()
    }
    pub fn provider(&self, id: &str) -> Option<&Provider> {
        self.providers.get(id).or_else(|| match id {
            "gemini" => self.providers.get("google"),
            "google" => self.providers.get("gemini"),
            _ => None,
        })
    }
    pub fn preset(&self, id: &str) -> (&str, &str) {
        self.provider(id)
            .map(|p| (p.default_model.as_str(), p.endpoint()))
            .unwrap_or(("", ""))
    }
    pub fn model(&self, pid: &str, id: &str) -> Option<&Model> {
        self.provider(pid)?.models.iter().find(|m| m.id == id)
    }
    pub fn default_provider(&self, preferred: &str) -> &str {
        self.providers
            .get_key_value(preferred)
            .filter(|(_, p)| !p.endpoint().is_empty())
            .or_else(|| {
                self.providers
                    .iter()
                    .find(|(_, p)| !p.endpoint().is_empty())
            })
            .map_or("", |(k, _)| k.as_str())
    }
    pub fn migrate(&self, pid: &str, id: &str, base: &str) -> String {
        let Some(p) = self.provider(pid) else {
            return id.into();
        };
        let origin = crate::brain::origin_of(base);
        if origin.is_empty()
            || ![p.endpoint(), &p.alt_base_url]
                .iter()
                .any(|b| crate::brain::origin_of(b) == origin)
        {
            return id.into();
        }
        let key = if self.source == "builtin" {
            self.replaces
                .keys()
                .find(|k| k.eq_ignore_ascii_case(id))
                .map_or(id, String::as_str)
        } else {
            id
        };
        let target = resolve(&self.replaces, key);
        if target == key || !p.models.iter().any(|m| m.id == target) {
            return id.into();
        }
        log(
            &self.root,
            &format!("info migrated model id: {id} -> {target}"),
        );
        target.into()
    }
    pub fn responses(&self, pid: &str, id: &str) -> bool {
        match self.model(pid, id).map(|m| m.api_protocol.as_str()) {
            Some("responses") => true,
            Some("chat") => false,
            _ => {
                self.provider(pid)
                    .is_some_and(|p| p.api == "openai-responses")
                    || (self.source != "builtin"
                        && Self::builtin()
                            .model(pid, id)
                            .is_some_and(|m| m.api_protocol == "responses"))
            }
        }
    }
    pub fn cost(&self, pid: &str, id: &str, pt: u64, cache: u64, ct: u64) -> f64 {
        let m = self.model(pid, id);
        let input = m.and_then(|m| m.input_usd).unwrap_or(1.);
        let cached = m.and_then(|m| m.cached_input_usd).unwrap_or(input);
        let output = m.and_then(|m| m.output_usd).unwrap_or(4.);
        let (a, b, c) = m.and_then(|m| m.cost_floor).unwrap_or_default();
        let (input, cached, output) = (input.max(a), cached.max(b), output.max(c));
        let hit = cache.min(pt);
        ((pt - hit) as f64 * input + hit as f64 * cached + ct as f64 * output) / 1e6
    }
    fn previews(&self, pid: &str, id: &str, responses: bool) -> serde_json::Map<String, Value> {
        self.route_levels(pid, id, responses)
            .into_iter()
            .map(|k| {
                let fields = self.fields(pid, id, &k, responses);
                (k, fields)
            })
            .collect()
    }
    pub fn view(&self) -> Value {
        let mut providers = vec![];
        let mut models = vec![];
        for (pid, p) in &self.providers {
            let pid = if pid == "google" && !self.providers.contains_key("gemini") {
                "gemini"
            } else {
                pid.as_str()
            };
            let env = match pid {
                "openai" => "OPENAI_API_KEY",
                "gemini" | "google" => "GEMINI_API_KEY",
                "qwen" => "DASHSCOPE_API_KEY",
                "doubao" => "DOUBAO_API_KEY",
                "zhipu" => "ZHIPU_API_KEY",
                "deepseek" => "DEEPSEEK_API_KEY",
                "minimax" => "MINIMAX_API_KEY",
                "kimi" => "KIMI_API_KEY",
                _ => "",
            };
            let region = if p.region.is_empty() {
                if matches!(
                    pid,
                    "doubao" | "qwen" | "zhipu" | "deepseek" | "minimax" | "kimi"
                ) {
                    "cn"
                } else {
                    "global"
                }
            } else {
                &p.region
            };
            providers.push(json!({"id":pid,"name":p.name,"region":region,"api":p.api,
            "base_url":p.base_url,"default_base_url":p.endpoint(),"alt_base_url":p.alt_base_url,
            "default_model":p.default_model,"env_var":env,"supported":!p.endpoint().is_empty()}));
            for m in &p.models {
                let levels = self.levels(pid, &m.id);
                let chat_levels = self.route_levels(pid, &m.id, false);
                let previews = self.previews(pid, &m.id, self.responses(pid, &m.id));
                let price = match (m.input_usd, m.output_usd) {
                    (Some(a), Some(b)) => format!("USD {a:.3} / {b:.3}"),
                    _ => String::new(),
                };
                models.push(json!({"provider":pid,"id":m.id,"label":m.label,"region":region,
                "tier":m.tier,"context_window":m.context_window,"max_tokens":m.max_tokens,
                "personal":m.personal,"capabilities":m.capabilities,"vision":m.vision(),"vision_status":m.vision_status(),"supported":!p.endpoint().is_empty(),
                "computer_use":m.capabilities.iter().any(|s|s=="computer_use"),
                "context":m.context_window.to_string(),"price_usd":price,
                "api_protocol":if self.responses(pid,&m.id) {"responses"}else{"chat"},
                "thinking":m.thinking,"thinking_levels":levels,"thinking_previews":previews,
                "chat_levels":chat_levels,
                "chat_previews":self.previews(pid,&m.id,false)}));
            }
        }
        let status = match self.source {
            "local" => "local",
            "cache"
                if self
                    .fetched_at
                    .is_some_and(|ts| now().checked_sub(ts).is_some_and(|age| age < TTL)) =>
            {
                "fresh"
            }
            "cache" => "stale",
            _ if !Settings::get(&self.root).url.is_empty() => "unavailable",
            _ => "disabled",
        };
        json!({"schema_version":self.schema_version,"source":self.source,"updated_at":self.updated_at,
        "personal_revision":self.personal_revision,"personal_inactive":self.personal_inactive,"personal_error":self.personal_error,
        "subscription_status":status,"fetched_at":self.fetched_at,
        "verified_date":self.verified_date,"providers":providers,"models":models})
    }
}

fn log(root: &Path, msg: &str) {
    if root.as_os_str().is_empty() {
        return;
    }
    let dir = root.join("logs");
    let _ = fs::create_dir_all(&dir);
    if let Ok(mut file) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("model_catalog.log"))
    {
        let _ = writeln!(file, "{} {msg}", now());
    }
}
fn now() -> u64 {
    crate::state::now_unix_secs() as u64
}

fn read(path: &Path) -> Option<Value> {
    let file_name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    if file_name.starts_with(".env") || file_name == "brain_config.json" {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut data = vec![];
    file.take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut data)
        .ok()?;
    decode(&data)
}
fn decode(data: &[u8]) -> Option<Value> {
    if data.len() > MAX_BYTES {
        return None;
    }
    serde_json::from_slice(data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data)).ok()
}

#[derive(Default)]
struct Settings {
    path: Option<PathBuf>,
    url: String,
}
impl Settings {
    fn get(root: &Path) -> Self {
        let mut settings = Self::default();
        let file = root.join("model_catalog.toml");
        if let Ok(data) = fs::read_to_string(&file) {
            for line in data.trim_start_matches('\u{feff}').lines() {
                let Some((key, value)) = line.split_once('=') else {
                    continue;
                };
                let Ok(value) = serde_json::from_str::<String>(value.trim()) else {
                    log(root, "invalid catalog setting");
                    continue;
                };
                if value.trim().is_empty() {
                    continue;
                }
                match key.trim() {
                    "model_catalog_path" => settings.path = Some(value.into()),
                    "model_catalog_url" => settings.url = value,
                    _ => {}
                }
            }
        }
        #[cfg(not(test))]
        if let Some(path) =
            std::env::var_os("BOB_PILOT_MODEL_CATALOG_PATH").filter(|v| !v.is_empty())
        {
            settings.path = Some(path.into());
        }
        #[cfg(not(test))]
        if let Ok(url) = std::env::var("BOB_PILOT_MODEL_CATALOG_URL") {
            settings.url = url.trim().into();
        }
        settings
    }
}

fn local_path(root: &Path, settings: &Settings) -> PathBuf {
    match &settings.path {
        Some(p) => root.join(p),
        None => root.join("models.json"),
    }
}

const SEED_MARKER: &str = "_bob_pilot_seed";

// The marker detects edits, not authenticity. It grants no network or model permissions.
fn untouched_seed(value: &mut Value) -> bool {
    let Some(Value::String(expected)) = value.as_object_mut().and_then(|m| m.remove(SEED_MARKER)) else {
        return false;
    };
    expected == crate::state::short_hash_str(&value.to_string())
}

// Only an ordinary standalone HUD boot may materialize the public, editable template.
// Keep the user file intact even if a second writer wins the creation race.
#[cfg(any(windows, test))]
pub fn ensure_starter(root: &Path) -> std::io::Result<bool> {
    let settings = Settings::get(root);
    if settings.path.is_some() || !settings.url.is_empty() {
        return Ok(false);
    }
    let path = local_path(root, &settings);
    if path.try_exists()? {
        return Ok(false);
    }
    let mut value: Value = serde_json::from_str(BUNDLED)?;
    if forbidden(&value) {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    value[SEED_MARKER] = json!(crate::state::short_hash_str(&value.to_string()));
    fs::create_dir_all(root)?;
    let pending = root.join(format!(".models-{}-{}.tmp", std::process::id(), now()));
    let mut file = fs::File::create_new(&pending)?;
    let result = (|| {
        serde_json::to_writer_pretty(&mut file, &value)?;
        file.sync_all()?;
        drop(file);
        // Unlike rename(), a hard link cannot replace a pre-existing file.
        match fs::hard_link(&pending, &path) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(e),
        }
    })();
    let _ = fs::remove_file(pending);
    result
}

fn cached(root: &Path, url: &str) -> Option<(Catalog, bool)> {
    let path = root.join(CACHE);
    let mut v = read(&path)?;
    if v["source_url"] != url {
        return None;
    }
    let age = now()
        .checked_sub(v["fetched_at"].as_u64()?)
        .unwrap_or(u64::MAX);
    let mut cat = Catalog::parse(v["catalog"].take(), root, "cache")?;
    cat.fetched_at = v["fetched_at"].as_u64();
    Some((cat, age < TTL))
}

fn save_cache(root: &Path, url: &str, cat: &Catalog) -> std::io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fs::create_dir_all(root)?;
    let path = root.join(format!(
        ".catalog-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    let result = (|| {
        let bytes =
            serde_json::to_vec(&json!({"source_url":url,"fetched_at":now(),"catalog":cat}))?;
        if bytes.len() > MAX_BYTES {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        // No delete-before-rename fallback. A locked last-good file must survive.
        fs::rename(&path, root.join(CACHE))
    })();
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

pub fn passive(root: &Path) -> Arc<Catalog> {
    choose(root, Settings::get(root), false, None)
}
pub fn load(root: &Path) -> Arc<Catalog> {
    choose(root, Settings::get(root), false, Some(subscription::get))
}

pub fn for_model(root: &Path) -> Arc<Catalog> {
    choose(root, Settings::get(root), true, Some(subscription::get))
}

fn choose(root: &Path, settings: Settings, wait: bool, fetch: Option<Fetch>) -> Arc<Catalog> {
    personal::apply(root, select_catalog(root, settings, wait, fetch, false).0)
}

pub fn refresh_view(root: &Path) -> Value {
    let (cat, outcome) = select_catalog(
        root,
        Settings::get(root),
        true,
        Some(subscription::get),
        true,
    );
    let mut view = personal::apply(root, cat).view();
    view["refresh_status"] = json!(outcome);
    view
}

fn select_catalog(
    root: &Path,
    settings: Settings,
    wait: bool,
    fetch: Option<Fetch>,
    manual: bool,
) -> (Arc<Catalog>, &'static str) {
    let mut outcome = if settings.url.is_empty() {
        "disabled"
    } else {
        "failed"
    };
    let path = local_path(root, &settings);
    let raw = path.to_string_lossy();
    if raw.starts_with(r"\\") || raw.starts_with("//") {
        log(root, "network path rejected; use a local file or HTTPS");
    } else if path.exists() || settings.path.is_some() {
        let mut local = read(&path);
        // An explicit path always wins. The generated default is an editable
        // copy, not a permanent pin against future subscription or EXE updates.
        if settings.path.is_some() || !local.as_mut().is_some_and(untouched_seed) {
            outcome = "failed";
            if let Some(cat) = local.and_then(|v| Catalog::parse(v, root, "local")) {
                return (Arc::new(cat), "local");
            }
            log(root, "local catalog invalid or unavailable");
        }
    }
    let url = settings.url;
    if !url.is_empty() {
        if valid_url(&url)
            && (url.starts_with("https://")
                || crate::brain::parse_http_url(&url)
                    .is_ok_and(|p| p.host == "127.0.0.1" || p.host == "localhost"))
        {
            let cache = cached(root, &url);
            if !manual {
                if let Some((cat, true)) = cache {
                    return (Arc::new(cat), "cached");
                }
            }
            if root.join(CACHE).exists() && cache.is_none() {
                log(root, "invalid cache or different subscription")
            }
            if let Some(fetch) = fetch {
                if subscription::refresh(root, &url, wait, fetch, manual) {
                    outcome = "updated";
                }
                if wait {
                    if let Some((cat, _)) = cached(root, &url) {
                        return (Arc::new(cat), outcome);
                    }
                }
            }
            if let Some((cat, _)) = cache {
                return (Arc::new(cat), outcome);
            }
        } else {
            log(root, "invalid subscription URL")
        }
    }
    let mut cat = Catalog::builtin();
    Arc::make_mut(&mut cat).root = root.into();
    (cat, outcome)
}
