//! Pure-Rust L2 UIA pseudo-HTML extractor with strict WeChat/Feishu hard exclusion,
//! `CacheRequest` batching, 500ms hard timeout, and 60s slow-window circuit breaker.

use crate::safety::ActionGate;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const UIA_HARD_TIMEOUT_MS: u64 = 500;
const SLOW_BLACKLIST_SECS: u64 = 60;
pub(crate) const MAX_DESCENDANTS_FETCH: usize = 400;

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

// A navigation button alone is not a login wall. Only page text or a dialog
// with an explicit demand, or a sign-in label next to a secret field, qualifies.
fn login_demand(kind: i32, label: &str) -> bool {
    matches!(kind, 50020 | 50026 | 50032) && matches!(
        label.trim().trim_end_matches(['。', '.', '！', '!']).to_ascii_lowercase().as_str(),
        "请登录" | "请先登录" | "请扫码登录" | "扫码登录" | "登录后继续" | "请登录后继续" |
        "登录后查看" | "请登录后查看" | "sign in to continue" | "please sign in" | "login required"
    )
}

fn browser_login_wall(nodes: &[RawUiaNode]) -> bool {
    let visible = || nodes.iter().filter(|n| !n.is_offscreen && n.rect.2 > n.rect.0 && n.rect.3 > n.rect.1);
    let secret = visible().any(|n| n.is_password);
    visible().any(|n| !n.is_password && (login_demand(n.control_type_id, &n.name)
        || secret && n.control_type_id == 50000 && matches!(
            n.name.trim().to_ascii_lowercase().as_str(), "登录" | "登陆" | "sign in" | "log in" | "login"
        )))
}

#[test]
fn browser_login_prompt_excludes_header_and_hidden_dialog() {
    let node = |kind, label: &str| RawUiaNode {
        control_type_id: kind, name: label.into(), rect: (1,1,80,20),
        is_offscreen:false, is_password:false
    };
    let button = node(50000, "登录");
    assert!(!browser_login_wall(std::slice::from_ref(&button)));
    let mut qr = node(50020, "请扫码登录");
    assert!(browser_login_wall(std::slice::from_ref(&qr)));
    qr.is_offscreen = true;
    assert!(!browser_login_wall(&[qr]));
    assert!(browser_login_wall(&[button, RawUiaNode { is_password:true, ..node(50004, "") }]));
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

    let mut value_redacted = false;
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
            value_redacted = true;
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
        "value_redacted": value_redacted,
    })
}

fn slow_blacklist() -> &'static Mutex<HashMap<(isize,u32), Instant>> {
    static MAP: OnceLock<Mutex<HashMap<(isize,u32), Instant>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn is_hwnd_blacklisted(hwnd: isize,pid:u32) -> bool {
    let mut map = match slow_blacklist().lock() {
        Ok(m) => m,
        Err(_) => return false,
    };
    if let Some(&until) = map.get(&(hwnd,pid)) {
        if Instant::now() < until {
            return true;
        }
        map.remove(&(hwnd,pid));
    }
    false
}

pub(crate) fn blacklist_hwnd(hwnd: isize,pid:u32) {
    if let Ok(mut map) = slow_blacklist().lock() {
        map.retain(|_,until| *until>Instant::now());
        map.insert((hwnd,pid), Instant::now() + Duration::from_secs(SLOW_BLACKLIST_SECS));
    }
}

