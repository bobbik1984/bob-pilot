//! Task-local handoff. No element values, coordinates queues or model requests are persisted.
use crate::safety::ActionGate;
#[cfg(windows)]
mod read_resume;
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    sync::{Arc, Mutex},
};

#[derive(Default, PartialEq, Eq, Debug, Clone, Copy)]
pub enum Mode {
    #[default]
    Running,
    Yield,
    Paused,
    Waiting,
    Stopped,
}
#[derive(Clone, Hash, Eq, PartialEq)]
pub enum Surface {
    Native(isize, u32),
    Web(u16, String),
}
#[derive(Default, Clone)]
pub struct Frame {
    #[cfg(windows)]
    pub controls: u64,
    pub fields: HashMap<String, u64>,
    pub focus: Option<String>,
    pub blocked: bool,
    pub sensitive: bool,
    pub login: bool,
    pub origin: u64,
    pub page: u64,
}
pub fn hash(v: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}
impl Surface {
    fn read(&self, gate: &ActionGate) -> Option<Frame> {
        match self {
            Self::Web(port, id) => crate::cdp::handoff_frame(*port, id, gate, false),
            Self::Native(h, p) => crate::uia_html::handoff_frame(*h, *p, gate),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum LoginChoice {
    #[default]
    Prompt,
    SignIn,
    Guest,
}

pub fn browser_process(process: &str) -> bool {
    let process = process.to_ascii_lowercase();
    matches!(process.trim_end_matches(".exe"),
        "msedge" | "chrome" | "firefox" | "brave" | "vivaldi" | "opera")
}

pub fn login_title(process: &str, title: &str) -> bool {
    if !browser_process(process) {
        return false;
    }
    let title = title.trim().to_ascii_lowercase();
    title.split(['|', '-', '—', '·']).map(str::trim)
        .any(|part| matches!(part, "登录" | "登陆" | "帐号登录" | "账号登录" | "扫码登录" | "用户登录" | "请先登录" | "sign in" | "log in" | "login")
            || part.starts_with("sign in to ") || part.starts_with("log in to "))
}

#[cfg(windows)]
#[derive(Clone)]
struct SheetScope {
    page: u64,
    addresses: Vec<String>,
    limited: bool,
}

#[cfg(windows)]
impl SheetScope {
    fn coverage(&self) -> Value {
        json!({"cells":self.addresses.len(),"limit":crate::win32_desktop::excel::MAX,
               "limited":self.limited,"strategy":"most_recent",
               "recheck_earlier_ranges":self.limited})
    }
}

#[derive(Default)]
struct State {
    login_choice: LoginChoice,
    watch_id: u64,
    mode: Mode,
    summary: Value,
    surface: Option<Surface>,
    anchor: Option<Frame>,
    capturing: bool,
    locks: HashMap<Surface, HashSet<String>>,
    checked: HashSet<Surface>,
    native_pages: HashMap<Surface, u64>,
    #[cfg(windows)]
    excel_scope: HashMap<Surface, SheetScope>,
    #[cfg(windows)]
    excel_resume: HashMap<Surface, HashMap<String, u64>>,
    verified: Vec<String>,
    business_origin: u64,
    no_submit: bool,
    private: bool,
    sent: HashSet<(Surface, String)>,
    override_once: bool,
    // A fresh focus request can yield before touching a minimized window.
    // Pin its identity, never its UIA fields or a queue of input events.
    pending_focus: Option<u64>,
    #[cfg(windows)]
    visit: read_resume::Visit,
    // Same task only. Opaque row hashes, never DOM handles, cookies, or a grant.
    web_review: Option<crate::cdp::ReviewCheckpoint>,
    last_write: Option<u64>,
    frozen: HashSet<u64>,
}
#[derive(Default)]
pub struct Session(Mutex<State>, #[cfg(windows)] pub(crate) crate::continuity::Lane);
thread_local! {static ACTIVE: RefCell<Option<Arc<Session>>> = const {RefCell::new(None)};}
pub fn install(task: Arc<Session>) {
    ACTIVE.with(|v| *v.borrow_mut() = Some(task));
}
pub fn current() -> Option<Arc<Session>> {
    ACTIVE.with(|v| v.borrow().clone())
}
pub fn blocked() -> Option<&'static str> {
    current().and_then(|t| t.blocked())
}
pub fn reject(status: &str) -> Value {
    crate::receipt::action(json!({"ok":false,"status":status}))
}
pub fn paused(status: &str) -> bool {
    matches!(
        status,
        "paused_user_busy"
            | "focus_lost"
            | "session_locked"
            | "human_takeover"
            | "WAITING_FOR_HUMAN"
            | "requires_human_confirm"
            | "denied_sensitive_input"
    )
}
pub fn background(name: &str) -> bool {
    name.starts_with("web_bg_")
        || name.starts_with("browser_")
        || name.starts_with("recipe_")
        || !matches!(
            name,
            "desktop_click"
                | "desktop_view_click"
                | "desktop_drag"
                | "desktop_type"
                | "desktop_hotkey"
                | "desktop_scroll"
                | "desktop_press_escape"
                | "desktop_batch"
                | "desktop_focus_window"
                | "sheet_read_tsv"
                | "sheet_fill_cells"
        )
}
pub fn interference(physical: bool, idle: u32, changed: bool, elapsed: u64, held: bool) -> Mode {
    if !physical {
        Mode::Running
    } else if changed {
        Mode::Paused
    } else if idle >= 1500 && !held {
        Mode::Running
    } else if elapsed >= 4000 {
        Mode::Paused
    } else {
        Mode::Yield
    }
}
#[derive(Default)]
pub struct Sentinel {
    countdown: Option<u32>,
    manual: bool,
}
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Notice {
    Quiet,
    Ready,
    Countdown,
    Resume,
}
impl Sentinel {
    pub fn tick(&mut self, clear: bool, idle: u32, now: u32, automatic: bool) -> Notice {
        if !clear || idle < 1500 || self.countdown.is_some_and(|t| idle < now.wrapping_sub(t)) {
            if self.countdown.take().is_some() {
                self.manual = true
            }
            return Notice::Quiet;
        }
        if !automatic || self.manual {
            return Notice::Ready;
        }
        let start = *self.countdown.get_or_insert(now);
        if now.wrapping_sub(start) >= 2000 {
            self.manual = true;
            Notice::Resume
        } else {
            Notice::Countdown
        }
    }
}
impl State {
    fn login(&self) -> Option<LoginChoice> {
        (self.mode == Mode::Waiting && self.anchor.as_ref().is_some_and(|f| f.login))
            .then_some(self.login_choice)
    }
    fn clear(&self, after: &Frame) -> bool {
        !after.blocked && (self.business_origin == 0 || self.business_origin == after.origin)
    }
    fn reconcile(&mut self, after: Frame, allow: bool) -> Result<Value, &'static str> {
        if !matches!(self.mode, Mode::Paused | Mode::Waiting) || self.capturing {
            return Err("paused_user_busy");
        }
        if self.anchor.is_none() && (after.blocked || after.sensitive || after.login) {
            // A newly visible protection prompt must not be mistaken for a
            // missing accessibility tree eligible for read-only recovery.
            return Err("WAITING_FOR_HUMAN");
        }
        let before = self.anchor.as_ref().ok_or("anchor_unavailable")?;
        if !self.clear(&after) {
            if after.login {
                self.mode = Mode::Waiting;
                self.private = true;
                if let Some(anchor) = &mut self.anchor { anchor.login = true; }
            }
            return Err("WAITING_FOR_HUMAN");
        }
        if let Some(s @ Surface::Native(..)) = &self.surface {
            if !before.sensitive && !before.blocked && before.page != after.page {
                return Err("target_changed");
            }
            if self
                .native_pages
                .get(s)
                .is_some_and(|page| *page != after.page)
            {
                return Err("target_changed");
            }
            #[cfg(windows)]
            if let Some(scope) = self.excel_scope.get(s) {
                if after.page != scope.page {return Err("target_changed")}
                self.excel_resume.insert(s.clone(), after.fields.clone());
            }
            self.native_pages.insert(s.clone(), after.page);
        }
        let human = self.mode == Mode::Waiting;
        let private = before.sensitive || self.private;
        self.no_submit |= human || after.page != before.page;
        let mut count = 0;
        if let Some(s) = self.surface.clone() {
            self.checked.insert(s.clone());
            let edits = self.locks.entry(s).or_default();
            for key in before.fields.keys().chain(after.fields.keys()) {
                if before.fields.get(key) != after.fields.get(key) {
                    edits.insert(key.clone());
                }
            }
            count = edits.len();
        }
        if let Some(id) = self.last_write.take() {
            self.frozen.insert(id);
        }
        self.mode = Mode::Running;
        self.login_choice = LoginChoice::Prompt;
        self.anchor = None;
        self.override_once = allow;
        if private {
            return Ok(json!({"human_step_completed":true}));
        }
        let report = json!({"human_step_completed":human,"HUMAN_EDITED":count,
                            "confirmed_steps":self.verified,"reobserve_before_writing":true,
                            "do_not_replay_submit":self.no_submit});
        #[cfg(windows)]
        if let Some(scope) = self.surface.as_ref().and_then(|s| self.excel_scope.get(s)) {
            let mut report = report;
            report["pause_scope"] = scope.coverage();
            return Ok(report);
        }
        Ok(report)
    }
}
impl Session {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn login(&self) -> Option<LoginChoice> {
        self.state().login()
    }
    pub fn choose_login(&self, choice: LoginChoice) -> bool {
        let mut st = self.state();
        if st.login().is_none() || choice == LoginChoice::Prompt {
            return false;
        }
        st.login_choice = choice;
        true
    }
    // An early resume may still be blocked. Retire the previous sentinel on retry.
    pub fn begin_watch(&self) -> u64 {
        let mut st = self.state();
        st.watch_id = st.watch_id.wrapping_add(1);
        st.watch_id
    }
    pub fn watching(&self, id: u64) -> bool {
        let st = self.state();
        st.mode == Mode::Waiting && st.watch_id == id
    }
    pub fn mode(&self) -> Mode {
        self.state().mode
    }
    pub fn blocked(&self) -> Option<&'static str> {
        match self.mode() {
            Mode::Paused => Some("paused_user_busy"),
            Mode::Waiting => Some("WAITING_FOR_HUMAN"),
            Mode::Stopped => Some("cancelled"),
            _ => None,
        }
    }
    pub(crate) fn review_checkpoint(&self) -> Option<crate::cdp::ReviewCheckpoint> {
        self.state().web_review.clone()
    }
    pub(crate) fn checkpoint_review(&self, progress: crate::cdp::ReviewCheckpoint) {
        let mut state=self.state();
        if state.mode!=Mode::Stopped {state.web_review=Some(progress)}
    }
    #[cfg(windows)]
    pub(crate) fn fresh_for_continuation(&self) -> bool {
        let st=self.state();
        st.surface.is_none() && st.last_write.is_none() && st.verified.is_empty()
            && st.checked.is_empty() && st.frozen.is_empty() && st.pending_focus.is_none()
    }
    #[cfg(windows)]
    pub(crate) fn shutdown(&self) {
        self.1.detach();
        self.stop();
    }
    pub fn stop(&self) {
        #[cfg(windows)]
        let _ = self.1.close();
        *self.state() = State {
            mode: Mode::Stopped,
            ..Default::default()
        };
    }
    #[cfg(windows)]
    pub(crate) fn focus_preflight(&self, target: u64, ready: bool) -> bool {
        let mut st = self.state();
        if st.mode != Mode::Running || st.pending_focus.is_some_and(|old| old != target) {
            return false;
        }
        if ready {
            st.pending_focus = None;
        } else if st.surface.is_none() && st.checked.is_empty() && st.last_write.is_some() {
            // Called only by the native idle gate, before any activation or shell
            // action. A later "not_executed" status alone is never sufficient.
            st.pending_focus = Some(target);
            st.last_write = None;
        }
        true
    }

    pub fn bind(&self, s: Surface) {
        let mut st = self.state();
        if st.mode != Mode::Running {
            return;
        }
        if st.surface.as_ref() != Some(&s) {
            st.business_origin = 0;
        }
        st.surface = Some(s);
    }
    pub fn watch(&self, s: Surface, f: &Frame) {
        self.bind(s);
        let mut st = self.state();
        if st.mode != Mode::Running {
            return;
        }
        if !f.blocked {
            st.business_origin = f.origin;
        } else {
            st.private = f.sensitive;
            st.mode = Mode::Waiting;
            st.anchor = Some(f.clone());
        }
    }
    pub fn wait_for_login(&self, hwnd: isize, pid: u32) -> Value {
        let surface = Surface::Native(hwnd, pid);
        if !self.allow_surface(&surface) { return reject("target_changed"); }
        self.watch(surface, &Frame {
            blocked: true, sensitive: true, login: true, ..Default::default()
        });
        reject("WAITING_FOR_HUMAN")
    }
    pub fn freeze(&self, waiting: bool) -> bool {
        let mut st = self.state();
        if st.mode != Mode::Running {
            return false;
        }
        st.mode = if waiting { Mode::Waiting } else { Mode::Paused };
        st.capturing = true;
        true
    }
    pub fn pause(&self, gate: &ActionGate, waiting: bool) {
        if self.freeze(waiting) {
            self.capture(gate)
        }
    }
    #[cfg(windows)]
    pub fn remember_sheet(&self, surface: &Surface, page: u64, addresses: &[String]) -> Result<Value, &'static str> {
        use crate::win32_desktop::excel::MAX;
        let mut st = self.state();
        if st.mode != Mode::Running { return Err("paused_user_busy"); }
        if addresses.is_empty() || addresses.len() > MAX { return Err("invalid_args"); }
        let scope = st.excel_scope.entry(surface.clone()).or_insert_with(|| SheetScope {
            page, addresses: Vec::new(), limited: false,
        });
        if scope.page != page { return Err("target_changed"); }
        // Both native callers supply unique, canonical addresses. Keep the
        // entire latest range. Eviction never grants a write or clears a lock.
        let touched: HashSet<_> = addresses.iter().collect();
        scope.addresses.retain(|a| !touched.contains(a));
        scope.addresses.extend_from_slice(addresses);
        if scope.addresses.len() > MAX {
            scope.limited = true;
            scope.addresses.drain(..scope.addresses.len() - MAX);
        }
        Ok(scope.coverage())
    }
    fn snapshot(&self, s: &Surface, gate: &ActionGate) -> Option<Frame> {
        #[cfg(windows)]
        if let Surface::Native(hwnd,pid) = s {
            let scope = self.state().excel_scope.get(s).cloned();
            if let Some(SheetScope { page, addresses, .. }) = scope {
                return crate::win32_desktop::excel::snapshot(*hwnd,*pid,gate,page,addresses);
            }
        }
        s.read(gate)
    }
    pub fn capture(&self, gate: &ActionGate) {
        let target = {
            let st = self.state();
            if !st.capturing {
                return;
            }
            st.surface.clone()
        };
        #[cfg(windows)]
        self.pin_visit(gate);
        let frame = match target {
            Some(s) => self.snapshot(&s, gate),
            None => Some(Frame::default()),
        };
        let mut st = self.state();
        if st.mode == Mode::Stopped {
            return;
        }
        if let Some(f) = &frame {
            if f.blocked {
                st.mode = Mode::Waiting;
            }
            st.private = f.sensitive;
        }
        st.anchor = frame;
        st.capturing = false;
    }
    pub fn ready(&self, gate: &ActionGate) -> bool {
        let target = self.state().surface.clone();
        if let Some(Surface::Native(h, _)) = target {
            if !crate::win32_desktop::get_window_info(Some(h)).is_some_and(|w| w.is_foreground) {
                return false;
            }
        }
        let frame = match target {
            Some(Surface::Web(port, id)) => crate::cdp::handoff_frame(port, &id, gate, true),
            Some(s) => self.snapshot(&s, gate),
            None => None,
        };
        let st = self.state();
        st.mode == Mode::Waiting
            && !st.capturing
            && st.anchor.as_ref().is_some_and(|a| a.blocked)
            && frame.is_some_and(|f| st.clear(&f))
    }
    pub fn resume(&self, gate: &ActionGate, allow: bool) -> Result<Value, &'static str> {
        let target = {
            let st = self.state();
            if st.capturing || st.mode == Mode::Stopped {
                return Err("paused_user_busy");
            }
            st.surface.clone()
        };
        let frame = match target {
            Some(s) => self.snapshot(&s, gate).ok_or("anchor_unavailable")?,
            None => Frame::default(),
        };
        self.state().reconcile(frame, allow)
    }
    #[cfg(windows)]
    pub fn sheet_known(&self, s: &Surface, name: &str) -> bool {
        self.state().excel_resume.get(s).is_some_and(|fields|fields.contains_key(name))
    }
    #[cfg(windows)]
    pub fn sheet_changed(&self, s:&Surface,name:&str,digest:u64)->bool {
        let mut st=self.state();
        if st.checked.contains(s) && st.excel_resume.get(s).and_then(|f|f.get(name))!=Some(&digest) {
            st.locks.entry(s.clone()).or_default().insert(name.to_owned());
            return true;
        }
        false
    }
    pub fn allow_surface(&self, s: &Surface) -> bool {
        let st = self.state();
        st.checked.is_empty() || st.checked.contains(s)
    }
    pub fn cell_replay(&self, s: &Surface, cells: &[(String, String)]) -> bool {
        let st = self.state();
        cells.iter().any(|(k, _)| {
            st.sent
                .contains(&(s.clone(), k.trim().to_ascii_uppercase()))
        })
    }
    pub fn cell_sent(&self, s: Surface, addr: &str) {
        self.state()
            .sent
            .insert((s, addr.trim().to_ascii_uppercase()));
    }
    pub fn checked(&self, s: &Surface) -> bool {
        self.state().checked.contains(s)
    }
    pub fn locked(&self, s: &Surface, key: &str) -> bool {
        let st = self.state();
        !st.override_once && st.locks.get(s).is_some_and(|set| set.contains(key))
    }
    pub fn no_submit(&self) -> bool {
        self.state().no_submit
    }
    pub fn web_target(&self) -> Option<(u16, String)> {
        let st = self.state();
        match &st.surface {
            Some(s @ Surface::Web(port, id)) if st.checked.contains(s) => Some((*port, id.clone())),
            _ => None,
        }
    }
    pub fn summary(&self) -> Value {
        let st = self.state();
        let mut v = st.summary.clone();
        if !v.is_object() {
            v = json!({})
        }
        v["mode"] = json!(format!("{:?}", st.mode));
        match st.mode {
            Mode::Paused => v["next"] = json!("reconcile_before_resume"),
            Mode::Waiting if st.login().is_some() => {
                v["next"] = json!("login_choice");
                v["login_choice"] = json!(match st.login_choice {
                    LoginChoice::Prompt => "pending",
                    LoginChoice::SignIn => "sign_in",
                    LoginChoice::Guest => "guest",
                });
            }
            Mode::Waiting => v["next"] = json!("human_step"),
            Mode::Stopped => v["next"] = json!("new_task"),
            _ => (),
        }
        v
    }
    pub fn cue(&self, lang: &str) -> String {
        let s = self.summary();
        let en = lang.starts_with("en");
        let step = s["page"]
            .as_u64()
            .map(|n| {
                if en {
                    format!("P{n} ")
                } else {
                    format!("第{n}屏 ")
                }
            })
            .unwrap_or_default();
        let count = s["verified"]
            .as_u64()
            .map(|n| {
                let total = s["planned"]
                    .as_u64()
                    .map(|n| format!("/{n}"))
                    .unwrap_or_default();
                if en {
                    format!("{n}{total} checked · ")
                } else {
                    format!("核实{n}{total} · ")
                }
            })
            .unwrap_or_default();
        let labels = match s["next"].as_str() {
            Some("login_choice") => ("等待登录选择或继续", "Login · waiting for you"),
            Some("human_step") => ("待接力，处理后继续", "Resolve, then resume"),
            Some("reconcile_before_resume") => ("已暂停 · 点小球重新核对", "Paused · Click to recheck"),
            Some("relocate") => ("范围不明，重新定位", "Relocate list"),
            Some("check_result_only") => ("结果未明，只复核", "Verify only"),
            Some("review_failure") => ("检查失败项", "Review errors"),
            Some("review_protected") => ("保留人工修改", "Edits protected"),
            Some("review_evidence") => ("检查结果", "Review result"),
            Some("read_next_page") => ("继续读取", "Read next"),
            _ => return String::new(),
        };
        format!("{step}{count}{}", if en { labels.1 } else { labels.0 })
    }
    pub fn note(&self, name: &str, res: &Value) {
        let name = name.strip_prefix("pilot_").unwrap_or(name);
        let mut st = self.state();
        if st.mode == Mode::Stopped {
            return;
        }
        if matches!(
            name,
            "desktop_type" | "desktop_batch" | "web_bg_type" | "sheet_fill_cells"
        ) {
            st.override_once = false;
        }
        if res["task_summary"].is_object() {
            st.summary = res["task_summary"].clone()
        } else if res["outcome_unknown"] == true || res["submission_verified"] == false {
            st.summary = json!({"next":"check_result_only","uncertain":1});
        }
        if res["execution_status"] == "confirmed" {
            st.verified.push(name.to_owned())
        }
    }
    pub fn before(&self, name: &str, args: &Value) -> Option<Value> {
        self.before_route(name, args, false)
    }
    // The public sheet reader may be backed by either COM or keyboard
    // navigation. Only the dispatcher, never caller-provided fields, selects it.
    pub(crate) fn before_clipboard_read(&self, args: &Value) -> Option<Value> {
        self.before_route("sheet_read_tsv", args, true)
    }
    fn before_route(&self, name: &str, args: &Value, clipboard: bool) -> Option<Value> {
        let name = name.strip_prefix("pilot_").unwrap_or(name);
        let track_write = name != "sheet_read_tsv" || clipboard;
        #[cfg(windows)]
        if let Some(pin) = self.read_pin() {
            if !pin.accepts(name, args) {
                return Some(reject("read_only_resume"));
            }
        }
        let write = !background(name)
            || matches!(
                name,
                "clipboard_stage_draft"
                    | "browser_open_url"
                    | "launch_clean_edge"
                    | "web_bg_click"
                    | "web_bg_type"
                    | "web_bg_open"
                    | "recipe_replay"
                    | "browser_open"
                    | "browser_act"
            );
        if matches!(self.mode(), Mode::Waiting | Mode::Paused)
            && (name.starts_with("desktop_") || name == "clipboard_read_text")
            && !write
        {
            return Some(reject("WAITING_FOR_HUMAN"));
        }
        // Daily browsers have no CDP connection. Stop before returning a login
        // window image or accessibility tree, or attempting a physical action.
        if self.mode() == Mode::Running && (matches!(name,
            "desktop_capture_screen" | "desktop_capture_window" | "desktop_inspect_html" | "desktop_zoom_crop")
            || !background(name) && name != "desktop_focus_window")
        {
            let hwnd = args["hwnd"].as_i64().map(|h| h as isize);
            if let Some(w) = crate::win32_desktop::get_window_info(hwnd) {
                if login_title(&w.process_name, &w.title) {
                    return Some(self.wait_for_login(w.hwnd, w.pid));
                }
            }
        }
        if !write {
            return None;
        }
        if let Some(reason) = self.blocked() {
            return Some(reject(reason));
        }
        let id = hash((name, args.to_string()));
        {
            let mut st = self.state();
            if !st.checked.is_empty()
                && (matches!(name, "browser_open" | "web_bg_open" | "browser_open_url")
                    || args["action"] == "goto")
            {
                return Some(reject("target_changed"));
            }
            if st.pending_focus.is_some()
                && (name != "desktop_focus_window" || args["restore_previous"] == true)
            {
                return Some(reject("target_changed"));
            }
            if track_write && st.frozen.contains(&id)
                && !matches!(
                    name,
                    "sheet_fill_cells" | "desktop_batch" | "desktop_type" | "web_bg_type"
                )
            {
                return Some(reject("replay_blocked"));
            }
            if track_write {
                #[cfg(windows)]
                st.visit.observe(name, args);
                st.last_write = Some(id);
            }
            if st.no_submit
                && (matches!(
                    name,
                    "desktop_click"
                        | "desktop_view_click"
                        | "desktop_hotkey"
                        | "desktop_batch"
                        | "desktop_drag"
                        | "recipe_replay"
                ) || args["press_enter"] == true)
            {
                return Some(reject("replay_blocked"));
            }
            if !st.checked.is_empty()
                && (name == "recipe_replay" || args["action"] == "recipe_replay")
            {
                return Some(reject("replay_blocked"));
            }
        }
        if !background(name) {
            let h = args["hwnd"].as_i64().map(|n| n as isize);
            if let Some(w) = crate::win32_desktop::get_window_info(h) {
                let surface = Surface::Native(w.hwnd, w.pid);
                {
                    let st = self.state();
                    if !st.checked.is_empty() && !st.checked.contains(&surface) {
                        return Some(reject("target_changed"));
                    }
                    if st.checked.contains(&surface) && name == "desktop_hotkey" {
                        return Some(reject("replay_blocked"));
                    }
                }
                // Navigation binds after the idle gate. Before then no destination
                // control has been touched and a minimized target may have no UIA.
                if name != "desktop_focus_window" || args["restore_previous"] == true {
                    self.bind(surface);
                }
                if crate::uia_html::modal(w.hwnd) || crate::uia_html::secret_hint(&w.title) {
                    return Some(reject("WAITING_FOR_HUMAN"));
                }
            }
        }
        None
    }
}
pub fn native_guard(hwnd: isize, gate: &ActionGate) -> Option<Value> {
    let t = current()?;
    let w = crate::win32_desktop::get_window_info(Some(hwnd))?;
    let s = Surface::Native(hwnd, w.pid);
    if !t.allow_surface(&s) {
        return Some(reject("target_changed"));
    }
    let Some(f) = s.read(gate) else {
        return t.checked(&s).then(|| reject("anchor_unavailable"));
    };
    field_guard(&t, &s, &f)
}

