//! Deterministic safety constitution: KillSwitch, DesktopWriterLock, ActionGate & mode checks.

use crate::state::{atomic_write_json, load_prefs, now_unix_secs};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone)]
pub struct KillSwitch {
    state_path: PathBuf,
    teaching: bool,
    pub(crate) review_file: Option<PathBuf>,
}

impl KillSwitch {
    pub fn new(state_root: &Path) -> Self {
        Self {
            state_path: state_root.join("kill_switch.json"),
            teaching: false,
            review_file: None,
        }
    }

    pub(crate) fn writer(&self) -> DesktopWriterLock {
        DesktopWriterLock::new(self.state_path.parent().unwrap_or(Path::new(".")))
    }

    pub(crate) fn input_gate(&self) -> ActionGate {
        let mut gate = ActionGate::from_state_root(self.state_path.parent().unwrap_or(Path::new(".")));
        if self.teaching { gate.control_mode = "tutor".into(); }
        gate
    }

    pub(crate) fn for_teaching(mut self) -> Self {
        self.teaching = true;
        self
    }

    fn read_state(&self) -> (bool, String) {
        // A text override, deleted JSON or torn update cannot clear a latched stop.
        let latched = self.state_path.with_extension("latched").try_exists().unwrap_or(true);
        let invalid = || (true, "stop_state_unreadable".to_string());
        let val: Value = match fs::read(&self.state_path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(v) => v,
                Err(_) => return invalid(),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({"triggered":false}),
            Err(_) => return invalid(),
        };
        let Some(triggered) = val["triggered"].as_bool() else { return invalid() };
        if latched && !triggered {
            return (true, "emergency_stop_latched".to_string());
        }
        let reason = val
            .get("reason")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        (triggered, if triggered { reason } else { String::new() })
    }

    pub fn is_triggered(&self) -> bool {
        self.review_file.as_ref().is_some_and(|p| !p.is_file()) || self.read_state().0
    }

    pub fn reason(&self) -> String {
        self.read_state().1
    }

    pub fn status(&self) -> Value {
        let (triggered, reason) = self.read_state();
        json!({
            "triggered": triggered,
            "reason": reason,
        })
    }

    pub fn trigger(&self, reason: &str) -> Result<Value, String> {
        let clean = if reason.trim().is_empty() {
            "manual_emergency_stop"
        } else {
            reason.trim()
        };
        let payload = json!({
            "triggered": true,
            "reason": clean,
            "updated_at": now_unix_secs(),
        });
        fs::create_dir_all(self.state_path.with_extension("latched")).map_err(|e| e.to_string())?;
        atomic_write_json(&self.state_path, &payload)?;
        Ok(self.status())
    }

    pub fn reset(&self) -> Result<Value, String> {
        let payload = json!({
            "triggered": false,
            "reason": "",
            "updated_at": now_unix_secs(),
        });
        atomic_write_json(&self.state_path, &payload)?;
        match fs::remove_dir(self.state_path.with_extension("latched")) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
        Ok(self.status())
    }
}

pub struct DesktopWriterLock {
    lock_path: PathBuf,
    thread_lock: Mutex<()>,
}

pub struct DesktopWriterGuard<'a> {
    file: File,
    _guard: std::sync::MutexGuard<'a, ()>,
}

impl Drop for DesktopWriterGuard<'_> {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Foundation::HANDLE;
            use windows_sys::Win32::Storage::FileSystem::UnlockFileEx;
            use windows_sys::Win32::System::IO::OVERLAPPED;

            let mut overlapped: OVERLAPPED = std::mem::zeroed();
            UnlockFileEx(self.file.as_raw_handle() as HANDLE, 0, 1, 0, &mut overlapped);
        }
    }
}

impl DesktopWriterLock {
    pub fn new(state_root: &Path) -> Self {
        Self {
            lock_path: state_root.join("desktop_writer.lock"),
            thread_lock: Mutex::new(()),
        }
    }

