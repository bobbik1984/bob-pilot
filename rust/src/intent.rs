//! Local preference retrieval. No free text, tool arguments or permissions in the store.
use crate::{consent::Turn, state::now_unix_secs};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::{Read, Write},
    path::Path,
};

const LIMIT: usize = 256 * 1024;
const MAX: usize = 500;
const DAY: u64 = 86400;
const SCENES: &[(&str, &[&str])] = &[
    (
        "web",
        &[
            "搜",
            "查一下",
            "查查",
            "搜搜",
            "检索",
            "找资料",
            "查资料",
            "查证",
            "查一查",
            "谷歌",
            "上网",
            "网上",
            "调研",
            "了解一下",
            "google",
            "bing",
            "search",
            "look up",
            "research",
        ],
    ),
    (
        "sheet",
        &[
            "表格",
            "工作簿",
            "单元格",
            "excel",
            "spreadsheet",
            "worksheet",
        ],
    ),
    (
        "summary",
        &[
            "总结",
            "摘要",
            "归纳",
            "整理要点",
            "简报",
            "summary",
            "summarize",
        ],
    ),
    (
        "read",
        &[
            "看一下",
            "看看",
            "读一下",
            "读一读",
            "查看",
            "读取",
            "浏览",
            "read",
            "inspect",
        ],
    ),
    (
        "files",
        &[
            "找文件",
            "查找文件",
            "文件夹",
            "目录",
            "find file",
            "folder",
        ],
    ),
];
const CHAT: &[&str] = &[
    "微信", "聊天", "会话", "消息", "对话", "wechat", "chat", "message",
];
const SLOTS: &[(&str, &[&str])] = &[
    ("browser", &["daily"]),
    ("tabs", &["one"]),
    ("focus", &["return", "stay"]),
    ("answer", &["brief", "detail", "sources"]),
    ("sheet_app", &["excel", "wps"]),
    ("read_style", &["summarize", "literal"]),
];
fn allowed(scene: &str, key: &str, v: &str) -> bool {
    let scope = match key {
        "browser" | "tabs" | "focus" => matches!(scene, "web" | "chat_web"),
        "sheet_app" => scene == "sheet",
        "read_style" => scene == "read",
        "answer" => true,
        _ => false,
    };
    scope
        && SLOTS
            .iter()
            .any(|(k, options)| *k == key && options.contains(&v))
}
fn any(s: &str, c: &[&str]) -> bool {
    c.iter().any(|w| s.contains(w))
}
fn valid_cue(s: &str) -> bool {
    CHAT.contains(&s) || SCENES.iter().any(|(_, words)| words.contains(&s))
}
fn scene_known(s: &str) -> bool {
    s == "chat_web" || SCENES.iter().any(|(id, _)| *id == s)
}
fn cues(s: &str) -> Vec<String> {
    SCENES
        .iter()
        .flat_map(|(_, words)| words.iter())
        .chain(CHAT)
        .filter(|w| s.contains(**w))
        .take(12)
        .map(|w| w.to_string())
        .collect()
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    scene: String,
    key: String,
    value: String,
    cues: Vec<String>,
    // Only for explicitly named shortcuts. Keep local matching features out of prompts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    alias: Vec<u64>,
    source: String,
    count: u16,
    updated: u64,
    pinned: bool,
    enabled: bool,
}
impl Entry {
    fn valid(&self) -> bool {
        scene_known(&self.scene)
            && allowed(&self.scene, &self.key, &self.value)
            && self.cues.len() <= 12
            && self.alias.len() <= 15
            && self.cues.iter().all(|w| valid_cue(w))
            && matches!(self.source.as_str(), "explicit" | "candidate" | "manual")
            && self.count > 0
    }
    fn expired(&self, now: u64) -> bool {
        !self.pinned && self.source == "candidate" && now.saturating_sub(self.updated) > 90 * DAY
    }
    fn confirmed(&self) -> bool {
        self.pinned || self.source != "candidate"
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Store {
    version: u8,
    learning: bool,
    entries: Vec<Entry>,
}
impl Default for Store {
    fn default() -> Self {
        Self {
            version: 1,
            learning: true,
            entries: vec![],
        }
    }
}
fn now() -> u64 {
    now_unix_secs() as u64
}
fn load(root: &Path) -> Result<Store, ()> {
    let path = root.join("memory/intents.json");
    let f = match fs::File::open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Store::default()),
        Ok(f) => f,
        _ => return Err(()),
    };
    let mut b = Vec::new();
    f.take((LIMIT + 1) as u64)
        .read_to_end(&mut b)
        .map_err(|_| ())?;
    if b.len() > LIMIT {
        return Err(());
    }
    let mut s: Store = serde_json::from_slice(&b).map_err(|_| ())?;
    let mut seen = HashSet::new();
    if s.version != 1
        || s.entries.len() > MAX
        || !s
            .entries
            .iter()
            .all(|e| e.valid() && seen.insert((&e.scene, &e.key)))
    {
        return Err(());
    }
    let ts = now();
    s.entries.retain(|e| !e.expired(ts));
    Ok(s)
}
fn update(root: &Path, edit: impl FnOnce(&mut Store) -> Result<(), ()>) -> Result<(), ()> {
    let dir = root.join("memory");
    fs::create_dir_all(&dir).map_err(|_| ())?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("intents.lock"))
        .map_err(|_| ())?;
    lock.try_lock().map_err(|_| ())?;
    let mut store = load(root)?;
    edit(&mut store)?;
    let bytes = serde_json::to_vec(&store).map_err(|_| ())?;
    if bytes.len() > LIMIT || store.entries.len() > MAX {
        return Err(());
    }
    let tmp = dir.join("intents.json.tmp");
    let mut file = fs::File::create(&tmp).map_err(|_| ())?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| ())?;
    drop(file);
    fs::rename(tmp, dir.join("intents.json")).map_err(|_| ())
}
pub fn settings(root: &Path) -> Value {
    load(root)
        .map(|s| json!(s))
        .unwrap_or_else(|_| json!({"invalid":true}))
}
pub fn manage(root: &Path, args: &Value) -> Value {
    let result = update(root, |s| {
        let op = args["op"].as_str().ok_or(())?;
        if op == "learning" {
            s.learning = args["enabled"].as_bool().ok_or(())?;
            return Ok(());
        }
        let idx = s
            .entries
            .iter()
            .position(|e| args["scene"] == e.scene && args["key"] == e.key)
            .ok_or(())?;
        let e = &mut s.entries[idx];
        match op {
            "delete" => {
                s.entries.remove(idx);
            }
            "pin" => {
                e.pinned = args["pinned"].as_bool().ok_or(())?;
            }
            "enable" => e.enabled = args["enabled"].as_bool().ok_or(())?,
            "edit" => {
                let val = args["value"].as_str().ok_or(())?;
                if !allowed(&e.scene, &e.key, val) {
                    return Err(());
                }
                e.value = val.into();
                e.source = "manual".into();
                e.updated = now();
                e.count = 1;
            }
            _ => return Err(()),
        }
        Ok(())
    });
    json!({"ok":result.is_ok(),"memory":settings(root)})
}