fn field_guard(t: &Session, s: &Surface, f: &Frame) -> Option<Value> {
    if f.blocked {
        return Some(reject("WAITING_FOR_HUMAN"));
    }
    if !t.checked(s) {
        return None;
    }
    if t.state()
        .native_pages
        .get(s)
        .is_some_and(|page| *page != f.page)
    {
        return Some(reject("target_changed"));
    }
    let Some(key) = &f.focus else {
        return Some(reject("anchor_unavailable"));
    };
    t.locked(s, key).then(|| reject("HUMAN_EDITED"))
}
pub fn batch_skip(v: &Value) -> bool {
    v["status"] == "HUMAN_EDITED" && v["execution_status"] == "not_executed"
}

pub fn skip_cells(
    t: &Session,
    s: &Surface,
    now: &Frame,
    cells: &[(String, String)],
) -> Result<Vec<(String, String)>, Value> {
    if now.blocked {
        return Err(reject("WAITING_FOR_HUMAN"));
    }
    if t.state()
        .native_pages
        .get(s)
        .is_some_and(|page| *page != now.page)
    {
        return Err(reject("target_changed"));
    }
    let mut filtered = Vec::new();
    for (addr, text) in cells {
        let key = addr.trim().to_ascii_uppercase();
        if !now.fields.contains_key(&key) {
            return Err(reject("anchor_unavailable"));
        }
        if t.state().sent.contains(&(s.clone(), key.clone())) {
            continue;
        }
        if !t.locked(s, &key) {
            filtered.push((addr.clone(), text.clone()));
        }
    }
    Ok(filtered)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(windows)]
    fn rc5f_sheet_reads_distinguish_native_and_physical_routes() {
        let task = Session::default();
        let td = tempfile::tempdir().unwrap();
        let gate = ActionGate::from_state_root(td.path());
        let read = "pilot_sheet_read_tsv";
        let args = json!({"hwnd":-1,"range":"A1:D4","channel":"excel_native"});
        assert!(task.before(read, &args).is_none());
        assert!(task.state().last_write.is_none());
        task.pause(&gate, false);
        assert!(task.before(read, &args).is_some());
        task.resume(&gate, false).unwrap();
        assert!(task.before(read, &args).is_none());
        // Caller-supplied channel must never exempt the clipboard route.
        assert!(task.before_clipboard_read(&args).is_none());
        assert!(task.before(read, &args).is_none());
        task.pause(&gate, false);
        task.resume(&gate, false).unwrap();
        assert!(task.before(read, &args).is_none());
        assert_eq!(task.before_clipboard_read(&args).unwrap()["status"], "replay_blocked");
        task.stop();
        assert!(task.before(read, &args).is_some());
    }

    #[test]
    #[cfg(windows)]
    fn rc5f_native_reads_preserve_prior_write_guard() {
        let task = Session::default();
        let td = tempfile::tempdir().unwrap();
        let gate = ActionGate::from_state_root(td.path());
        let click = json!({"selector":"button"});
        assert!(task.before("web_bg_click", &click).is_none());
        assert!(task.before("sheet_read_tsv", &json!({"hwnd":-1})).is_none());
        task.pause(&gate, false);
        task.resume(&gate, false).unwrap();
        assert_eq!(task.before("web_bg_click", &click).unwrap()["status"], "replay_blocked");
    }

    #[test]
    #[cfg(windows)]
    fn rc5f_recent_range_is_protected_after_scope_overflow() {
        let task = Session::default();
        let s = Surface::Native(3, 4);
        task.bind(s.clone());
        let first: Vec<_> = (1..=256).map(|i| format!("A{i}")).collect();
        let coverage = task.remember_sheet(&s, 8, &first).unwrap();
        assert_eq!(coverage["limited"], false);
        assert_eq!(task.remember_sheet(&s, 9, &first), Err("target_changed"));
        task.remember_sheet(&s, 8, &first[..1]).unwrap();
        let coverage = task.remember_sheet(&s, 8, &["B1".into()]).unwrap();
        assert_eq!(coverage["cells"], 256);
        assert_eq!(coverage["limited"], true);
        let mut before = field_frame(&[]);
        before.page = 8;
        for key in &task.state().excel_scope[&s].addresses {
            before.fields.insert(key.clone(), 1);
        }
        assert!(before.fields.contains_key("A1") && !before.fields.contains_key("A2"));
        let mut after = before.clone();
        after.fields.insert("B1".into(), 2);
        {
            let mut st = task.state();
            st.anchor = Some(before);
            st.mode = Mode::Paused;
            let report = st.reconcile(after, false).unwrap();
            assert_eq!(report["HUMAN_EDITED"], 1);
            assert_eq!(report["pause_scope"], coverage);
        }
        assert!(task.checked(&s) && task.sheet_known(&s, "B1"));
        task.remember_sheet(&s, 8, &first).unwrap();
        assert!(!task.sheet_known(&s, "A2"));
        assert!(task.state().locks[&s].contains("B1"));
    }

    fn field_frame(items: &[(&str, &str)]) -> Frame {
        Frame {
            fields: items
                .iter()
                .map(|(k, v)| (k.to_string(), hash(*v)))
                .collect(),
            ..Default::default()
        }
    }
    #[test]
    #[cfg(windows)]
    fn preflight_pause_can_resume_only_the_same_unstarted_visit() {
        let task = Session::default();
        let args = json!({"hwnd":0,"temporary":true});
        let name = "desktop_focus_window";
        assert!(task.before(name, &args).is_none());
        assert!(task.focus_preflight(17, false));
        task.note(name, &reject("paused_user_busy"));
        let td = tempfile::tempdir().unwrap();
        let gate = ActionGate::from_state_root(td.path());
        task.pause(&gate, false);
        assert!(!task.focus_preflight(17, true));
        assert!(task.resume(&gate, false).is_ok());
        assert_eq!(task.before("desktop_click",&args).unwrap()["status"], "target_changed");
        assert!(task.before(name,&args).is_none());
        assert!(!task.focus_preflight(18,true));
        assert!(task.focus_preflight(17,true));
        // Even a pause-shaped result after dispatch cannot clear the replay lock.
        task.note(name, &reject("paused_user_busy"));
        task.pause(&gate, false);
        assert!(task.resume(&gate, false).is_ok());
        assert_eq!(task.before(name,&args).unwrap()["status"],"replay_blocked");
        task.stop();
        assert!(!task.focus_preflight(17,true));
    }
    #[cfg(windows)]
    #[test]
    fn focus_yield_keeps_existing_business_anchor_and_locks() {
        let task = Session::default();
        task.bind(Surface::Native(1,2));
        task.state().last_write = Some(3);
        assert!(task.focus_preflight(9,false));
        assert_eq!(task.state().last_write,Some(3));
        assert!(task.state().pending_focus.is_none());
        assert!(task.state().surface == Some(Surface::Native(1,2)));
    }
    #[test]
    fn login_is_local_manual_and_rechecked() {
        assert!(login_title("chrome.exe", "登录 - Example"));
        assert!(login_title("msedge.exe", "Sign in to Example"));
        assert!(!login_title("notepad.exe", "登录"));
        assert!(!login_title("msedge.exe", "如何登录网站 - 文档"));
        for choice in [LoginChoice::Guest, LoginChoice::SignIn] {
            let t = Session::default();
            let site = Surface::Web(9222, "original".into());
            let blocked = Frame { login:true, sensitive:true, blocked:true, ..Default::default() };
            assert!(!t.choose_login(choice));
            t.watch(site.clone(), &Frame{ origin: 7, ..Default::default() });
            t.watch(site, &blocked);
            assert_eq!(t.login(), Some(LoginChoice::Prompt));
            assert!(t.choose_login(choice));
            assert_eq!(t.mode(), Mode::Waiting);
            let first=t.begin_watch();
            let second=t.begin_watch();
            assert!(!t.watching(first) && t.watching(second));
            assert_eq!(t.state().reconcile(blocked, false), Err("WAITING_FOR_HUMAN"));
            assert_eq!(t.state().reconcile(Frame{origin:9,..Default::default()},false), Err("WAITING_FOR_HUMAN"));
            assert_eq!(t.login(), Some(choice));
            assert_eq!(t.state().reconcile(Frame{origin:7,..Default::default()},false), Ok(json!({"human_step_completed":true})));
            assert!(t.no_submit() && t.login().is_none() && !t.watching(second));
            t.stop();
            assert!(!t.choose_login(choice));
        }
    }
    #[test]
    fn channel_isolation_and_yield() {
        for name in [
            "web_bg_type",
            "browser_act",
            "desktop_capture_window",
            "desktop_list_windows",
            "inference",
            "api",
            "desktop_inspect",
        ] {
            for i in 0..100 {
                assert_eq!(
                    interference(!background(name), 0, true, 5000 + i, true),
                    Mode::Running
                );
            }
        }
        assert_eq!(interference(true, 10, false, 0, false), Mode::Yield);
        assert_eq!(interference(true, 1500, false, 1560, false), Mode::Running);
        assert_eq!(interference(true, 1800, false, 1850, true), Mode::Yield);
        assert_eq!(interference(true, 0, false, 4001, false), Mode::Paused);
        assert_eq!(interference(true, 5, true, 60, false), Mode::Paused);
    }
    #[test]
    fn stop_never_restarts() {
        let task = Session::default();
        task.pause(&ActionGate::new(), false);
        assert_eq!(task.mode(), Mode::Paused);
        assert!(!task.freeze(false));
        assert_eq!(
            task.before("desktop_type", &json!({})).unwrap()["execution_status"],
            "not_executed"
        );
        task.stop();
        assert!(task.resume(&ActionGate::new(), true).is_err());
        task.watch(Surface::Native(2, 3), &Frame::default());
        assert_eq!(task.mode(), Mode::Stopped);
        assert_eq!(task.blocked(), Some("cancelled"));
    }
    #[test]
    fn two_manual_cells_survive_two_resumes() {
        let task = Session::default();
        let surface = Surface::Native(10, 11);
        let before = field_frame(&[("A1", "a"), ("B1", ""), ("C1", "")]);
        let after = field_frame(&[("A1", "new"), ("B1", "manual"), ("C1", "")]);
        let cells = vec![
            ("a1".into(), "x".into()),
            ("B1".into(), "y".into()),
            ("C1".into(), "z".into()),
        ];
        let mut st = task.state();
        st.surface = Some(surface.clone());
        st.mode = Mode::Paused;
        st.anchor = Some(before);
        assert_eq!(
            st.reconcile(after.clone(), false).unwrap()["HUMAN_EDITED"],
            2
        );
        drop(st);
        assert_eq!(
            skip_cells(&task, &surface, &after, &cells).unwrap(),
            cells[2..]
        );
        assert!(skip_cells(&task, &surface, &Frame::default(), &cells).is_err());
        for allow in [false, true, false] {
            let mut st = task.state();
            st.mode = Mode::Paused;
            st.anchor = Some(after.clone());
            st.reconcile(after.clone(), allow).unwrap();
            drop(st);
            assert_eq!(task.locked(&surface, "B1"), !allow);
        }
    }
    #[test]
    fn private_popup_and_submit_do_not_replay() {
        let task = Session::default();
        let surface = Surface::Web(9000, "tab".into());
        task.watch(
            surface.clone(),
            &Frame {
                origin: 5,
                page: 1,
                ..Default::default()
            },
        );
        task.before("web_bg_click", &json!({"element_id":"b1"}));
        task.watch(
            surface.clone(),
            &Frame {
                origin: 9,
                blocked: true,
                sensitive: true,
                ..Default::default()
            },
        );
        assert_eq!(task.mode(), Mode::Waiting);
        assert!(task
            .state()
            .reconcile(
                Frame {
                    origin: 9,
                    ..Default::default()
                },
                false
            )
            .is_err());
        let mut after = field_frame(&[("new", "fixture")]);
        after.origin = 5;
        after.page = 2;
        assert_eq!(
            task.state().reconcile(after, false).unwrap(),
            json!({"human_step_completed":true})
        );
        assert!(task.locked(&surface, "new"));
        assert!(!task.allow_surface(&Surface::Web(9000, "other".into())));
        assert!(task.no_submit());
        assert_eq!(
            task.before("web_bg_click", &json!({"element_id":"b1"}))
                .unwrap()["status"],
            "replay_blocked"
        );
        assert_eq!(
            task.before("desktop_batch", &json!({})).unwrap()["execution_status"],
            "not_executed"
        );
    }
    #[test]
    fn wake_is_opt_in_and_motion_disarms_it() {
        let mut s = Sentinel::default();
        assert_eq!(s.tick(false, 5000, 5000, true), Notice::Quiet);
        assert_eq!(s.tick(true, 1499, 5100, true), Notice::Quiet);
        assert_eq!(s.tick(true, 1500, 5200, false), Notice::Ready);
        assert_eq!(s.tick(true, 1500, 5200, true), Notice::Countdown);
        assert_eq!(s.tick(true, 10, 7200, true), Notice::Quiet);
        assert_eq!(s.tick(true, 2000, 9200, true), Notice::Ready);
        let mut s = Sentinel::default();
        assert_eq!(s.tick(true, 1600, 0, true), Notice::Countdown);
        assert_eq!(s.tick(true, 3599, 1999, true), Notice::Countdown);
        assert_eq!(s.tick(true, 3600, 2000, true), Notice::Resume);
    }
}

