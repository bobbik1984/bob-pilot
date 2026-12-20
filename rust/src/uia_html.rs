//! Pure-Rust L2 UIA pseudo-HTML extractor with strict WeChat/Feishu hard exclusion,
//! `CacheRequest` batching, 500ms hard timeout, and 60s slow-window circuit breaker.

use crate::safety::ActionGate;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const UIA_HARD_TIMEOUT_MS: u64 = 500;
const SLOW_BLACKLIST_SECS: u64 = 60;
const MAX_DESCENDANTS_FETCH: usize = 400;

/// Hard redline: permanently forbid UIA traversal on WeChat PC 4.0 and Feishu/Lark clients.
pub fn is_uia_forbidden_process(process_name: &str) -> bool {
    let lower = process_name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "weixin.exe" | "wechat.exe" | "wechatappex.exe" | "feishu.exe" | "lark.exe"
    )
}

#[derive(Debug, Clone)]
pub struct RawUiaNode {
    pub control_type_id: i32,
    pub name: String,
    pub rect: (i32, i32, i32, i32),
    pub is_offscreen: bool,
    pub is_password: bool,
}

/// Maps Win32 UIA ControlTypeId to compact HTML tag name & interactivity flag.
pub fn uia_tag_and_interactive(control_type_id: i32) -> (&'static str, bool) {
    match control_type_id {
        50000 => ("button", true),     // Button
        50001 => ("calendar", true),   // Calendar
        50002 => ("checkbox", true),   // CheckBox
        50003 => ("select", true),     // ComboBox
        50004 => ("input", true),      // Edit
        50005 => ("a", true),          // Hyperlink
        50006 => ("img", false),       // Image
        50007 => ("li", true),         // ListItem
        50008 => ("ul", false),        // List
        50009 => ("menu", false),      // Menu
        50010 => ("menubar", false),   // MenuBar
        50011 => ("menuitem", true),   // MenuItem
        50012 => ("progress", false),  // ProgressBar
        50013 => ("radio", true),      // RadioButton
        50015 => ("slider", true),     // Slider
        50016 => ("spin", true),       // Spinner
        50018 => ("tab", false),       // Tab
        50019 => ("tabitem", true),    // TabItem
        50020 => ("text", false),      // Text
        50021 => ("toolbar", false),   // ToolBar
        50024 => ("treeitem", true),   // TreeItem
        50025 => ("custom", false),    // Custom
        50026 => ("group", false),     // Group
        50028 => ("table", false),     // DataGrid
        50029 => ("row", true),        // DataItem
        50030 => ("doc", false),       // Document
        50031 => ("splitbtn", true),   // SplitButton
        50033 => ("pane", false),      // Pane
        50034 => ("header", false),    // Header
        50035 => ("th", false),        // HeaderItem
        50036 => ("table", false),     // Table
        50037 => ("titlebar", false),  // TitleBar
        _ => ("div", false),
    }
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' | '\r' | '\t' => out.push(' '),
            other => out.push(other),
        }
    }
    out
}