// Chinese bigrams and Latin words, plus a scene token for synonymous actions.
fn terms(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<_> = s.chars().collect();
    for p in chars.windows(2) {
        if p.iter().all(|c| ('\u{3400}'..='\u{9fff}').contains(c)) {
            out.push(p.iter().collect())
        }
    }
    out.extend(
        s.split(|c: char| !c.is_ascii_alphabetic())
            .filter(|x| x.len() > 1)
            .map(str::to_owned),
    );
    out
}
fn context(text: &str) -> Vec<&'static str> {
    let mut scenes: Vec<_> = SCENES
        .iter()
        .filter(|(_, words)| any(text, words))
        .map(|(k, _)| *k)
        .collect();
    if any(
        text,
        &[
            "搜本地",
            "搜索本地",
            "搜文件",
            "搜索文件",
            "文件夹",
            "在微信里搜",
            "微信内搜",
            "搜索聊天记录",
            "search my files",
            "search local",
            "search in chat",
            "google sheets",
        ],
    ) && !any(
        text,
        &[
            "网上",
            "上网",
            "谷歌",
            "google 搜",
            "google search",
            "internet",
        ],
    ) {
        scenes.retain(|s| *s != "web");
    }
    if scenes.contains(&"web") && any(text, CHAT) {
        scenes.insert(0, "chat_web");
    }
    scenes
}
// Only a short phrase explicitly quoted after "when I say" may teach a
// custom cue. Do not mine arbitrary messages, search terms or browser text.
fn alias(user: &str) -> Vec<u64> {
    let t = user.to_lowercase();
    for (prefix, end) in [
        ("我说「", '」'),
        ("我说“", '”'),
        ("我说\"", '"'),
        ("when i say \"", '"'),
    ] {
        if let Some((phrase, _)) = t.split_once(prefix).and_then(|(_, s)| s.split_once(end)) {
            if (3..=16).contains(&phrase.chars().count())
                && phrase.chars().all(|ch| ch.is_alphabetic() || ch == ' ')
            {
                return terms(phrase).into_iter().map(crate::hitl::hash).collect();
            }
        }
    }
    vec![]
}
fn rank(s: &Store, text: &str) -> Vec<Entry> {
    let t: String = text.chars().take(1024).collect::<String>().to_lowercase();
    let scenes = context(&t);
    let query: HashSet<_> = terms(&t)
        .into_iter()
        .chain(scenes.iter().map(|w| w.to_string()))
        .collect();
    let features: HashSet<_> = query.iter().map(crate::hitl::hash).collect();
    let mut df: HashMap<String, usize> = HashMap::new();
    let mut total = 0;
    let docs: Vec<_> = s
        .entries
        .iter()
        .filter(|e| e.enabled && (e.confirmed() || e.count >= 2))
        .map(|e| {
            let mut tf = HashMap::new();
            let mut words = terms(&e.cues.join(" "));
            words.push(e.scene.clone());
            for word in &words {
                *tf.entry(word.clone()).or_insert(0usize) += 1
            }
            for word in tf.keys() {
                *df.entry(word.clone()).or_default() += 1
            }
            total += words.len();
            (e, tf, words.len())
        })
        .collect();
    let n = docs.len() as f64;
    let avg = total as f64 / n.max(1.);
    let ts = now();
    let mut hits = Vec::new();
    for (e, tf, len) in docs {
        let matched = e.alias.iter().filter(|h| features.contains(*h)).count();
        let similar = matched >= 2
            && matched * 4 >= e.alias.len() * 3
            && (e.scene != "chat_web" || any(&t, CHAT));
        if !scenes.contains(&e.scene.as_str()) && !similar {
            continue;
        }
        let mut score = if similar { 2.0 } else { 0. };
        for (word, freq) in tf {
            if !query.contains(&word) {
                continue;
            }
            let d = df[&word] as f64;
            let f = freq as f64;
            score += (1. + (n - d + 0.5) / (d + 0.5)).ln() * f * 2.2
                / (f + 1.2 * (0.25 + 0.75 * len as f64 / avg));
        }
        let age = ts.saturating_sub(e.updated) as f64 / DAY as f64;
        score = (1. + score) / (1. + age / 90.) + f64::from(e.count.min(6)) * 0.1;
        hits.push(((e.pinned, e.confirmed(), e.scene == "chat_web"), score, e));
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)));
    let mut keys = HashSet::new();
    hits.into_iter()
        .filter(|(_, _, e)| keys.insert(&e.key))
        .take(3)
        .map(|(_, _, e)| e.clone())
        .collect()
}
fn projection(entries: &[Entry]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|e| {
                json!([
                    e.scene,
                    e.key,
                    e.value,
                    if e.confirmed() {
                        "confirmed"
                    } else {
                        "suggestion"
                    }
                ])
            })
            .collect(),
    )
}
pub fn lookup(root: &Path, text: &str) -> Value {
    Context::prepare(root, text, &mut Turn::new(text)).hints
}