#[cfg(windows)]
pub fn inspect_window_pseudo_html(hwnd_opt: Option<isize>, max_nodes: usize, gate: &ActionGate, scan:&mut crate::traversal::Scan, mode:Option<&str>) -> Value {
    use crate::win32_desktop::get_window_info;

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
    if is_hwnd_blacklisted(info.hwnd,info.pid) {
        return json!({
            "ok": false,
            "status": "uia_slow_blacklisted",
            "hwnd": info.hwnd,
            "pid": info.pid,
            "process_name": info.process_name,
            "recommended_fallback": "L1_sheet_or_L3_vision",
            "message": "该窗口的控件读取暂时处于冷却期，仍可使用已授权的窗口截图。",
        });
    }

    let scanning=mode.is_some();
    let read = |shallow,ms| {
        let hwnd=info.hwnd;
        let pid=info.pid;
        let (tx,rx)=std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move||{
            if get_window_info(Some(hwnd)).is_some_and(|w|w.pid==pid && !is_uia_forbidden_process(&w.process_name)){
                let mut ids=Vec::new();
                let _=tx.send(collect_uia_nodes_win32(hwnd, MAX_DESCENDANTS_FETCH,shallow,None,false,scanning.then_some(&mut ids)).map(|nodes|(nodes,ids)));
            }
        });
        rx.recv_timeout(Duration::from_millis(ms))
    };
    let mut result=read(false,UIA_HARD_TIMEOUT_MS);
    let shallow=result.is_err();
    if shallow {
        blacklist_hwnd(info.hwnd,info.pid);
        if get_window_info(Some(info.hwnd)).is_some_and(|w| w.pid==info.pid && w.title==info.title) {
            if let Ok(Ok(nodes))=read(true,200) {
                if !nodes.0.is_empty(){ result=Ok(Ok(nodes)); }
            }
        }
    }
    if !get_window_info(Some(info.hwnd)).is_some_and(|w| w.pid==info.pid && w.title==info.title) {
        return json!({"ok":false,"status":"target_changed"});
    }
    match result {
        Ok(Ok((nodes,ids))) => {
            if crate::hitl::browser_process(&info.process_name) && browser_login_wall(&nodes) {
                if let Some(task) = crate::hitl::current() {
                    return task.wait_for_login(info.hwnd, info.pid);
                }
            }
            let mut out = build_pseudo_html(&info.process_name, &info.title, info.bbox(), &nodes, max_nodes);
            if let Some(obj) = out.as_object_mut() {
                obj.insert("hwnd".into(), json!(info.hwnd));
                obj.insert("pid".into(), json!(info.pid));
                obj.insert("process_name".into(), json!(info.process_name));
                obj.insert("title".into(), json!(info.title));
                if let Some(mode)=mode{
                    let scope=crate::hitl::hash((info.hwnd,info.pid,&info.title));
                    let rows=nodes.iter().zip(ids).filter(|(node,_)|!node.is_password&&!node.is_offscreen&&matches!(node.control_type_id,50007|50029)&&node.rect.2>node.rect.0&&node.rect.3>node.rect.1)
                        .take(max_nodes).map(|(node,key)|crate::traversal::Row{key,strong:key!=0,control:json!({"rect":node.rect})}).collect();
                    obj.insert("scan".into(),scan.observe(mode,scope,None,rows,false));
                    obj.insert("task_summary".into(),scan.summary.clone());
                }
                obj.insert("uia_scope".into(),json!(if shallow {"children"}else{"descendants"}));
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
            json!({
                "ok": false,
                "status": "uia_timeout",
                "pid": info.pid,
                "hwnd": info.hwnd,
                "process_name": info.process_name,
                "recommended_fallback": "L1_sheet_or_L3_vision",
                "message": format!("读取窗口控件超过 {} 毫秒。已暂停该窗口的控件读取 60 秒，仍可使用已授权的窗口截图。", UIA_HARD_TIMEOUT_MS),
                "duration_ms": t0.elapsed().as_millis() as u64,
            })
        }
    }
}