/// Prunes empty/offscreen/duplicate UIA nodes and renders compact pseudo-HTML with normalized `xy`.
pub fn build_pseudo_html(
    app: &str,
    title: &str,
    win_rect: (i32, i32, i32, i32),
    nodes: &[RawUiaNode],
    max_nodes: usize,
) -> Value {
    let cap = max_nodes.clamp(10, 220);
    let (wl, wt, wr, wb) = win_rect;
    let ww = (wr - wl).max(1) as f64;
    let wh = (wb - wt).max(1) as f64;

    let mut seen: HashSet<(String, String, i32, i32)> = HashSet::new();
    let mut lines: Vec<String> = Vec::new();
    let mut interactive_count = 0usize;
    let mut named_count = 0usize;
    let mut id_counter = 1usize;

    for node in nodes {
        if lines.len() >= cap {
            break;
        }
        if node.is_offscreen {
            continue;
        }
        let (l, t, r, b) = node.rect;
        if r <= l || b <= t {
            continue;
        }
        let (tag, is_interactive, clean_name) = if node.is_password {
            ("password", true, String::new())
        } else {
            let (tag, interactive) = uia_tag_and_interactive(node.control_type_id);
            (tag, interactive, node.name.trim().chars().take(80).collect())
        };
        // Prune nameless non-interactive layout containers.
        if clean_name.is_empty() && !is_interactive {
            continue;
        }
        // Skip generic containers that duplicate text or add no actionable semantics.
        if matches!(tag, "div" | "pane" | "group" | "custom") && !is_interactive && clean_name.len() < 2 {
            continue;
        }
        let cx = (((l + r) as f64 / 2.0 - wl as f64) / ww * 1000.0)
            .round()
            .clamp(0.0, 1000.0) as i32;
        let cy = (((t + b) as f64 / 2.0 - wt as f64) / wh * 1000.0)
            .round()
            .clamp(0.0, 1000.0) as i32;

        // Quantize center slightly to collapse duplicate overlay wrappers.
        let key = (tag.to_string(), clean_name.clone(), cx / 6, cy / 6);
        if !seen.insert(key) {
            continue;
        }
        if is_interactive {
            interactive_count += 1;
        }
        if !clean_name.is_empty() {
            named_count += 1;
        }
        let esc_name = xml_escape(&clean_name);
        if node.is_password {
            lines.push(format!(r#"  <password id="e{id_counter}" xy="{cx},{cy}" redacted="true" />"#));
        } else if clean_name.is_empty() {
            lines.push(format!("  <{tag} id=\"e{id_counter}\" xy=\"{cx},{cy}\" />"));
        } else {
            lines.push(format!(
                "  <{tag} id=\"e{id_counter}\" xy=\"{cx},{cy}\">{esc_name}</{tag}>"
            ));
        }
        id_counter += 1;
    }

    let kept = lines.len();
    let score_raw = (interactive_count as f64 / 12.0).min(0.6)
        + (named_count as f64 / 24.0).min(0.4);
    let quality_score = (score_raw * 100.0).round() / 100.0;
    let fallback = if quality_score < 0.35 {
        "L1_sheet_or_L3_vision"
    } else {
        "none"
    };

    let html = format!(
        "<screen app=\"{}\" title=\"{}\" mode=\"L2_UIA\" nodes=\"{}\">\n{}\n</screen>",
        xml_escape(app),
        xml_escape(title),
        kept,
        lines.join("\n")
    );

    json!({
        "ok": true,
        "status": "ok",
        "mode": "L2_UIA",
        "node_count": kept,
        "interactive_count": interactive_count,
        "named_count": named_count,
        "quality_score": quality_score,
        "recommended_fallback": fallback,
        "pseudo_html": html,
    })
}

fn slow_blacklist() -> &'static Mutex<HashMap<isize, Instant>> {
    static MAP: OnceLock<Mutex<HashMap<isize, Instant>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn is_hwnd_blacklisted(hwnd: isize) -> bool {
    let mut map = match slow_blacklist().lock() {
        Ok(m) => m,
        Err(_) => return false,
    };
    if let Some(&until) = map.get(&hwnd) {
        if Instant::now() < until {
            return true;
        }
        map.remove(&hwnd);
    }
    false
}

fn blacklist_hwnd(hwnd: isize) {
    if let Ok(mut map) = slow_blacklist().lock() {
        map.insert(hwnd, Instant::now() + Duration::from_secs(SLOW_BLACKLIST_SECS));
    }
}

#[cfg(windows)]
pub fn inspect_window_pseudo_html(hwnd_opt: Option<isize>, max_nodes: usize, gate: &ActionGate) -> Value {
    use crate::win32_desktop::get_window_info;
    use std::sync::mpsc;

    let t0 = Instant::now();
    let info = match get_window_info(hwnd_opt) {
        Some(i) => i,
        None => {
            return json!({
                "ok": false,
                "status": "window_not_found",
                "message": "找不到目标窗口",
            });
        }
    };

    // Enforce privacy blacklist and hard WeChat/Feishu UIA redline BEFORE any COM/UIA call.
    if is_uia_forbidden_process(&info.process_name) {
        return json!({
            "ok": false,
            "status": "uia_forbidden_process",
            "process_name": info.process_name,
            "recommended_fallback": "L3_vision",
            "message": format!("安全红线：{} 永久禁止 UIA 树遍历，请改用截图视觉（L3）。", info.process_name),
        });
    }
    if let Some(reason) = gate.is_privacy_blacklisted(&info.process_name, &info.title) {
        return json!({
            "ok": false,
            "status": "privacy_blacklist",
            "process_name": info.process_name,
            "message": reason,
        });
    }
    if is_hwnd_blacklisted(info.hwnd) {
        return json!({
            "ok": false,
            "status": "uia_slow_blacklisted",
            "process_name": info.process_name,
            "recommended_fallback": "L1_sheet_or_L3_vision",
            "message": "该窗口此前 UIA 查询超时，已在 60 秒断路器冷却中，请直接走 L1/L3。",
        });
    }

    let target_hwnd = info.hwnd;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = collect_uia_nodes_win32(target_hwnd, MAX_DESCENDANTS_FETCH);
        let _ = tx.send(res);
    });

    match rx.recv_timeout(Duration::from_millis(UIA_HARD_TIMEOUT_MS)) {
        Ok(Ok(nodes)) => {
            let mut out = build_pseudo_html(&info.process_name, &info.title, info.bbox(), &nodes, max_nodes);
            if let Some(obj) = out.as_object_mut() {
                obj.insert("hwnd".into(), json!(info.hwnd));
                obj.insert("process_name".into(), json!(info.process_name));
                obj.insert("title".into(), json!(info.title));
                obj.insert("raw_nodes_scanned".into(), json!(nodes.len()));
                obj.insert("duration_ms".into(), json!(t0.elapsed().as_millis() as u64));
            }
            out
        }
        Ok(Err(err)) => json!({
            "ok": false,
            "status": "uia_error",
            "hwnd": info.hwnd,
            "process_name": info.process_name,
            "recommended_fallback": "L1_sheet_or_L3_vision",
            "message": err,
            "duration_ms": t0.elapsed().as_millis() as u64,
        }),
        Err(_) => {
            blacklist_hwnd(info.hwnd);
            json!({
                "ok": false,
                "status": "uia_timeout",
                "hwnd": info.hwnd,
                "process_name": info.process_name,
                "recommended_fallback": "L1_sheet_or_L3_vision",
                "message": format!("UIA 遍历超过 {}ms，已拉黑该窗口 60 秒，请改用 L1/L3。", UIA_HARD_TIMEOUT_MS),
                "duration_ms": t0.elapsed().as_millis() as u64,
            })
        }
    }
}