pub const INSTRUCTION:&str="Extract ONLY the user's persistent operating preferences. Respond with one JSON object, no markdown: {\"scene\":\"chat_web\",\"preferences\":{\"browser\":\"daily\",\"tabs\":\"one\",\"focus\":\"return\"},\"cues\":[\"微信\",\"查查\"]}. Use chat_web for chat-message web searches, web for general searches, sheet, read, files, summary otherwise. Include ONLY explicitly stated preferences. Allowed web/chat_web browser=daily, tabs=one, focus=return|stay; all scenes answer=brief|detail|sources; sheet sheet_app=excel|wps; read read_style=summarize|literal. cues: a few short generic equivalent action verbs only. Never copy names, queries or contents. Return {} if uncertain or unsafe. Do not perform any actions.";
pub fn lesson(text: &str) -> bool {
    let t = text.trim().to_lowercase();
    [
        "记住：",
        "记住:",
        "请记住",
        "记一下我的习惯",
        "以后每次",
        "以后凡是",
        "以后遇到",
        "今后每次",
        "from now on",
        "纠正：",
        "remember:",
        "remember that ",
        "my preference:",
    ]
    .iter()
    .any(|x| t.starts_with(x))
        && !any(&t, &["仅这次", "这次只", "这一次", "just this time"])
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    scene: String,
    preferences: BTreeMap<String, String>,
    #[serde(default)]
    cues: Vec<String>,
}
fn save(
    root: &Path,
    scene: &str,
    values: BTreeMap<String, String>,
    words: Vec<String>,
    explicit: bool,
    alias: Vec<u64>,
) -> Result<usize, ()> {
    if values.is_empty() || !scene_known(scene) || values.iter().any(|(k, v)| !allowed(scene, k, v))
    {
        return Err(());
    }
    let mut count = 0;
    update(root, |s| {
        if !s.learning {
            return Err(());
        }
        for (key, value) in values {
            let old = s
                .entries
                .iter_mut()
                .find(|e| e.scene == scene && e.key == key);
            let mut n = 1;
            if let Some(e) = old.as_ref() {
                if !e.enabled || e.pinned || e.source == "manual" || (!explicit && e.confirmed()) {
                    continue;
                }
                if e.value == value {
                    n = e.count.saturating_add(1)
                }
            }
            let item = Entry {
                scene: scene.into(),
                key,
                value,
                cues: words.clone(),
                alias: if alias.is_empty() {
                    old.as_ref().map(|e| e.alias.clone()).unwrap_or_default()
                } else {
                    alias.clone()
                },
                count: n,
                updated: now(),
                enabled: true,
                source: if explicit { "explicit" } else { "candidate" }.into(),
                ..Default::default()
            };
            if let Some(e) = old {
                *e = item
            } else {
                s.entries.push(item)
            }
            count += 1;
        }
        if count == 0 {
            return Err(());
        }
        Ok(())
    })?;
    Ok(count)
}
pub fn teach(root: &Path, user: &str, answer: &str) -> Result<usize, ()> {
    if !lesson(user) || answer.len() > 2048 {
        return Err(());
    }
    let raw = answer
        .trim()
        .trim_start_matches("```json")
        .trim_end_matches("```")
        .trim();
    let plan: Plan = serde_json::from_str(raw).map_err(|_| ())?;
    let mut words = cues(&user.to_lowercase());
    for w in plan.cues {
        if words.len() < 12 && valid_cue(&w) && !words.contains(&w) {
            words.push(w)
        }
    }
    save(
        root,
        &plan.scene,
        plan.preferences,
        words,
        true,
        alias(user),
    )
}

