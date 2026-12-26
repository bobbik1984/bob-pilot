//! No guessed coordinates, keyboard shortcuts or synthetic Alt. Resolve the shell's current layout.
use super::*;
use crate::uia_html::RawUiaNode;
type Rect = (i32, i32, i32, i32);
fn monitor(w: &WindowInfo) -> isize {
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
    // MonitorFromWindow uses pre-minimize bounds for iconic windows.
    unsafe { MonitorFromWindow(w.hwnd as _, MONITOR_DEFAULTTONEAREST) as isize }
}
fn shell_dpi(s: &WindowInfo) -> u32 {
    unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(s.hwnd as _).max(96) }
}
fn edge_point((l, t, r, b): Rect, edge: u32) -> Option<(i32, i32)> {
    if r <= l || b <= t {
        return None;
    }
    let (x, y) = center((l, t, r, b));
    match edge {
        0 => Some((l, y)),
        1 => Some((x, t)),
        2 => Some((r - 1, y)),
        3 => Some((x, b - 1)),
        _ => None,
    }
}
fn auto_edge(s: &WindowInfo) -> Option<(i32, i32)> {
    use windows_sys::Win32::{Graphics::Gdi::*, UI::Shell::*};
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as _;
        if GetMonitorInfoW(monitor(s) as _, &mut info) == 0 {
            return None;
        }
        let m = info.rcMonitor;
        for edge in [ABE_BOTTOM, ABE_TOP, ABE_LEFT, ABE_RIGHT] {
            let mut bar = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as _,
                rc: m,
                uEdge: edge,
                ..std::mem::zeroed()
            };
            if SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut bar) as isize == s.hwnd {
                return edge_point((m.left, m.top, m.right, m.bottom), edge);
            }
        }
    }
    None
}
fn shell_allowed(gate: &ActionGate, s: &WindowInfo) -> bool {
    gate.evaluate(
        &ActionRequest {
            channel: "desktop".into(),
            action: "desktop_click".into(),
            origin_or_process: s.process_name.clone(),
            window_title: s.title.clone(),
            ..Default::default()
        },
        false,
    )
    .allowed
}

fn stable_exposure(previous: Option<Rect>, current: Rect, visible: bool, same_edge: bool) -> bool {
    previous == Some(current) && visible && same_edge
}
fn reveal(
    s: &WindowInfo,
    w: &WindowInfo,
    old: isize,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
    trace: &mut Value,
    pointer: &mut Handoff<'_>,
) -> Result<Option<(WindowInfo, Hit)>, String> {
    let Some(edge) = auto_edge(s) else {
        return Ok(None);
    };
    let _lease = crate::input_guard::INPUT.enter().ok_or("cancelled")?;
    let origin = get_cursor_pos();
    let tick = input_tick().ok_or("input_failed")?;
    let guard = |point| -> Result<(), String> {
        wait_for_user_idle(ks, cancel, 0)?;
        check_calm_guard(point, old, ks)?;
        if get_cursor_pos() != point || input_tick() != Some(tick) {
            return Err("human_takeover".into());
        }
        if !matches_now(w) || !matches_now(s) {
            return Err("target_changed".into());
        }
        Ok(())
    };
    guard(origin)?;
    pointer.jump(origin, edge)?;
    trace["auto_hide_hover"] = json!(true);
    let start = Instant::now();
    let mut last = None;
    while start.elapsed() < Duration::from_millis(900) {
        std::thread::sleep(Duration::from_millis(45));
        guard(edge)?;
        let current = get_window_info(Some(s.hwnd)).ok_or("target_changed")?;
        let rect = current.bbox();
        let (x, y) = center(rect);
        if stable_exposure(
            last,
            rect,
            on_shell(&current, x, y),
            auto_edge(&current) == Some(edge),
        ) {
            if let Some(hit) = find(&current, w, false) {
                guard(edge)?;
                return Ok(Some((current, hit)));
            }
        }
        last = Some(rect);
    }
    guard(edge)?;
    Ok(None)
}
fn shell_class(hwnd: isize, preview: bool) -> bool {
    let mut buf = [0u16; 96];
    let n = unsafe { GetClassNameW(hwnd as _, buf.as_mut_ptr(), buf.len() as i32) };
    let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
    if preview {
        matches!(
            class.as_str(),
            "TaskListThumbnailWnd" | "XamlExplorerHostIslandWindow"
        )
    } else {
        matches!(class.as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }
}

// Explorer can assign focus before a flyout is visible in EnumWindows. This
// check only qualifies transition samples. Clicks still need live visible UIA.
fn preview_owner(hwnd: isize, pid: u32, screen: isize) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
    let mut owner = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd as _, &mut owner);
    }
    owner != 0
        && owner == pid
        && shell_class(hwnd, true)
        && unsafe { MonitorFromWindow(hwnd as _, MONITOR_DEFAULTTONEAREST) as isize } == screen
}