#[test]
fn capture_must_finish_before_resume() {
    let task = Session::default();
    let gate = ActionGate::new();
    assert!(task.freeze(false));
    assert!(task.resume(&gate, false).is_err());
    task.capture(&gate);
    assert!(task.resume(&gate, false).is_ok());
    assert_eq!(task.mode(), Mode::Running);
    task.stop();
    task.capture(&gate);
    assert_eq!(task.mode(), Mode::Stopped);
}

#[test]
fn batch_and_single_writes_share_protection() {
    let surface = Surface::Native(9, 10);
    let task = Session::default();
    let mut st = task.state();
    st.mode = Mode::Paused;
    st.surface = Some(surface.clone());
    st.anchor = Some(Frame {
        fields: HashMap::from([("edit".into(), hash("before"))]),
        ..Default::default()
    });
    let mut after = Frame {
        fields: HashMap::from([("edit".into(), hash("after")), ("new".into(), hash("a"))]),
        ..Default::default()
    };
    st.reconcile(after.clone(), false).unwrap();
    drop(st);
    for key in ["edit", "new"] {
        after.focus = Some(key.into());
        let v = field_guard(&task, &surface, &after).unwrap();
        assert_eq!(v["status"], "HUMAN_EDITED");
        assert!(batch_skip(&v));
    }
    after.focus = None;
    assert!(!batch_skip(&field_guard(&task, &surface, &after).unwrap()));
    after.blocked = true;
    assert_eq!(
        field_guard(&task, &surface, &after).unwrap()["status"],
        "WAITING_FOR_HUMAN"
    );
    assert_eq!(
        crate::receipt::finish(
            "desktop_batch",
            json!({"ok":true,"status":"HUMAN_EDITED","completed_steps":0})
        )["execution_status"],
        "not_executed"
    );
}