#[cfg(windows)]
fn collect_uia_nodes_win32(
    hwnd_val: isize,
    cap: usize,
    shallow: bool,
    mut frame: Option<&mut crate::hitl::Frame>,
    browser: bool,
    mut shell_ids: Option<&mut Vec<u64>>,
) -> Result<Vec<RawUiaNode>, String> {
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
            use windows::Win32::UI::Accessibility::{
                IUIAutomationGridItemPattern, IUIAutomationValuePattern,
                UIA_AutomationIdPropertyId, UIA_GridItemPatternId, UIA_HasKeyboardFocusPropertyId,
                UIA_ValuePatternId,
            };
            let _ = cache_req.AddProperty(UIA_AutomationIdPropertyId);
            let _ = cache_req.AddProperty(UIA_HasKeyboardFocusPropertyId);
            if frame.is_none() || browser {
                let _ = cache_req.AddProperty(UIA_NamePropertyId);
            }
            cache_req
                .AddProperty(UIA_IsPasswordPropertyId)
                .map_err(|e| format!("Cannot cache UIA password flag: {e}"))?;
            let _ = cache_req.AddProperty(UIA_IsOffscreenPropertyId);
            let _ = cache_req.AddProperty(UIA_BoundingRectanglePropertyId);

            let arr = root
                .FindAllBuildCache(if shallow {windows::Win32::UI::Accessibility::TreeScope_Children} else {TreeScope_Descendants}, &cond, &cache_req)
                .map_err(|e| format!("FindAllBuildCache failed: {e}"))?;
            let len = arr.Length().unwrap_or(0).max(0) as usize;
            let take = len.min(cap);
            let mut out = Vec::with_capacity(take);
            for i in 0..take {
                if let Ok(el) = arr.GetElement(i as i32) {
                    let ctype = el.CachedControlType().map(|c| c.0).unwrap_or(0);
                    // Fail closed if a provider cannot return the cached password flag.
                    let is_password = el.CachedIsPassword().map(|b| b.as_bool()).unwrap_or(true);
                    let aid = el
                        .CachedAutomationId()
                        .map(|b| b.to_string())
                        .unwrap_or_default();
                    let is_password = is_password
                        || secret_hint(&aid)
                        || (matches!(ctype, 50004 | 50003)
                            && el
                                .CurrentHelpText()
                                .is_ok_and(|s| secret_hint(&s.to_string())));
                    if let Some(f) = frame.as_deref_mut() {
                        if el.CachedIsOffscreen().map(|v| v.as_bool()).unwrap_or(true) {
                            continue;
                        }
                        if is_password {
                            f.blocked = true;
                            f.sensitive = true;
                            continue;
                        }
                        if browser && matches!(ctype,50020|50026|50032)
                            && el.CachedName().is_ok_and(|n| login_demand(ctype,&n.to_string())) {
                            f.blocked = true;
                            f.sensitive = true;
                            f.login = true;
                            continue;
                        }
                        if ctype==50019 {
                            // Selected TabItem identity is part of the pause anchor. No tab labels leave this process.
                            use windows::Win32::UI::Accessibility::{IUIAutomationSelectionItemPattern,UIA_SelectionItemPatternId};
                            if el.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
                                .and_then(|p|p.CurrentIsSelected()).is_ok_and(|v|v.as_bool()){
                                f.page=crate::hitl::hash((f.page,&aid,el.CurrentName().map(|n|n.to_string()).unwrap_or_default()));
                            }
                            continue;
                        }
                        if !matches!(ctype, 50004 | 50029 | 50026 | 50025 | 50003) {
                            continue;
                        }
                        let focused = el.CachedHasKeyboardFocus().is_ok_and(|v| v.as_bool());
                        let grid = el
                            .GetCurrentPatternAs::<IUIAutomationGridItemPattern>(
                                UIA_GridItemPatternId,
                            )
                            .ok()
                            .and_then(|g| {
                                Some((
                                    usize::try_from(g.CurrentColumn().ok()?).ok()? + 1,
                                    usize::try_from(g.CurrentRow().ok()?).ok()? + 1,
                                ))
                            });
                        let key = if let Some((col, row)) = grid {
                            address(col, row)
                        } else if !aid.is_empty() {
                            format!("id:{}", crate::hitl::hash(&aid))
                        } else {
                            format!("node:{ctype}:{i}")
                        };
                        if let Ok(pattern) =
                            el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                        {
                            if let Ok(value) = pattern.CurrentValue() {
                                let value = value.to_string();
                                if let Some((col, row)) = grid {
                                    f.fields
                                        .insert(address(col, row), crate::hitl::hash(&value));
                                } else if let Some((col, row)) = crate::win32_desktop::cell_xy(&aid)
                                {
                                    digest_tsv(f, col, row, &value);
                                }
                                if grid.is_none() {
                                    f.fields.insert(key.clone(), crate::hitl::hash(&value));
                                }
                                if focused {
                                    f.focus = Some(key);
                                }
                            }
                        }
                        continue;
                    }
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
                    if let Some(ids) = shell_ids.as_deref_mut() {
                        ids.push(if is_password || aid.is_empty() { 0 } else { crate::hitl::hash(&aid) });
                    }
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
pub fn inspect_window_pseudo_html(_hwnd_opt: Option<isize>, _max_nodes: usize, _gate: &ActionGate, _scan:&mut crate::traversal::Scan, _mode:Option<&str>) -> Value {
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
        assert_eq!(result["value_redacted"], true);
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

#[cfg(windows)]
pub fn modal(hwnd: isize) -> bool {
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::IsWindowEnabled,
        WindowsAndMessaging::{GetLastActivePopup, IsWindowVisible},
    };
    unsafe {
        let popup = GetLastActivePopup(hwnd as _);
        IsWindowEnabled(hwnd as _) == 0
            && !popup.is_null()
            && popup as isize != hwnd
            && IsWindowVisible(popup) != 0
    }
}

pub(crate) fn address(mut col: usize, row: usize) -> String {
    let mut letters = String::new();
    while col != 0 {
        col -= 1;
        letters.insert(0, (b'A' + (col % 26) as u8) as char);
        col /= 26;
    }
    format!("{letters}{row}")
}

// A provider exposing a whole range as TSV must identify its first cell.
// Discard the source value immediately after deriving the in-memory fingerprints.
fn digest_tsv(frame: &mut crate::hitl::Frame, col: usize, row: usize, text: &str) {
    for (r, line) in text.split('\n').take(512).enumerate() {
        for (c, s) in line
            .trim_end_matches('\r')
            .split('\t')
            .take(256)
            .enumerate()
        {
            frame
                .fields
                .insert(address(col + c, row + r), crate::hitl::hash(s));
        }
    }
}
pub(crate) fn secret_hint(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "one-time",
        "otp",
        "passcode",
        "captcha",
        "verification",
        "securitycode",
        "验证码",
        "校验码",
        "密码",
        "口令",
    ]
    .iter()
    .any(|s| id.contains(s))
}

#[cfg(windows)]
pub fn handoff_frame(hwnd: isize, pid: u32, gate: &ActionGate) -> Option<crate::hitl::Frame> {
    use crate::hitl::{hash, Frame};
    let win = crate::win32_desktop::get_window_info(Some(hwnd))?;
    if pid == 0
        || win.pid != pid
        || win.process_name.is_empty()
        || is_uia_forbidden_process(&win.process_name)
        || is_hwnd_blacklisted(hwnd,pid)
    {
        return None;
    }
    let mut frame = Frame {
        page: hash(&win.title),
        ..Default::default()
    };
    let private = gate
        .is_privacy_blacklisted(&win.process_name, &win.title)
        .is_some()
        || secret_hint(&win.title);
    frame.login = crate::hitl::login_title(&win.process_name, &win.title);
    if frame.login || modal(hwnd) || private || win.is_elevated {
        frame.blocked = true;
        frame.sensitive = true;
        return Some(frame);
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let browser = crate::hitl::browser_process(&win.process_name);
    std::thread::spawn(move || {
        let observed = collect_uia_nodes_win32(hwnd, MAX_DESCENDANTS_FETCH, false, Some(&mut frame),browser,None);
        let _ = tx.send(observed.ok().map(|_| frame));
    });
    match rx.recv_timeout(std::time::Duration::from_millis(650)) {
        Ok(f) => f.filter(|_|crate::win32_desktop::get_window_info(Some(hwnd)).is_some_and(|w|w.pid==pid&&w.title==win.title)),
        Err(_) => {
            blacklist_hwnd(hwnd,pid);
            None
        }
    }
}
#[test]
fn tsv_fingerprints_use_real_coordinates() {
    let mut frame = crate::hitl::Frame::default();
    digest_tsv(&mut frame, 26, 7, "a\tb\r\nc\td");
    assert_eq!(frame.fields["AA8"], crate::hitl::hash("d"));
    assert!(secret_hint("one-time-code"));
}

/// Local-only geometry for the guide. Recheck identity before entering COM.
/// Only the focused, HWND-backed Edit provider. Never enumerate peers.
#[cfg(windows)]
pub(crate) fn focused_value(hwnd:isize,pid:u32,child:isize)->Option<Vec<u16>>{
    use windows::{core::Interface,Win32::{Foundation::HWND,
        System::Com::{CoCreateInstance,CoInitializeEx,CoUninitialize,CLSCTX_INPROC_SERVER,COINIT_MULTITHREADED},
        UI::Accessibility::{CUIAutomation8,IUIAutomation,IUIAutomation2,IUIAutomationValuePattern,
            UIA_ValuePatternId,UIA_EditControlTypeId}}};
    if is_hwnd_blacklisted(hwnd,pid){return None}
    let (tx,rx)=std::sync::mpsc::channel();
    std::thread::Builder::new().spawn(move ||unsafe{
        if CoInitializeEx(None,COINIT_MULTITHREADED).is_err(){return}
        let value=(||->Option<Vec<u16>>{
            let a:IUIAutomation=CoCreateInstance(&CUIAutomation8,None,CLSCTX_INPROC_SERVER).ok()?;
            let limits=a.cast::<IUIAutomation2>().ok()?;
            limits.SetConnectionTimeout(150).ok()?;
            limits.SetTransactionTimeout(150).ok()?;
            let w=crate::win32_desktop::get_window_info(Some(hwnd))?;
            if w.pid!=pid || !w.is_foreground || !root_eligible(&w.process_name,&w.title) {return None}
            let el=a.ElementFromHandle(HWND(child as *mut _)).ok()?;
            if el.CurrentProcessId().ok()? as u32!=pid || el.CurrentNativeWindowHandle().ok()?.0 as isize!=child ||
                el.CurrentControlType().ok()?!=UIA_EditControlTypeId ||
                el.CurrentIsPassword().ok()?.as_bool() || el.CurrentIsOffscreen().ok()?.as_bool() ||
                !el.CurrentHasKeyboardFocus().ok()?.as_bool() || !el.CurrentIsEnabled().ok()?.as_bool() ||
                secret_hint(&el.CurrentAutomationId().ok()?.to_string()) ||
                secret_hint(&el.CurrentHelpText().ok()?.to_string()) ||
                secret_hint(&el.CurrentName().ok()?.to_string()) {return None}
            let p=el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok()?;
            if p.CurrentIsReadOnly().ok()?.as_bool() || !el.CurrentHasKeyboardFocus().ok()?.as_bool()
                || el.CurrentIsPassword().ok()?.as_bool(){return None}
            let value=p.CurrentValue().ok()?;
            (value.len()<=8192).then(||value.to_vec())
        })();
        CoUninitialize();
        let _=tx.send(value);
    }).ok()?;
    match rx.recv_timeout(Duration::from_millis(UIA_HARD_TIMEOUT_MS)){
        Ok(v)=>v,
        Err(_)=>{blacklist_hwnd(hwnd,pid);None}
    }
}

#[cfg(windows)]
pub(crate) fn guide_nodes(hwnd:isize,pid:u32,gate:&ActionGate)->Option<Vec<RawUiaNode>> {
    let w=crate::win32_desktop::get_window_info(Some(hwnd))?;
    if w.pid!=pid || is_hwnd_blacklisted(hwnd,pid) || is_uia_forbidden_process(&w.process_name)
        || gate.is_privacy_blacklisted(&w.process_name,&w.title).is_some(){return None}
    let (tx,rx)=std::sync::mpsc::channel();
    std::thread::spawn(move ||{
        let _=tx.send(collect_uia_nodes_win32(hwnd,MAX_DESCENDANTS_FETCH,false,None,false,None));
    });
    match rx.recv_timeout(Duration::from_millis(UIA_HARD_TIMEOUT_MS)){
        Ok(result)=>result.ok(),
        Err(_)=>{blacklist_hwnd(hwnd,pid);None}
    }
}

/// Explorer task buttons only. No shell labels leave this process.
#[cfg(windows)]
pub(crate) fn shell_nodes(hwnd:isize,pid:u32)->Option<Vec<(RawUiaNode,u64)>>{
    let (tx,rx)=std::sync::mpsc::sync_channel(1);
    let _=std::thread::Builder::new().name("taskbar-uia".into()).spawn(move||{
        if crate::win32_desktop::get_window_info(Some(hwnd)).is_some_and(|w| w.pid==pid && w.process_name.eq_ignore_ascii_case("explorer.exe")) {
            let mut ids=Vec::new();
            let nodes=collect_uia_nodes_win32(hwnd,400,false,None,false,Some(&mut ids));
            let _=tx.send(nodes.map(|v|v.into_iter().zip(ids).collect()));
        }
    });
    rx.recv_timeout(Duration::from_millis(550)).ok()?.ok()
}

#[test]
fn cooldown_is_window_and_process_local(){
    blacklist_hwnd(-91,111);
    assert!(is_hwnd_blacklisted(-91,111));
    assert!(!is_hwnd_blacklisted(-91,112));
    assert!(!is_hwnd_blacklisted(-92,111));
}

#[cfg(windows)]
fn root_eligible(process:&str, title:&str)->bool {
    !is_uia_forbidden_process(process) && !secret_hint(title) &&
        !crate::hitl::login_title(process,title)
}
#[cfg(windows)]
#[test]
fn rc3_root_focus_exclusions(){
    for process in ["Weixin.exe","WeChat.exe","Feishu.exe","Lark.exe"] {
        assert!(!root_eligible(process,"ordinary window"));
    }
    assert!(!root_eligible("demo.exe","password"));
    assert!(root_eligible("demo.exe","document"));
}

/// Synchronous on the input thread. Return whether a focus request was
/// attempted, never whether it worked. No detached worker can focus later.
#[cfg(windows)]
pub(crate) fn try_root_activation(w:&crate::win32_desktop::WindowInfo,
                                  valid:&dyn Fn()->bool)->bool {
    use windows::{core::Interface,Win32::{
        Foundation::HWND,System::Com::{CoCreateInstance,CoInitializeEx,CoUninitialize,
        CLSCTX_INPROC_SERVER,COINIT_MULTITHREADED},
        UI::Accessibility::{CUIAutomation8,IUIAutomation,IUIAutomation2}}};
    // The slow-tree circuit breaker is specific to reading controls. No tree
    // access or text here, even when the provider previously timed out.
    if !root_eligible(&w.process_name,&w.title) || w.is_elevated || !valid() {return false}
    let Some(_lease)=crate::input_guard::INPUT.enter() else{return false};
    unsafe {
        if CoInitializeEx(None,COINIT_MULTITHREADED).is_err(){return false}
        let attempted=(||->Option<()>{
            let a:IUIAutomation=CoCreateInstance(&CUIAutomation8,None,CLSCTX_INPROC_SERVER).ok()?;
            let timeouts=a.cast::<IUIAutomation2>().ok()?;
            timeouts.SetConnectionTimeout(400).ok()?;
            timeouts.SetTransactionTimeout(400).ok()?;
            if !valid(){return None}
            let root=a.ElementFromHandle(HWND(w.hwnd as *mut _)).ok()?;
            if root.CurrentProcessId().ok()? as u32!=w.pid ||
                root.CurrentNativeWindowHandle().ok()?.0 as isize!=w.hwnd ||
                !root.CurrentIsEnabled().ok()?.as_bool() || root.CurrentIsPassword().ok()?.as_bool() ||
                !valid(){return None}
            let _=root.SetFocus();
            Some(())
        })();
        CoUninitialize();
        attempted.is_some()
    }
}
