//! Provenance of tool observations. An opaque reference is never a permission.
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Window(i64, u32, u64);
#[cfg(windows)]
fn identify(hwnd: Option<i64>) -> Option<Window> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME},
        System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    };
    unsafe {
        let h = hwnd.unwrap_or_else(|| GetForegroundWindow() as i64);
        let mut pid = 0;
        if GetWindowThreadProcessId(h as _, &mut pid) == 0 {
            return None;
        }
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if proc.is_null() {
            return None;
        }
        let mut times: [FILETIME; 4] = std::mem::zeroed();
        let ok = GetProcessTimes(
            proc,
            &mut times[0],
            &mut times[1],
            &mut times[2],
            &mut times[3],
        );
        CloseHandle(proc);
        (ok != 0).then_some(Window(
            h,
            pid,
            (times[0].dwHighDateTime as u64) << 32 | times[0].dwLowDateTime as u64,
        ))
    }
}
#[cfg(not(windows))]
fn identify(_: Option<i64>) -> Option<Window> {
    None
}
#[cfg(windows)]
pub fn created(h: i64) -> Option<u64> {
    identify(Some(h)).map(|w| w.2)
}
pub fn pin(h: i64) -> Option<u64> {
    surface(Some(h))
}
pub fn surface(h: Option<i64>) -> Option<u64> {
    identify(h).map(|w| crate::hitl::hash((w.0, w.1, w.2)))
}
pub fn native_read(name: &str) -> bool {
    matches!(
        name,
        "desktop_inspect_html" | "desktop_capture_window" | "desktop_zoom_crop" | "sheet_read_tsv"
    )
}
pub fn tracked(name: &str) -> bool {
    native_read(name) || matches!(name, "web_bg_snapshot" | "browser_snapshot")
}
pub struct Source(Option<Window>);
impl Source {
    pub fn before(name: &str, args: &Value) -> Self {
        let name = name.trim_start_matches("pilot_");
        Self(
            if native_read(name)
                && args["at_cursor"] != true
                && (name != "desktop_zoom_crop" || args["hwnd"].is_i64())
            {
                identify(args["hwnd"].as_i64())
            } else {
                None
            },
        )
    }
    pub fn attach(&self, name: &str, args: &Value, v: &mut Value) {
        let name = name.trim_start_matches("pilot_");
        // Bind a failed frame to the same process lifetime on both sides of
        // the read. This is a retry constraint, never an observation receipt.
        if name == "desktop_capture_window" && v["ok"] == false {
            if let Some(w) = self
                .0
                .filter(|w| v["hwnd"] == w.0 && v["pid"] == w.1 && identify(Some(w.0)) == Some(*w))
            {
                v["failed_window_ref"] =
                    json!(format!("w{:016x}", crate::hitl::hash((w.0, w.1, w.2))));
            }
            return;
        }
        if !tracked(name) || v["ok"] != true || v["outcome_unknown"] == true {
            return;
        }
        static NEXT: AtomicU64 = AtomicU64::new(1);
        v["observation_id"] = json!(format!(
            "o{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let (kind, subject, scope) = if native_read(name) {
            let Some(w) = self.0 else { return };
            let h = v["hwnd"]
                .as_i64()
                .or_else(|| v["window"]["hwnd"].as_i64())
                .or_else(|| args["hwnd"].as_i64());
            if identify(h) != Some(w) {
                return;
            }
            v["observed_hwnd"] = json!(w.0);
            v["window_ref"] = json!(format!("w{:016x}", crate::hitl::hash((w.0, w.1, w.2))));
            let subject = crate::hitl::hash((w.0, w.1, w.2, v["worksheet_ref"].as_str()));
            let kind = match name {
                "sheet_read_tsv" => "cell_values",
                "desktop_zoom_crop" => "window_region",
                "desktop_inspect_html" if v["status"] != "window_image" => {
                    if v["node_count"] == 0
                        || v["pseudo_html"]
                            .as_str()
                            .is_none_or(|s| s.trim().is_empty())
                    {
                        return;
                    }
                    "controls"
                }
                _ => "window_image",
            };
            (
                kind,
                subject,
                match name {
                    "sheet_read_tsv" => v["range"].clone(),
                    "desktop_zoom_crop" => v["crop_norm"].clone(),
                    _ => json!("window"),
                },
            )
        } else {
            let Some(id) = v["target_id"].as_str().filter(|s| !s.is_empty()) else {
                return;
            };
            (
                "web_view",
                crate::hitl::hash((
                    args["port"]
                        .as_u64()
                        .unwrap_or(crate::cdp::DEFAULT_CDP_PORT as u64),
                    id,
                )),
                json!("visible"),
            )
        };
        v["subject_ref"] = json!(format!("s{subject:016x}"));
        v["evidence_kind"] = json!(kind);
        v["scope"] = scope;
    }
}