fn shells(preview: bool) -> Vec<WindowInfo> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> BOOL {
        let (preview, out) = &mut *(param as *mut (bool, Vec<WindowInfo>));
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let hit = shell_class(hwnd as isize, *preview);
        if hit {
            if let Some(w) = get_window_info(Some(hwnd as isize))
                .filter(|w| w.process_name.eq_ignore_ascii_case("explorer.exe") && !w.is_elevated)
            {
                out.push(w)
            }
        }
        1
    }
    let mut state = (preview, Vec::<WindowInfo>::new());
    unsafe {
        EnumWindows(Some(visit), &mut state as *mut _ as _);
    }
    state.1
}
fn label(name: &str, title: &str, exe: &str, preview: bool) -> bool {
    let name = name.trim().to_lowercase();
    let title = title.trim().to_lowercase();
    if name.is_empty() || title.is_empty() {
        return false;
    }
    if preview {
        return name == title;
    }
    let app = name.split([',', '，', '\n']).next().unwrap_or("").trim();
    // Explorer also uses "App - 1 running window". Strip only the exact
    // shell count suffix, never an arbitrary document or profile suffix.
    let app = [" - ", " – ", " — "].iter().find_map(|sep|{
        let (prefix,tail)=app.rsplit_once(sep)?;
        let (n,unit)=tail.split_once(' ')?;
        if n.is_empty() || !n.bytes().all(|b|b.is_ascii_digit()) {return None}
        let count=n.parse::<usize>().ok()?;
        (matches!((count,unit),(1,"running window")|(2..,"running windows")|
            (1..,"个正在运行的窗口"|"个窗口"))).then(||prefix.trim())
    }).unwrap_or(app);
    let exe = exe.to_lowercase();
    let stem = exe.trim_end_matches(".exe");
    let version = app.strip_prefix(&title).unwrap_or("").trim();
    let wechat = matches!(stem, "weixin"|"wechat") && matches!(app, "微信"|"wechat"|"weixin");
    wechat || app == title
        || app == stem
        || (title.chars().count() >= 3
            && version.contains('.')
            && version.chars().all(|c| c.is_ascii_digit() || c == '.'))
}
fn center((l, t, r, b): Rect) -> (i32, i32) {
    (l + (r - l) / 2, t + (b - t) / 2)
}
fn candidate(n: &RawUiaNode, area: Rect, preview: bool, dpi: u32) -> bool {
    let (l, t, r, b) = n.rect;
    let pixels = |dip: i32| (dip * dpi.clamp(96, 480) as i32 + 48) / 96;
    !n.is_password
        && !n.is_offscreen
        && l >= area.0
        && t >= area.1
        && r <= area.2
        && b <= area.3
        && r - l >= pixels(24)
        && b - t >= pixels(24)
        && r - l <= pixels(640)
        && b - t <= pixels(500)
        && if preview {
            r - l >= pixels(65)
                && b - t >= pixels(40)
                && matches!(n.control_type_id, 50000 | 50007 | 50025 | 50026 | 50033)
        } else {
            matches!(n.control_type_id, 50000 | 50007 | 50011 | 50019)
        }
}
fn unique(mut choices: Vec<Rect>) -> Option<Rect> {
    choices.sort_unstable();
    choices.dedup();
    (choices.len() == 1).then(|| choices[0])
}
#[derive(PartialEq, Eq)]
struct Hit {
    rect: Rect,
    icon: bool,
    id: u64,
}
fn find(shell: &WindowInfo, w: &WindowInfo, preview: bool) -> Option<Hit> {
    let dpi = shell_dpi(shell);
    let nodes = crate::uia_html::shell_nodes(shell.hwnd, shell.pid)?;
    let buttons: Vec<_> = nodes
        .iter()
        .filter(|(n, _)| candidate(n, shell.bbox(), preview, dpi))
        .collect();
    let named: Vec<_> = buttons
        .iter()
        .filter(|(n, _)| label(&n.name, &w.title, &w.process_name, preview))
        .map(|(n, _)| n.rect)
        .collect();
    let hit = |rect, icon| {
        let (x, y) = center(rect);
        if !on_shell(shell, x, y) {
            return None;
        }
        buttons
            .iter()
            .find(|(n, _)| n.rect == rect)
            .map(|(_, id)| Hit {
                rect,
                icon,
                id: *id,
            })
    };
    if !named.is_empty() || preview {
        return unique(named).and_then(|rect| hit(rect, false));
    }
    // Protected clients require a unique named Explorer button, no icon probing.
    if crate::uia_html::is_uia_forbidden_process(&w.process_name) {return None;}
    let template = icon(w.hwnd)?;
    let mut hits = Vec::new();
    let (l, t, r, b) = shell.bbox();
    if r <= l || b <= t || (r - l) as i64 * (b - t) as i64 > 4_000_000 {
        return None;
    }
    let (stride, _, bar) = capture_rect_rgb(l, t, r - l, b - t).ok()?;
    for (n, _) in &buttons {
        let (x, y) = center(n.rect);
        if !on_shell(shell, x, y) {
            continue;
        }
        let edge = (n.rect.2 - n.rect.0).min(n.rect.3 - n.rect.1).min(160);
        let mut rgb = Vec::with_capacity((edge * edge * 3) as usize);
        for row in 0..edge {
            let pos = ((y - t - edge / 2 + row) as usize * stride as usize
                + (x - l - edge / 2) as usize)
                * 3;
            rgb.extend_from_slice(bar.get(pos..pos + edge as usize * 3)?);
        }
        if logo_matches(&template, &rgb, edge as usize) {
            hits.push(n.rect)
        }
    }
    unique(hits).and_then(|rect| hit(rect, true))
}
fn same_hit(shell: &WindowInfo, w: &WindowInfo, hit: &Hit, preview: bool) -> bool {
    // Hover changes the icon rendering. Verify the unique automation identity
    // at the same rectangle instead of comparing hover pixels with a static icon.
    if hit.icon && hit.id != 0 {
        let dpi = shell_dpi(shell);
        let Some(nodes) = crate::uia_html::shell_nodes(shell.hwnd, shell.pid) else {
            return false;
        };
        return unique(
            nodes
                .iter()
                .filter(|(n, id)| *id == hit.id && candidate(n, shell.bbox(), preview, dpi))
                .map(|(n, _)| n.rect)
                .collect(),
        ) == Some(hit.rect);
    }
    find(shell, w, preview).as_ref() == Some(hit)
}
fn on_shell(shell: &WindowInfo, x: i32, y: i32) -> bool {
    get_window_at_point(x, y).is_some_and(|s| s.hwnd == shell.hwnd && s.pid == shell.pid)
}
fn click(
    shell: &WindowInfo,
    w: &WindowInfo,
    hit: &Hit,
    preview: bool,
    old: isize,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
    pointer: &mut Handoff<'_>,
) -> Result<(), String> {
    let (x, y) = norm_to_screen_pixel(hit.rect, 500.0, 500.0);
    let valid = || {
        foreground() == old
            && matches_now(w)
            && matches_now(shell)
            && eligible(w,&ks.input_gate())
            && !cancel.is_some_and(|c| c.load(Ordering::Acquire))
            && on_shell(shell, x, y)
            && same_hit(shell, w, hit, preview)
            && on_shell(shell, x, y)
            && matches_now(w)
    };
    wait_for_user_idle(ks, cancel, 0)?;
    let res = click_with_pointer(
        old,
        hit.rect,
        500.,
        500.,
        "left",
        false,
        ks,
        cancel,
        Some(&valid),
        pointer,
    );
    if res["ok"] != true {
        return Err(res["status"].as_str().unwrap_or("input_failed").to_owned());
    }
    Ok(())
}
pub(super) fn activate(
    w: &WindowInfo,
    prev: isize,
    gate: &ActionGate,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
    trace: &mut Value,
) -> Result<bool, String> {
    // Only Explorer's taskbar / preview is inspected and clicked. The app
    // remains subject to focus policy, never to an in-app click grant.
    if !eligible(w,gate) || gate.check_control_mode("desktop_click").is_some() {
        return Err("denied".into());
    }
    let windows = list_windows(gate, 100);
    if windows
        .iter()
        .any(|v| v.hwnd != w.hwnd && v.title == w.title && v.process_name == w.process_name)
    {
        trace["shell_result"] = json!("ambiguous_title");
        return Ok(false);
    }
    let mut pointer = Handoff::new(ks, cancel);
    let mut parent = None;
    let mut old = prev;
    for preview in [false, true] {
        if settled(w) {
            return Ok(true);
        }
        if old == 0 || foreground() != old {
            return Err("focus_lost".into());
        }
        let mut options = shells(preview);
        let preferred = monitor(w);
        options.retain(|s| {
            shell_allowed(gate, s) && parent.is_none_or(|pair| pair == (s.pid, monitor(s)))
        });
        options.sort_by_key(|s| monitor(s) != preferred);
        let mut hits = options
            .iter()
            .filter_map(|s| find(s, w, preview).map(|h| (s.clone(), h)));
        let mut choice = hits.next();
        if preview && hits.next().is_some() {
            trace["shell_result"] = json!("ambiguous_preview");
            return Ok(false);
        }
        if !preview && choice.is_none() {
            if let Some(s) = options.iter().find(|s| auto_edge(s).is_some()) {
                choice = reveal(s, w, old, ks, cancel, trace, &mut pointer)?;
            }
        }
        let Some((shell, hit)) = choice else {
            trace["shell_result"] = json!(if preview {
                "no_unique_preview"
            } else {
                "no_unique_button"
            });
            return Ok(false);
        };
        if !preview {
            parent = Some((shell.pid, monitor(&shell)));
            trace["taskbar_dpi"] = json!(shell_dpi(&shell));
            trace["target_monitor"] = json!(monitor(&shell) == preferred);
        }
        trace["method"] = json!(if preview {
            "taskbar_thumbnail"
        } else if hit.icon {
            "taskbar_logo"
        } else {
            "taskbar_label"
        });
        if let Err(e) = click(&shell, w, &hit, preview, old, ks, cancel, &mut pointer) {
            if e == "guide_target_changed" {
                trace["shell_result"] = json!(if preview {
                    "thumbnail_recheck_failed"
                } else {
                    "button_recheck_failed"
                });
                return Err("target_changed".into());
            }
            return Err(e);
        }
        trace["completed_inputs"] = json!(if preview { 4 } else { 2 });
        // Explorer can briefly reactivate the original app while dismissing its
        // thumbnail flyout. Observe only: a transient frame is neither success
        // nor permission to send another click. A foreign foreground latches
        // the no-more-input condition; a real user event still stops immediately.
        let start = Instant::now();
        let mut observation = Observation::default();
        let screen = monitor(&shell);
        let expected = |fg: isize| {
            fg == 0
                || fg == old
                || fg == shell.hwnd
                || fg == w.hwnd
                || (preview && fg == prev)
                || preview_owner(fg, shell.pid, screen)
        };
        let mut stable_preview = Observation::default();
        let mut last_fg = 0;
        while start.elapsed() < Duration::from_millis(850) {
            observation.check_activity(ks, cancel, expected)?;
            let fg = foreground();
            let allowed = expected(fg);
            let confirmed = observation.sample(fg == w.hwnd && settled(w), allowed);
            if confirmed {
                if observation.foreign {
                    trace["shell_result"] = json!("settled_after_transition");
                }
                return Ok(true);
            }
            // A group flyout can disappear while waiting out the entire
            // single-window timeout. Only advance to read-only discovery
            // after the same registered preview owns three samples.
            if !preview && !observation.foreign {
                let visible = fg != 0
                    && preview_owner(fg, shell.pid, screen)
                    && unsafe { IsWindowVisible(fg as _) != 0 };
                if stable_preview.sample(visible && fg == last_fg, true)
                    && start.elapsed() >= Duration::from_millis(220)
                {
                    break;
                }
                last_fg = fg;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        let next = foreground();
        if observation.foreign || !expected(next) || next == 0 {
            trace["shell_result"] = json!("unexpected_foreground");
            return Err("focus_lost".into());
        }
        if next == w.hwnd || preview {
            return Ok(false);
        }
        old = next;
    }
    Ok(false)
}

fn icon(hwnd: isize) -> Option<Vec<u8>> {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        let mut handle = 0usize;
        SendMessageTimeoutW(
            hwnd as _,
            WM_GETICON,
            ICON_BIG as _,
            0,
            SMTO_ABORTIFHUNG,
            80,
            &mut handle,
        );
        if handle == 0 {
            handle = GetClassLongPtrW(hwnd as _, GCLP_HICON)
        }
        if handle == 0 {
            return None;
        }
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return None;
        }
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as _;
        info.bmiHeader.biWidth = 32;
        info.bmiHeader.biHeight = -32;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(
            dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        let mut pixels = None;
        if !bmp.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bmp);
            std::ptr::write_bytes(bits.cast::<u8>(), 0, 4096);
            if DrawIconEx(
                dc,
                0,
                0,
                handle as _,
                32,
                32,
                0,
                std::ptr::null_mut(),
                DI_NORMAL,
            ) != 0
            {
                GdiFlush();
                pixels = Some(std::slice::from_raw_parts(bits.cast::<u8>(), 4096).to_vec());
            }
            SelectObject(dc, old);
        }
        if !bmp.is_null() {
            DeleteObject(bmp);
        }
        DeleteDC(dc);
        pixels
    }
}
fn logo_matches(bgra: &[u8], rgb: &[u8], edge: usize) -> bool {
    if bgra.len() != 4096 || !(24..=160).contains(&edge) || rgb.len() != edge * edge * 3 {
        return false;
    }
    for size in (16..=edge.min(128)).step_by(2) {
        let mut samples = 0;
        let mut matches = 0;
        let mut colors = std::collections::HashSet::new();
        for y in 0..size {
            for x in 0..size {
                let a = ((y * 32 / size) * 32 + x * 32 / size) * 4;
                if bgra[a + 3] < 235 {
                    continue;
                }
                let b = (((edge - size) / 2 + y) * edge + (edge - size) / 2 + x) * 3;
                samples += 1;
                colors.insert((bgra[a] / 48, bgra[a + 1] / 48, bgra[a + 2] / 48));
                if (0..3).all(|c| bgra[a + 2 - c].abs_diff(rgb[b + c]) < 38) {
                    matches += 1
                }
            }
        }
        if samples >= 100 && colors.len() >= 3 && matches * 100 >= samples * 86 {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reveal_requires_stable_visible_registered_bar() {
        let hidden = (0, 1079, 1920, 1139);
        let shown = (0, 1020, 1920, 1080);
        assert!(!stable_exposure(None, shown, true, true));
        assert!(!stable_exposure(Some(hidden), shown, true, true));
        assert!(!stable_exposure(Some(shown), shown, false, true));
        assert!(!stable_exposure(Some(shown), shown, true, false));
        assert!(stable_exposure(Some(shown), shown, true, true));
    }
    #[test]
    fn signed_edges_and_mixed_dpi() {
        let rect = (-2560, -400, 0, 1040);
        assert_eq!(edge_point(rect, 0), Some((-2560, 320)));
        assert_eq!(edge_point(rect, 1), Some((-1280, -400)));
        assert_eq!(edge_point(rect, 2), Some((-1, 320)));
        assert_eq!(edge_point(rect, 3), Some((-1280, 1039)));
        assert_eq!(edge_point(rect, 4), None);
        assert_eq!(edge_point((0, 0, 0, 0), 3), None);
        let mut n = RawUiaNode {
            control_type_id: 50007,
            name: String::new(),
            rect: (-2010, -260, -1250, 310),
            is_offscreen: false,
            is_password: false,
        };
        assert!(candidate(&n, rect, true, 192));
        assert!(!candidate(&n, rect, true, 96));
        n.rect = (-2050, 900, -1980, 966);
        assert!(!candidate(&n, rect, true, 144));
        assert!(candidate(&n, rect, false, 144));
    }
    #[test]
    fn exact_preview_and_no_ambiguity() {
        assert!(label("微信，2 个窗口","搜索聊天记录","Weixin.exe",false));
        assert!(!label("微信","搜索聊天记录","Weixin.exe",true));
        assert!(!label("微信","搜索聊天记录","unknown.exe",false));
        assert!(label(
            "示例软件3.0，1 个正在运行的窗口",
            "示例软件",
            "demo.exe",
            false
        ));
        assert!(label("Inbox3.0 - 1 running window","Inbox3.0","client.exe",false));
        assert!(label("Team - Inbox – 2 running windows","Team - Inbox","client.exe",false));
        assert!(!label("Inbox - new document","Inbox","client.exe",false));
        assert!(!label("Inbox - 1 running window","Inbox","client.exe",true));
        assert!(!label("示例软件助手", "示例软件", "demo.exe", false));
        assert!(!label("Close", "Document", "app.exe", true));
        assert!(label("Document", "Document", "app.exe", true));
        assert!(unique(vec![(1, 1, 4, 4), (5, 5, 8, 8)]).is_none());
    }
    #[test]
    fn transient_focus_does_not_confirm_or_authorize_another_click() {
        let mut obs = Observation::default();
        assert!(!obs.sample(true, true));
        assert!(!obs.sample(false, false));
        assert!(obs.foreign);
        assert!(!obs.sample(true, true));
        assert!(!obs.sample(true, true));
        assert!(obs.sample(true, true));
        assert!(obs.foreign);
    }

    #[test]
    fn group_buttons_are_menu_items_and_close_is_never_a_preview() {
        let mut n = RawUiaNode {
            control_type_id: 50011,
            name: "fixture".into(),
            rect: (100, 0, 175, 60),
            is_offscreen: false,
            is_password: false,
        };
        assert!(candidate(&n, (0, 0, 1920, 60), false, 96));
        assert!(!candidate(&n, (0, 0, 1920, 60), true, 96));
        n.control_type_id = 50007;
        n.rect = (100, 0, 424, 210);
        assert!(candidate(&n, (0, 0, 1920, 300), true, 96));
        n.control_type_id = 50000;
        n.rect = (390, 0, 420, 30);
        assert!(!candidate(&n, (0, 0, 1920, 300), true, 96));
        n.is_offscreen = true;
        assert!(!candidate(&n, (0, 0, 1920, 300), false, 96));
    }
    #[test]
    fn icon_has_to_match_multiple_colors() {
        let mut icon = vec![];
        let mut screen = vec![];
        for i in 0..1024 {
            let c = (i % 4 * 60) as u8;
            icon.extend([c, 128, 30, 255]);
            screen.extend([30, 128, c])
        }
        assert!(logo_matches(&icon, &screen, 32));
        assert!(!logo_matches(&icon, &vec![0; 3072], 32));
        assert!(!logo_matches(&vec![255; 4096], &vec![255; 3072], 32));
    }
}