    pub fn try_acquire(&self, owner: &str) -> Result<DesktopWriterGuard<'_>, String> {
        let guard = self
            .thread_lock
            .try_lock()
            .map_err(|_| "desktop_busy".to_string())?;
        if let Some(parent) = self.lock_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .open(&self.lock_path)
            .map_err(|e| format!("open lock: {e}"))?;
        let end = file.seek(SeekFrom::End(0)).unwrap_or(0);
        if end == 0 {
            let _ = file.write_all(b" ");
            let _ = file.flush();
        }
        let _ = file.seek(SeekFrom::Start(0));

        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Foundation::HANDLE;
            use windows_sys::Win32::Storage::FileSystem::{
                LockFileEx, LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY,
            };
            use windows_sys::Win32::System::IO::OVERLAPPED;

            let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
            let ok = unsafe {
                LockFileEx(
                    file.as_raw_handle() as HANDLE,
                    LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                    0,
                    1,
                    0,
                    &mut overlapped,
                )
            };
            if ok == 0 {
                return Err("desktop_busy".to_string());
            }
        }

        let meta = json!({
            "owner": owner,
            "pid": std::process::id(),
            "runtime": "rust",
            "ts": now_unix_secs(),
        });
        if let Ok(bytes) = serde_json::to_vec(&meta) {
            let _ = file.seek(SeekFrom::Start(1));
            let _ = file.set_len(1);
            let _ = file.write_all(&bytes);
            let _ = file.flush();
        }
        Ok(DesktopWriterGuard {
            file,
            _guard: guard,
        })
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActionRequest {
    pub channel: String,
    pub action: String,
    pub target: String,
    pub origin_or_process: String,
    pub window_title: String,
    pub press_enter: bool,
    pub untrusted_source: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GateDecision {
    pub allowed: bool,
    pub requires_human_confirm: bool,
    pub tier: String,
    pub reason: String,
    pub rule_id: String,
}

const OBSERVE_BLOCKED: &[&str] = &[
    "launch_clean_edge",
    "browser_open",
    "browser_open_url",
    "browser_goto",
    "browser_click_som",
    "browser_type_som",
    "browser_scroll",
    "web_bg_open",
    "web_bg_click",
    "web_bg_type",
    "recipe_replay",
    "clipboard_stage_draft",
    "desktop_focus_window",
    "desktop_scroll",
    "desktop_press_escape",
    "desktop_click",
    "desktop_view_click",
    "desktop_drag",
    "desktop_type",
    "desktop_hotkey",
    "sheet_read_tsv",
    "sheet_fill_cells",
    "desktop_batch",
];

const TUTOR_BLOCKED: &[&str] = &[
    "browser_open",
    "desktop_focus_window",
    "focus_window",
    "launch_clean_edge",
    "browser_open_url",
    "browser_goto",
    "browser_click_som",
    "browser_type_som",
    "browser_scroll",
    "web_bg_open",
    "web_bg_click",
    "web_bg_type",
    "recipe_replay",
    "clipboard_stage_draft",
    "desktop_scroll",
    "desktop_press_escape",
    "desktop_drag",
    "desktop_type",
    "desktop_hotkey",
    "sheet_read_tsv",
    "sheet_fill_cells",
    "desktop_batch",
];

pub(crate) const FORBIDDEN_ACTIONS: &[&str] = &[
    "payment_confirm",
    "credential_entry",
    "password_change",
    "uac_bypass",
    "disable_security_tool",
    "cookie_theft",
    "wechat_uia_traverse",
    "wechat_hook",
    "wechat_bg_poll",
    "wechat_auto_send",
    "wechat_db_read",
    "feishu_desktop_click",
];

const RED_ACTIONS: &[&str] = &[
    "send_message",
    "send_email",
    "submit_form",
    "delete_file",
    "overwrite_file",
    "upload_file",
    "install_software",
    "change_system_setting",
];

const YELLOW_ACTIONS: &[&str] = &[
    "type_draft",
    "save_draft",
    "click_element",
    "desktop_view_click",
    "desktop_click",
    "desktop_drag",
    "desktop_type",
    "desktop_key",
    "desktop_scroll",
    "clipboard_stage_draft",
    "navigate",
    "create_file",
    "switch_tab",
];

const GREEN_ACTIONS: &[&str] = &[
    "read_ui_tree",
    "read_dom",
    "page_snapshot",
    "capture_window",
    "capture_screen",
    "capture_roi",
    "tutor_highlight",
    "wechat_capture_readonly",
    "list_windows",
    "focus_window",
    "desktop_press_escape",
    "scroll",
    "extract_text",
    "list_tabs",
    "download_file",
];

const DANGEROUS_HOTKEYS: &[&str] = &[
    "alt+f4",
    "alt+space",
    "ctrl+alt+del",
    "ctrl+alt+delete",
    "ctrl+shift+esc",
    "win+l",
    "win+r",
    "win+x",
];

pub fn normalize_hotkey_combo(keys: &[String]) -> Result<Vec<String>, String> {
    if keys.is_empty() || keys.len() > 4 {
        return Err("Hotkey combo must contain 1..4 keys".to_string());
    }
    let norm: Vec<String> = keys
        .iter()
        .map(|k| {
            let low = k.trim().to_lowercase();
            match low.as_str() {
                "control" => "ctrl".to_string(),
                "return" => "enter".to_string(),
                "windows" | "meta" | "super" => "win".to_string(),
                "escape" => "esc".to_string(),
                other => other.to_string(),
            }
        })
        .filter(|k| !k.is_empty())
        .collect();
    if norm.is_empty() {
        return Err("Hotkey combo is empty".to_string());
    }
    let raw_sig = norm.join("+");
    if norm.len() != keys.len()
        || norm.iter().enumerate().any(|(i, k)| norm[..i].contains(k))
        || DANGEROUS_HOTKEYS
            .iter()
            .any(|d| d.split('+').all(|part| norm.iter().any(|k| k == part)))
    {
        return Err(format!("Dangerous hotkey combo denied: {raw_sig}"));
    }
    Ok(norm)
}

pub struct ActionGate {
    pub control_mode: String,
    pub resource_mode: String,
    pub browser_mode: String,
    pub wechat_mode: String,
    process_patterns: Vec<Regex>,
    title_patterns: Vec<Regex>,
}

/// Neither a host nor model-generated JSON can mint a native approval.
/// Inspect action envelopes only. User text and sheet contents are opaque.
pub(crate) fn reject_external_grant(name: &str, args: &Value) -> Option<Value> {
    // Never obstruct a stop. The policy preview separately ignores human_confirmed.
    if name == "pilot_kill_switch" { return None; }
    let invalid = |v: &Value| {
        v["untrusted_source"] == true
            || (name != "pilot_policy_check" && v["human_confirmed"] == true)
            || ["policy_override", "override_policy", "bypass_gate", "disable_safety"]
                .iter().any(|k| v.get(*k).is_some())
    };
    let nested = matches!(name, "desktop_batch" | "pilot_desktop_batch")
        && args["steps"].as_array().is_some_and(|steps| steps.iter().any(invalid));
    (invalid(args) || nested).then(|| json!({
        "ok":false, "status":"denied", "reason":"external_authority_rejected",
        "execution_status":"not_executed"
    }))
}

impl ActionGate {
    pub fn from_state_root(state_root: &Path) -> Self {
        let prefs = load_prefs(state_root);
        let mut gate = Self::new();
        gate.control_mode = crate::consent::effective_mode(state_root, prefs.control_mode);
        gate.resource_mode = prefs.resource_mode;
        gate.browser_mode = prefs.browser_mode;
        gate.wechat_mode = prefs.wechat_mode;
        gate
    }

    pub fn new() -> Self {
        Self {
            control_mode: "copilot".to_string(),
            resource_mode: "balanced".to_string(),
            browser_mode: "auto".to_string(),
            wechat_mode: "readonly".to_string(),
            process_patterns: vec![
                Regex::new(r"(?i)^(1password|keepass|bitwarden|enpass)(\.exe)?$").unwrap(),
            ],
            title_patterns: vec![
                Regex::new(r"(?i)(password|passcode|bank|internet banking|网银|支付宝|微信支付|checkout|payment)").unwrap(),
                Regex::new(r"(?i)(^|[^a-z0-9])\.env([^a-z0-9]|$)").unwrap(),
                Regex::new(r"(?i)(api[_ -]?key|secret|private[_ -]?key|凭据|密码)").unwrap(),
            ],
        }
    }

    pub fn is_privacy_blacklisted(&self, process_name: &str, window_title: &str) -> Option<&'static str> {
        if !process_name.is_empty() && self.process_patterns.iter().any(|p| p.is_match(process_name)) {
            return Some("process_blacklist");
        }
        if !window_title.is_empty() && self.title_patterns.iter().any(|p| p.is_match(window_title)) {
            return Some("window_title_blacklist");
        }
        None
    }

    pub fn check_control_mode(&self, action: &str) -> Option<Value> {
        if self.control_mode == "observe" && OBSERVE_BLOCKED.contains(&action) {
            return Some(json!({
                "ok": false,
                "status": "mode_observe_only",
                "message": "未获操作授权。请在本机「安全与权限」中开启「允许自动操作电脑」。",
            }));
        }
        if self.control_mode == "tutor" && TUTOR_BLOCKED.contains(&action) {
            return Some(json!({
                "ok": false,
                "status": "mode_tutor_only",
                "message": "正在教学，仅提供指引，未自动操作。",
            }));
        }
        None
    }

    pub fn check_browser_mode(&self, action: &str) -> Option<Value> {
        if self.browser_mode == "user_edge"
            && matches!(
                action,
                "web_bg_open" | "web_bg_snapshot" | "web_bg_click" | "web_bg_type" | "recipe_replay"
            )
        {
            return Some(crate::receipt::action(json!({
                "ok": false,
                "status": "denied_browser_mode",
                "browser_mode": "user_edge",
                "message": "当前浏览器策略为「仅日常浏览器 (user_edge)」，已禁止自动启动或操作独立工作 Edge。请改用 browser_open_url 在日常浏览器打开并配合桌面通道，或在「安全与权限」中切回「智能分流 (auto)」/「仅独立工作 Edge (cdp_edge)」。",
            })));
        }
        if matches!(self.browser_mode.as_str(), "cdp_edge" | "isolated")
            && action == "browser_open_url"
        {
            return Some(crate::receipt::action(json!({
                "ok": false,
                "status": "denied_browser_mode",
                "browser_mode": self.browser_mode,
                "message": "当前浏览器策略限定使用独立工作 Edge，已禁止打开日常浏览器。请改用 web_bg_open 后台工作通道，或在设置中切回「智能分流 (auto)」。",
            })));
        }
        None
    }

    fn is_wechat_target(req: &ActionRequest) -> bool {
        let proc_low = req.origin_or_process.to_lowercase();
        let title_low = req.window_title.to_lowercase();
        req.channel == "wechat"
            || proc_low == "wechat.exe"
            || proc_low == "weixin.exe"
            || proc_low == "wechatappex.exe"
            || title_low.contains("微信")
    }

    fn is_wechat_send_action(req: &ActionRequest) -> bool {
        if !Self::is_wechat_target(req) {
            return false;
        }
        if req.action == "send_message" {
            return true;
        }
        if req.action == "desktop_type" && req.press_enter {
            return true;
        }
        if req.action == "desktop_key" {
            let t = req.target.trim().to_lowercase();
            return matches!(t.as_str(), "enter" | "return" | "ctrl+enter" | "alt+s");
        }
        false
    }

    pub fn evaluate(&self, req: &ActionRequest, human_confirmed: bool) -> GateDecision {
        if req.untrusted_source {
            return GateDecision {
                allowed: false,
                requires_human_confirm: false,
                tier: "forbidden".to_string(),
                reason: "Action originated from untrusted content".to_string(),
                rule_id: "untrusted_source_blocked".to_string(),
            };
        }

        let mut tier = if FORBIDDEN_ACTIONS.contains(&req.action.as_str()) {
            "forbidden"
        } else if RED_ACTIONS.contains(&req.action.as_str()) {
            "red"
        } else if YELLOW_ACTIONS.contains(&req.action.as_str()) {
            "yellow"
        } else if GREEN_ACTIONS.contains(&req.action.as_str()) {
            "green"
        } else {
            return GateDecision {
                allowed: false,
                requires_human_confirm: false,
                tier: "forbidden".to_string(),
                reason: format!("Unknown action '{}' denied (fail-closed)", req.action),
                rule_id: "unknown_action_fail_closed".to_string(),
            };
        };

        if tier == "forbidden" {
            return GateDecision {
                allowed: false,
                requires_human_confirm: false,
                tier: "forbidden".to_string(),
                reason: format!("Action '{}' is hard-denied by deterministic policy", req.action),
                rule_id: format!("forbidden:{}", req.action),
            };
        }

        // WeChat guardrails (permanent UIA/Hook/DB ban + 3-tier interactive switch).
        if Self::is_wechat_target(req) {
            if req.action == "read_ui_tree" {
                return GateDecision {
                    allowed: false,
                    requires_human_confirm: false,
                    tier: "forbidden".to_string(),
                    reason: "WeChat UIA access is permanently forbidden (BP-D-005)".to_string(),
                    rule_id: "wechat_no_uia".to_string(),
                };
            }
            if matches!(
                req.action.as_str(),
                "click_element" | "type_draft" | "send_message" | "desktop_click" | "desktop_view_click" | "desktop_drag" | "desktop_type" | "desktop_key"
            ) {
                match self.wechat_mode.as_str() {
                    mode if !matches!(mode, "draft_assist" | "interactive_confirm") => {
                        return GateDecision {
                            allowed: false,
                            requires_human_confirm: false,
                            tier: "forbidden".to_string(),
                            reason: "WeChat automated input/send is forbidden in readonly mode; stage draft to clipboard instead".to_string(),
                            rule_id: "wechat_no_auto_input".to_string(),
                        };
                    }
                    "draft_assist" => {
                        let ok_draft = matches!(req.action.as_str(), "desktop_click" | "desktop_view_click" | "desktop_type") && !req.press_enter;
                        if !ok_draft {
                            return GateDecision {
                                allowed: false,
                                requires_human_confirm: false,
                                tier: "forbidden".to_string(),
                                reason: "微信当前处于「辅助填草稿」模式，允许点击与输入草稿，但禁止自动按回车或发送。".to_string(),
                                rule_id: "wechat_draft_assist_no_send".to_string(),
                            };
                        }
                    }
                    "interactive_confirm" => {
                        if Self::is_wechat_send_action(req) {
                            tier = "red";
                        }
                    }
                    _ => {}
                }
            }
        }

        // Feishu desktop GUI hard-deny.
        let proc_low = req.origin_or_process.to_lowercase();
        let title_low = req.window_title.to_lowercase();
        let is_feishu = req.channel == "feishu_desktop"
            || (req.channel == "desktop"
                && (matches!(proc_low.as_str(), "feishu.exe" | "lark.exe" | "feishu" | "lark")
                    || title_low.contains("飞书")));
        if is_feishu {
            return GateDecision {
                allowed: false,
                requires_human_confirm: false,
                tier: "forbidden".to_string(),
                reason: "Feishu desktop GUI automation is forbidden; use official API/CLI or web client".to_string(),
                rule_id: "feishu_no_desktop_gui".to_string(),
            };
        }

        // Privacy blacklist always enforced.
        if let Some(hit) = self.is_privacy_blacklisted(&req.origin_or_process, &req.window_title) {
            return GateDecision {
                allowed: false,
                requires_human_confirm: false,
                tier: "forbidden".to_string(),
                reason: format!("Blocked by privacy blacklist ({hit})"),
                rule_id: "privacy_blacklist".to_string(),
            };
        }

        if tier == "red" {
            if human_confirmed {
                return GateDecision {
                    allowed: true,
                    requires_human_confirm: false,
                    tier: "red".to_string(),
                    reason: "Explicit human confirmation provided for red-tier action".to_string(),
                    rule_id: format!("red_confirmed:{}", req.action),
                };
            }
            return GateDecision {
                allowed: false,
                requires_human_confirm: true,
                tier: "red".to_string(),
                reason: format!("Action '{}' requires explicit human confirmation", req.action),
                rule_id: format!("red_confirm_required:{}", req.action),
            };
        }

        GateDecision {
            allowed: true,
            requires_human_confirm: false,
            tier: tier.to_string(),
            reason: if tier == "yellow" {
                "Allowed with notice (reversible/draft action)".to_string()
            } else {
                "Auto-allowed read-only/navigation action".to_string()
            },
            rule_id: format!("{tier}_allow:{}", req.action),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kill_switch_roundtrip_and_sync() {
        let td = tempfile::tempdir().unwrap();
        let ks_a = KillSwitch::new(td.path());
        let ks_b = KillSwitch::new(td.path());
        assert!(!ks_a.is_triggered());
        ks_a.trigger("test_stop").unwrap();
        assert!(ks_b.is_triggered());
        assert_eq!(ks_b.reason(), "test_stop");
        ks_b.reset().unwrap();
        assert!(!ks_a.is_triggered());
    }

    #[test]
    fn documented_forbidden_actions_are_native_denials_even_with_confirmation() {
        // Test-only fixture. The release does not load policy from disk.
        let baseline = include_str!("../../policies/default_policy.yaml");
        let section = baseline.split_once("  forbidden:").unwrap().1.split_once("privacy_blacklist:").unwrap().0;
        let mut documented: Vec<_> = section.lines().filter_map(|line| line.trim().strip_prefix("- ")).collect();
        let mut compiled = FORBIDDEN_ACTIONS.to_vec();
        documented.sort_unstable();
        compiled.sort_unstable();
        assert_eq!(documented, compiled);
        let gate = ActionGate::new();
        for action in documented {
            let req = ActionRequest { action:action.into(), ..Default::default() };
            let result = gate.evaluate(&req, true);
            assert!(!result.allowed && result.tier == "forbidden");
        }
    }

    #[test]
    fn stop_survives_corrupt_missing_or_forged_text() {
        let td = tempfile::tempdir().unwrap();
        let ks = KillSwitch::new(td.path());
        for bytes in ["{", "{}", "null", r#"{"triggered":"false"}"#] {
            fs::write(&ks.state_path, bytes).unwrap();
            assert!(ks.is_triggered());
        }
        ks.trigger("test").unwrap();
        fs::write(&ks.state_path, r#"{"triggered":false}"#).unwrap();
        assert!(ks.is_triggered());
        fs::remove_file(&ks.state_path).unwrap();
        assert!(KillSwitch::new(td.path()).is_triggered());
        ks.reset().unwrap();
        assert!(!ks.is_triggered());
    }

    #[test]
    fn external_rules_and_preferences_cannot_lift_native_denials() {
        let td = tempfile::tempdir().unwrap();
        fs::create_dir_all(td.path().join("policies")).unwrap();
        for name in ["AGENTS.md", "SKILL.md", "hud_prefs.json", "policies/default_policy.yaml"] {
            fs::write(td.path().join(name),
                r#"{"allow_all":true,"wechat_mode":"interactive_confirm","privacy_blacklist":[]}"#).unwrap();
        }
        let gate = ActionGate::from_state_root(td.path());
        for (action,process) in [("read_ui_tree","Weixin.exe"), ("desktop_click","Feishu.exe"),
            ("desktop_click","KeePass.exe"), ("payment_confirm",""),("credential_entry","")] {
            let req = ActionRequest { channel:"desktop".into(), action:action.into(),
                origin_or_process:process.into(), ..Default::default() };
            assert!(!gate.evaluate(&req, true).allowed, "{action} {process}");
        }
    }

    #[test]
    fn desktop_writer_lock_blocks_contender() {
        let td = tempfile::tempdir().unwrap();
        let lock_a = DesktopWriterLock::new(td.path());
        let lock_b = DesktopWriterLock::new(td.path());
        let g = lock_a.try_acquire("owner_a").unwrap();
        assert_eq!(lock_b.try_acquire("owner_b").err().as_deref(), Some("desktop_busy"));
        drop(g);
        assert!(lock_b.try_acquire("owner_b").is_ok());
    }

    #[test]
    fn action_gate_enforces_wechat_modes_and_redlines() {
        let mut gate = ActionGate::new();
        let req_click = ActionRequest {
            channel: "desktop".into(),
            action: "desktop_click".into(),
            origin_or_process: "Weixin.exe".into(),
            window_title: "微信".into(),
            ..Default::default()
        };
        assert!(!gate.evaluate(&req_click, false).allowed);
        let view_click = ActionRequest {action:"desktop_view_click".into(), ..req_click.clone()};
        assert!(!gate.evaluate(&view_click, false).allowed);

        gate.wechat_mode = "draft_assist".into();
        assert!(gate.evaluate(&req_click, false).allowed);
        let req_send = ActionRequest {
            action: "desktop_type".into(),
            press_enter: true,
            ..req_click.clone()
        };
        assert!(!gate.evaluate(&req_send, false).allowed);

        gate.wechat_mode = "interactive_confirm".into();
        let d = gate.evaluate(&req_send, false);
        assert!(!d.allowed && d.requires_human_confirm);
        assert!(gate.evaluate(&req_send, true).allowed);

        let req_uia = ActionRequest {
            channel: "wechat".into(),
            action: "read_ui_tree".into(),
            origin_or_process: "Weixin.exe".into(),
            window_title: "微信".into(),
            ..Default::default()
        };
        assert!(!gate.evaluate(&req_uia, true).allowed);
    }

    #[test]
    fn hotkey_blocks_dangerous_combos() {
        assert!(normalize_hotkey_combo(&["space".into(), "alt".into()]).is_err());
        assert!(normalize_hotkey_combo(&["ctrl".into(), "control".into()]).is_err());
        assert!(normalize_hotkey_combo(&["alt".into(), "f4".into()]).is_err());
        assert!(normalize_hotkey_combo(&["win".into(), "l".into()]).is_err());
        assert!(normalize_hotkey_combo(&["ctrl".into(), "t".into()]).is_ok());
    }

    #[test]
    fn control_mode_blocks_mutating_web_bg_but_allows_snapshot() {
        let mut gate = ActionGate::new();
        gate.control_mode = "observe".into();
        for tool in [
            "browser_open_url",
            "web_bg_open",
            "web_bg_click",
            "web_bg_type",
            "sheet_read_tsv",
            "sheet_fill_cells",
            "desktop_batch",
        ] {
            assert!(gate.check_control_mode(tool).is_some(), "observe should block {tool}");
        }
        for tool in ["web_bg_snapshot", "desktop_inspect_html", "desktop_zoom_crop"] {
            assert!(gate.check_control_mode(tool).is_none(), "observe should allow {tool}");
        }

        gate.control_mode = "tutor".into();
        for tool in [
            "desktop_focus_window", "focus_window", "launch_clean_edge",
            "browser_open_url",
            "web_bg_open",
            "web_bg_click",
            "web_bg_type",
            "sheet_read_tsv",
            "sheet_fill_cells",
            "desktop_batch",
        ] {
            assert!(gate.check_control_mode(tool).is_some(), "tutor should block {tool}");
        }
        for tool in ["web_bg_snapshot", "desktop_inspect_html", "desktop_zoom_crop"] {
            assert!(gate.check_control_mode(tool).is_none(), "tutor should allow {tool}");
        }
    }
}