pub struct Context {
    pub lesson: bool,
    pub hints: Value,
    scene: String,
    requested: BTreeMap<String, String>,
    words: Vec<String>,
    pub applied: Vec<String>,
}
impl Context {
    pub fn prepare(root: &Path, user: &str, turn: &mut Turn) -> Self {
        // A quoted test phrase or UI label is not a request to apply a learned default.
        let t = crate::consent::instruction_text(&user.to_lowercase());
        let lesson = lesson(user);
        let scenes = context(&t);
        let scene = scenes.first().copied().unwrap_or("");
        let mut requested = BTreeMap::new();
        let mut applied = vec![];
        let mut hits = if lesson
            || turn.teaching
            || any(&t, &["忽略习惯", "不用我的习惯", "ignore preferences"])
        {
            vec![]
        } else {
            rank(&load(root).unwrap_or_default(), &t)
        };
        let background = any(
            &t,
            &[
                "后台",
                "独立工作",
                "工作浏览器",
                "background",
                "cdp",
                "不要打开",
                "请别打开",
                "不要搜索",
                "不用搜索",
            ],
        );
        let background = background || t.replace("分别打开", "").contains("别打开");
        let multi = any(
            &t,
            &[
                "多个",
                "两个",
                "三个",
                "分别打开",
                "多开",
                "每个",
                "two tabs",
                "separate tabs",
                "multiple tabs",
            ],
        );
        let explicit_stay = turn.stay;
        let explicit_return = turn.return_requested;
        let explicit_daily = any(
            &t,
            &[
                "日常",
                "默认浏览器",
                "常用浏览器",
                "default browser",
                "usual browser",
            ],
        );
        if turn.single_tab && !multi {
            requested.insert("tabs".into(), "one".into());
        }
        if explicit_return {
            requested.insert("focus".into(), "return".into());
        }
        if explicit_stay {
            requested.insert("focus".into(), "stay".into());
        }
        if explicit_daily && !background {
            requested.insert("browser".into(), "daily".into());
        }
        if any(&t, &["这次", "本次", "仅此", "this time", "for now"]) {
            requested.clear();
        }
        hits.retain(|e| match e.key.as_str() {
            "focus" => !background && !explicit_stay && !explicit_return && !turn.open_only,
            "browser" => !background && !explicit_daily,
            "tabs" => !multi && !background && !turn.single_tab,
            "sheet_app" => !any(&t, &["excel", "wps"]),
            "answer" => !any(&t, &["简短", "详细", "来源", "brief", "detail", "sources"]),
            "read_style" => !any(&t, &["照原文", "逐字", "只要摘要", "verbatim"]),
            _ => true,
        });
        for e in &hits {
            if !e.confirmed() {
                continue;
            }
            match e.key.as_str() {
                "focus" => {
                    turn.return_requested = e.value == "return";
                    turn.stay = e.value == "stay";
                }
                "browser" => turn.prefer_default_browser = true,
                "tabs" => turn.single_tab = true,
                _ => continue,
            }
            applied.push(e.key.clone());
        }
        Self {
            lesson,
            hints: projection(&hits),
            scene: scene.into(),
            words: cues(&t),
            requested,
            applied,
        }
    }
    pub fn reinforce(&self, root: &Path, turn: &Turn) {
        if turn.search_dispatched
            && !self.requested.is_empty()
            && matches!(self.scene.as_str(), "web" | "chat_web")
        {
            let _ = save(
                root,
                &self.scene,
                self.requested.clone(),
                self.words.clone(),
                false,
                Vec::new(),
            );
        }
    }
}
#[cfg(test)]
mod tests;