#[cfg(windows)]
fn collect_uia_nodes_win32(hwnd_val: isize, cap: usize) -> Result<Vec<RawUiaNode>, String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_BoundingRectanglePropertyId,
        UIA_ControlTypePropertyId, UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId, UIA_NamePropertyId,
    };

    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let should_uninit = hr.is_ok();
        let result = (|| -> Result<Vec<RawUiaNode>, String> {
            let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("CoCreateInstance(CUIAutomation) failed: {e}"))?;
            let root = automation
                .ElementFromHandle(HWND(hwnd_val as *mut _))
                .map_err(|e| format!("ElementFromHandle failed: {e}"))?;
            let cond = automation
                .CreateTrueCondition()
                .map_err(|e| format!("CreateTrueCondition failed: {e}"))?;
            let cache_req = automation
                .CreateCacheRequest()
                .map_err(|e| format!("CreateCacheRequest failed: {e}"))?;
            let _ = cache_req.AddProperty(UIA_ControlTypePropertyId);
            let _ = cache_req.AddProperty(UIA_NamePropertyId);
            cache_req.AddProperty(UIA_IsPasswordPropertyId)
                .map_err(|e| format!("Cannot cache UIA password flag: {e}"))?;
            let _ = cache_req.AddProperty(UIA_IsOffscreenPropertyId);
            let _ = cache_req.AddProperty(UIA_BoundingRectanglePropertyId);

            let arr = root
                .FindAllBuildCache(TreeScope_Descendants, &cond, &cache_req)
                .map_err(|e| format!("FindAllBuildCache failed: {e}"))?;
            let len = arr.Length().unwrap_or(0).max(0) as usize;
            let take = len.min(cap);
            let mut out = Vec::with_capacity(take);
            for i in 0..take {
                if let Ok(el) = arr.GetElement(i as i32) {
                    let ctype = el.CachedControlType().map(|c| c.0).unwrap_or(0);
                    // Fail closed if a provider cannot return the cached password flag.
                    let is_password = el.CachedIsPassword().map(|b| b.as_bool()).unwrap_or(true);
                    let name = if is_password {
                        String::new()
                    } else {
                        el.CachedName().map(|b| b.to_string()).unwrap_or_default()
                    };
                    let off = el
                        .CachedIsOffscreen()
                        .map(|b| b.as_bool())
                        .unwrap_or(false);
                    let rect = match el.CachedBoundingRectangle() {
                        Ok(r) => (r.left, r.top, r.right, r.bottom),
                        Err(_) => (0, 0, 0, 0),
                    };
                    out.push(RawUiaNode {
                        control_type_id: ctype,
                        name,
                        rect,
                        is_offscreen: off,
                        is_password,
                    });
                }
            }
            Ok(out)
        })();
        if should_uninit {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(windows))]
