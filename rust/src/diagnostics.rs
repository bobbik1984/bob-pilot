//! A positive list of typed fields, never a copy or a redaction of audit logs.
use serde_json::{json, Value};
use std::{io::Write, path::Path, sync::Mutex, time::Instant};
static LAST: Mutex<Option<Value>> = Mutex::new(None);
pub struct Run {
    start: Instant,
    mark: Instant,
    steps: Vec<Value>,
    tokens: [u64; 3],
    usd: f64,
    model: String,
    vision: bool,
}
fn code(s: &str) -> &str {
    match s {
        "confirmed"
        | "dispatched"
        | "partially_dispatched"
        | "not_executed"
        | "failed"
        | "ok"
        | "skipped"
        | "steered"
        | "focus_return_unconfirmed"
        | "focus_unverified"
        | "activation_declined"
        | "unread_counts_only"
        | "brain_error"
        | "unread_plan_missing"
        | "review_limit_reached"
        | "retry_read"
        | "incomplete_after_tool_error"
        | "visual_fallback"
        | "missing_image"
        | "agent_gap"
        | "source_gap"
        | "selection_unverified"
        | "window_capture_busy"
        | "window_capture_timeout"
        | "window_capture_unavailable"
        | "window_capture_interrupted"
        | "interrupted"
        | "uia_error"
        | "uia_timeout"
        | "uia_slow_blacklisted"
        | "uia_forbidden_process"
        | "denied_browser_mode"
        | "session_locked"
        | "human_takeover"
        | "paused_user_busy"
        | "target_changed"
        | "point_occluded"
        | "denied"
        | "HUMAN_EDITED"
        | "anchor_unavailable"
        | "replay_blocked"
        | "verification_required"
        | "WAITING_FOR_HUMAN"
        | "cancelled"
        | "review_cancelled"
        | "task_timeout"
        | "max_turns_reached"
        | "unread_recheck"
        | "outside_review"
        | "review_interrupted"
        | "focus_lost"
        | "requires_human_confirm"
        | "elevated_window_uipi"
        | "unread_previews_only"
        | "mode_observe_only"
        | "focus_not_confirmed"
        | "emergency_stopped"
        | "needs_review"
        | "desktop_busy"
        | "window_not_found"
        | "model_error"
        | "partial_failure"
        | "invalid_click_arguments"
        | "outside_cooperation"
        | "denied_sensitive_input"
        | "privacy_blacklist"
        | "window_changed_or_minimized" => s,
        _ => "other",
    }
}
impl Run {
    pub fn new() -> Self {
        let start = Instant::now();
        Self {
            start,
            mark: start,
            steps: vec![],
            tokens: [0; 3],
            usd: 0.,
            model: "custom".to_owned(),
            vision: false,
        }
    }
    pub fn model(&mut self, id: &str, vision: bool) {
        self.vision = vision;
        self.model = if crate::model_catalog::Catalog::builtin()
            .providers
            .values()
            .any(|p| p.models.iter().any(|m| m.id == id))
        {
            id.into()
        } else {
            "custom".into()
        };
    }
    pub fn usage(&mut self, p: u64, c: u64, total: u64, cost: f64) {
        for (sum, n) in self.tokens.iter_mut().zip([p, c, total]) {
            *sum = sum.saturating_add(n)
        }
        self.usd += cost;
    }
    pub fn step(&mut self, name: &str, status: &str) {
        static TOOLS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        let known = matches!(
            name,
            "request_unread_review"
                | "verify_observation"
                | "plan_checks"
                | "model"
                | "focus_return"
                | "result_check"
        ) || TOOLS
            .get_or_init(|| {
                crate::brain::agent_tools()
                    .iter()
                    .filter_map(|t| Some(t["function"]["name"].as_str()?.to_owned()))
                    .collect()
            })
            .iter()
            .any(|t| t == name);
        if self.steps.len() < 180 {
            self.steps.push(json!({"tool":if known{name}else{"other"},"status":code(status),"elapsed_ms":self.start.elapsed().as_millis(),"interval_ms":self.mark.elapsed().as_millis()}));
        }
        self.mark = Instant::now();
    }
    pub fn timed(&mut self, started: Instant) {
        if self.steps.len() < 180 {
            if let Some(item) = self.steps.last_mut() {
                item["operation_ms"] = json!(started.elapsed().as_millis())
            }
        }
    }
    pub fn finish(self, status: &str, ok: bool) {
        if let Ok(mut slot) = LAST.lock() {
            *slot = Some(
                json!({"model":self.model,"vision":self.vision,"ok":ok,"status":code(status),"duration_ms":self.start.elapsed().as_millis(),"steps":self.steps,"input_tokens":self.tokens[0],"output_tokens":self.tokens[1],"total_tokens":self.tokens[2],"estimated_usd":self.usd}),
            );
        }
    }
}
#[cfg(windows)]
fn system() -> Value {
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::*,
        UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    };
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, r: *mut RECT, data: isize) -> i32 {
        let mut x = 0;
        let mut y = 0;
        let dpi = if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) >= 0 {
            Some(x)
        } else {
            None
        };
        if let Some(rect) = r.as_ref() {
            (*(data as *mut Vec<Value>)).push(
                json!({"width":rect.right-rect.left,"height":rect.bottom-rect.top,"dpi":dpi}),
            );
        }
        1
    }
    #[link(name = "ntdll")]
    extern "system" {
        fn RtlGetVersion(info: *mut u32) -> i32;
    }
    let mut v = [0u32; 69];
    v[0] = 276;
    let mut displays: Vec<Value> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(add),
            &mut displays as *mut _ as isize,
        );
        let build = if RtlGetVersion(v.as_mut_ptr()) == 0 {
            Some(v[3])
        } else {
            None
        };
        json!({"os":"windows","build":build,"display_count":displays.len(),"displays":displays})
    }
}
#[cfg(not(windows))]
fn system() -> Value {
    json!({"os":std::env::consts::OS})
}
pub fn export(root: &Path) -> std::io::Result<std::path::PathBuf> {
    let report = json!({"schema":1,"version":env!("CARGO_PKG_VERSION"),"candidate":option_env!("BOB_PILOT_PREVIEW_TAG"),
        "system":system(),"last_task":LAST.lock().ok().and_then(|x|x.clone())});
    let dir = root.join("diagnostics");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(format!(
        "report-{}.json",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    ));
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)?;
    f.write_all(serde_json::to_string_pretty(&report)?.as_bytes())?;
    Ok(file)
}
#[test]
fn unknown_fields_cannot_enter_export() {
    let mut run = Run::new();
    run.model("synthetic-sensitive", true);
    run.step("synthetic-sensitive", "synthetic-sensitive");
    assert_eq!(run.model, "custom");
    assert!(!run.steps[0].to_string().contains("synthetic-sensitive"));
    let td = tempfile::tempdir().unwrap();
    let file = export(td.path()).unwrap();
    let json: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(json["schema"], 1);
}