#[test]
fn status_is_local_and_stop_forgets_counts() {
    let t = Session::default();
    t.note(
        "pilot_browser_snapshot",
        &json!({"task_summary":{"page":3,"verified":9,"next":"read_next_page"}}),
    );
    assert!(t.cue("en").contains("9 checked"));
    assert!(!t.cue("en").contains("/"));
    t.freeze(false);
    assert_eq!(t.summary()["next"], "reconcile_before_resume");
    t.stop();
    assert!(t.summary()["verified"].is_null());
}

#[test]
fn office_resume_preserves_manual_cells_and_page() {
    let t = Session::default();
    let s = Surface::Native(10, 11);
    let cells = (1..=36)
        .map(|n| (format!("A{n}"), n.to_string()))
        .collect::<Vec<_>>();
    let mut before = Frame {
        page: 41,
        ..Default::default()
    };
    for (k, _) in &cells {
        before.fields.insert(k.clone(), hash(""));
    }
    for (k, _) in &cells[..12] {
        t.cell_sent(s.clone(), k);
    }
    let mut after = before.clone();
    for k in ["A14", "A23"] {
        after.fields.insert(k.into(), hash("manual"));
    }
    let mut st = t.state();
    st.mode = Mode::Paused;
    st.anchor = Some(before);
    st.surface = Some(s.clone());
    after.page = 42;
    assert_eq!(
        st.reconcile(after.clone(), false).unwrap_err(),
        "target_changed"
    );
    after.page = 41;
    assert_eq!(
        st.reconcile(after.clone(), false).unwrap()["HUMAN_EDITED"],
        2
    );
    drop(st);
    let rest = skip_cells(&t, &s, &after, &cells).unwrap();
    assert_eq!(rest.len(), 22);
    assert!(rest.iter().all(|(k, _)| k != "A14" && k != "A23"));
    assert!(!t.cell_replay(&s, &rest));
    assert!(t.cell_replay(&s, &cells));
    after.page = 42;
    assert!(skip_cells(&t, &s, &after, &rest).is_err());
}