pub fn inspect_window_pseudo_html(_hwnd_opt: Option<isize>, _max_nodes: usize, _gate: &ActionGate) -> Value {
    json!({ "ok": false, "status": "unsupported_platform" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uia_hard_excludes_wechat_and_feishu() {
        for proc_name in [
            "Weixin.exe",
            "weixin.exe",
            "WeChat.exe",
            "WeChatAppEx.exe",
            "Feishu.exe",
            "lark.exe",
        ] {
            assert!(is_uia_forbidden_process(proc_name), "must forbid {proc_name}");
        }
        assert!(!is_uia_forbidden_process("notepad.exe"));
        assert!(!is_uia_forbidden_process("msedge.exe"));
    }

    #[test]
    fn password_is_geometry_only_even_with_a_provider_supplied_name() {
        let nodes = [RawUiaNode {
            control_type_id: 50004,
            name: "private <value> & label".into(),
            rect: (100, 100, 300, 200),
            is_offscreen: false,
            is_password: true,
        }];
        let result = build_pseudo_html("app", "form", (0, 0, 1000, 1000), &nodes, 10);
        assert_eq!(result["pseudo_html"].as_str().unwrap().lines().nth(1).unwrap().trim(),
            r#"<password id="e1" xy="200,150" redacted="true" />"#);
        assert!(!result.to_string().contains("private"));
    }

    #[test]
    fn build_pseudo_html_prunes_containers_and_scores_quality() {
        let nodes = vec![
            RawUiaNode {
                control_type_id: 50033, // Pane, empty -> pruned
                name: "".into(),
                rect: (0, 0, 1000, 800),
                is_password: false,
                is_offscreen: false,
            },
            RawUiaNode {
                control_type_id: 50000, // Button, offscreen -> pruned
                name: "隐藏".into(),
                rect: (10, 10, 80, 40),
                is_password: false,
                is_offscreen: true,
            },
            RawUiaNode {
                control_type_id: 50000, // Button
                name: "保存 & 退出".into(),
                rect: (100, 100, 200, 140),
                is_password: false,
                is_offscreen: false,
            },
            RawUiaNode {
                control_type_id: 50004, // Edit
                name: "搜索框".into(),
                rect: (250, 100, 500, 140),
                is_password: false,
                is_offscreen: false,
            },
        ];
        let res = build_pseudo_html("notepad.exe", "测试<文档>", (0, 0, 1000, 800), &nodes, 80);
        assert_eq!(res["ok"], true);
        assert_eq!(res["node_count"], 2);
        assert_eq!(res["interactive_count"], 2);
        assert_eq!(res["recommended_fallback"], "L1_sheet_or_L3_vision");
        let html = res["pseudo_html"].as_str().unwrap();
        assert!(html.contains("&amp;"));
        assert!(html.contains("&lt;文档&gt;"));
        assert!(html.contains("<button id=\"e1\""));
        assert!(html.contains("<input id=\"e2\""));
        assert!(!html.contains("隐藏"));
    }
}
