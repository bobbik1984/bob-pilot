//! Pure Win32 DPIv2 desktop perception, capture, ROI diff, Bezier actuator,
//! Calm Guard, click-through layered overlays, privacy clipboard & clean Edge launcher.

use crate::safety::{normalize_hotkey_combo, ActionGate, KillSwitch};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[derive(Debug, Clone, Serialize)]
pub struct ScreenMetrics {
    pub virtual_left: i32,
    pub virtual_top: i32,
    pub virtual_width: i32,
    pub virtual_height: i32,
    pub primary_width: i32,
    pub primary_height: i32,
    pub dpi: u32,
    pub scale: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub pid: u32,
    pub process_name: String,
    pub title: String,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub is_minimized: bool,
    pub is_foreground: bool,
    pub is_elevated: bool,
}

impl WindowInfo {
    pub fn bbox(&self) -> (i32, i32, i32, i32) {
        (self.left, self.top, self.right, self.bottom)
    }
}

pub fn norm_to_screen_pixel(bbox: (i32, i32, i32, i32), x_norm: f64, y_norm: f64) -> (i32, i32) {
    let (l, t, r, b) = bbox;
    let w = (r - l).max(1) as f64;
    let h = (b - t).max(1) as f64;
    let xn = x_norm.clamp(0.0, 1000.0) / 1000.0;
    let yn = y_norm.clamp(0.0, 1000.0) / 1000.0;
    let px = (l as f64 + xn * (w - 1.0)).round() as i32;
    let py = (t as f64 + yn * (h - 1.0)).round() as i32;
    (px, py)
}

pub fn generate_bezier_points(x0: i32, y0: i32, x1: i32, y1: i32, steps: usize) -> Vec<(i32, i32)> {
    let n = steps.max(2);
    let dx = (x1 - x0) as f64;
    let dy = (y1 - y0) as f64;
    let dist = (dx * dx + dy * dy).sqrt().max(1.0);
    let offset = (dist * 0.14).clamp(6.0, 60.0);
    let nx = -dy / dist;
    let ny = dx / dist;
    let cx1 = x0 as f64 + dx * 0.33 + nx * offset;
    let cy1 = y0 as f64 + dy * 0.33 + ny * offset;
    let cx2 = x0 as f64 + dx * 0.66 - nx * offset * 0.5;
    let cy2 = y0 as f64 + dy * 0.66 - ny * offset * 0.5;

    let mut pts = Vec::with_capacity(n);
    for i in 1..=n {
        let t_lin = i as f64 / n as f64;
        // Smooth ease-in-out cubic
        let t = if t_lin < 0.5 {
            4.0 * t_lin * t_lin * t_lin
        } else {
            1.0 - (-2.0 * t_lin + 2.0).powi(3) / 2.0
        };
        let u = 1.0 - t;
        let x = u * u * u * x0 as f64
            + 3.0 * u * u * t * cx1
            + 3.0 * u * t * t * cx2
            + t * t * t * x1 as f64;
        let y = u * u * u * y0 as f64
            + 3.0 * u * u * t * cy1
            + 3.0 * u * t * t * cy2
            + t * t * t * y1 as f64;
        pts.push((x.round() as i32, y.round() as i32));
    }
    pts
}

pub fn downscale_rgb_bilinear(w: u32, h: u32, rgb: &[u8], max_long_edge: u32) -> (u32, u32, Vec<u8>) {
    if max_long_edge == 0 || w == 0 || h == 0 {
        return (w, h, rgb.to_vec());
    }
    let longest = w.max(h);
    if longest <= max_long_edge {
        return (w, h, rgb.to_vec());
    }
    let scale = max_long_edge as f64 / longest as f64;
    let nw = ((w as f64 * scale).round() as u32).max(1);
    let nh = ((h as f64 * scale).round() as u32).max(1);
    let mut out = vec![0u8; (nw * nh * 3) as usize];
    for ny in 0..nh {
        let sy = (ny as f64 + 0.5) * (h as f64 / nh as f64) - 0.5;
        let y0 = sy.floor().clamp(0.0, (h - 1) as f64) as u32;
        let y1 = (y0 + 1).min(h - 1);
        let fy = (sy - y0 as f64).clamp(0.0, 1.0);
        for nx in 0..nw {
            let sx = (nx as f64 + 0.5) * (w as f64 / nw as f64) - 0.5;
            let x0 = sx.floor().clamp(0.0, (w - 1) as f64) as u32;
            let x1 = (x0 + 1).min(w - 1);
            let fx = (sx - x0 as f64).clamp(0.0, 1.0);

            let idx00 = ((y0 * w + x0) * 3) as usize;
            let idx10 = ((y0 * w + x1) * 3) as usize;
            let idx01 = ((y1 * w + x0) * 3) as usize;
            let idx11 = ((y1 * w + x1) * 3) as usize;
            let dst = ((ny * nw + nx) * 3) as usize;

            for c in 0..3 {
                let v00 = rgb[idx00 + c] as f64;
                let v10 = rgb[idx10 + c] as f64;
                let v01 = rgb[idx01 + c] as f64;
                let v11 = rgb[idx11 + c] as f64;
                let top = v00 * (1.0 - fx) + v10 * fx;
                let bot = v01 * (1.0 - fx) + v11 * fx;
                out[dst + c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    (nw, nh, out)
}

pub fn encode_png_rgb(w: u32, h: u32, rgb: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().map_err(|e| format!("png header: {e}"))?;
        writer.write_image_data(rgb).map_err(|e| format!("png data: {e}"))?;
    }
    Ok(out)
}

pub fn compute_ahash_hex(w: u32, h: u32, rgb: &[u8]) -> String {
    if w == 0 || h == 0 || rgb.len() < 3 {
        return "0000000000000000".to_string();
    }
    let mut vals = [0.0f64; 64];
    for gy in 0..8 {
        let sy = ((gy as f64 + 0.5) * h as f64 / 8.0) as u32;
        let y = sy.min(h - 1);
        for gx in 0..8 {
            let sx = ((gx as f64 + 0.5) * w as f64 / 8.0) as u32;
            let x = sx.min(w - 1);
            let idx = ((y * w + x) * 3) as usize;
            vals[gy * 8 + gx] =
                0.299 * rgb[idx] as f64 + 0.587 * rgb[idx + 1] as f64 + 0.114 * rgb[idx + 2] as f64;
        }
    }
    let avg: f64 = vals.iter().sum::<f64>() / 64.0;
    let mut bits: u64 = 0;
    for v in vals {
        bits = (bits << 1) | u64::from(v >= avg);
    }
    format!("{bits:016x}")
}

pub fn hamming_distance_hex(a: &str, b: &str) -> u32 {
    match (u64::from_str_radix(a, 16), u64::from_str_radix(b, 16)) {
        (Ok(x), Ok(y)) => (x ^ y).count_ones(),
        _ => if a == b { 0 } else { 64 },
    }
}

#[allow(clippy::too_many_arguments)]
pub fn compute_roi_changed(
    pre_w: u32,
    pre_h: u32,
    pre_rgb: &[u8],
    post_w: u32,
    post_h: u32,
    post_rgb: &[u8],
    x_norm: f64,
    y_norm: f64,
    radius_px: i32,
) -> bool {
    if pre_w != post_w || pre_h != post_h || pre_w == 0 || pre_h == 0 {
        return true;
    }
    let w = pre_w as i32;
    let h = pre_h as i32;
    let cx = ((x_norm.clamp(0.0, 1000.0) / 1000.0) * w as f64).round() as i32;
    let cy = ((y_norm.clamp(0.0, 1000.0) / 1000.0) * h as f64).round() as i32;
    let r = radius_px.max(4);
    let x0 = (cx - r).max(0);
    let y0 = (cy - r).max(0);
    let x1 = (cx + r).min(w);
    let y1 = (cy + r).min(h);
    if x1 <= x0 || y1 <= y0 {
        return false;
    }
    let mut changed_pixels = 0usize;
    let mut channel_sum = 0u64;
    let mut count = 0u64;
    for y in y0..y1 {
        for x in x0..x1 {
            let idx = ((y as u32 * pre_w + x as u32) * 3) as usize;
            let dr = (pre_rgb[idx] as i32 - post_rgb[idx] as i32).unsigned_abs();
            let dg = (pre_rgb[idx + 1] as i32 - post_rgb[idx + 1] as i32).unsigned_abs();
            let db = (pre_rgb[idx + 2] as i32 - post_rgb[idx + 2] as i32).unsigned_abs();
            let max_ch = dr.max(dg).max(db);
            if max_ch >= 15 {
                changed_pixels += 1;
            }
            channel_sum += (dr + dg + db) as u64;
            count += 1;
        }
    }
    if count == 0 {
        return false;
    }
    let mean_diff = channel_sum as f64 / (count * 3) as f64;
    changed_pixels >= 12 || mean_diff >= 1.5
}

pub fn find_native_edge_exe() -> Option<PathBuf> {
    let mut candidates = vec![
        PathBuf::from(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
        PathBuf::from(r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"),
    ];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("Edge")
                .join("Application")
                .join("msedge.exe"),
        );
    }
    candidates.into_iter().find(|p| p.exists())
}

pub fn build_clean_edge_args(profile_dir: &Path, port: u16, start_url: &str) -> Vec<String> {
    let mut args = vec![
        format!("--user-data-dir={}", profile_dir.display()),
        format!("--remote-debugging-port={port}"),
        "--no-first-run".to_string(),
        "--no-default-browser-check".to_string(),
    ];
    let trimmed = start_url.trim();
    if !trimmed.is_empty() {
        args.push(trimmed.to_string());
    }
    args
}

pub fn validate_http_url_for_browser(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("URL cannot be empty".to_string());
    }
    let low = trimmed.to_lowercase();
    if !(low.starts_with("https://") || low.starts_with("http://")) {
        return Err("Only http:// and https:// URLs are allowed".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c == '"' || c == '\'') {
        return Err("URL contains invalid control or quote characters".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn find_native_chrome_exe() -> Option<PathBuf> {
    let mut candidates = vec![
        PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
        PathBuf::from(r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe"),
    ];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local)
                .join("Google")
                .join("Chrome")
                .join("Application")
                .join("chrome.exe"),
        );
    }
    candidates.into_iter().find(|p| p.exists())
}

/// Opens a URL in a new tab of the user's OWN daily Edge/Chrome browser (preserving all logins
/// and bookmarks, never overwriting the active tab, and NEVER passing `--user-data-dir` or
/// `--enable-automation`).
pub fn open_url_in_user_browser(url: &str, gate: &ActionGate) -> Result<Value, String> {
    let clean_url = validate_http_url_for_browser(url)?;
    #[cfg(windows)]
    let prefer_chrome = {
        let wins = list_windows(gate, 40);
        wins.iter().any(|w| w.process_name.eq_ignore_ascii_case("chrome.exe"))
            && !wins.iter().any(|w| w.process_name.eq_ignore_ascii_case("msedge.exe"))
    };
    #[cfg(not(windows))]
    let _ = gate;
    #[cfg(not(windows))]
    let prefer_chrome = false;

    let (exe, browser_name) = if prefer_chrome {
        match find_native_chrome_exe().or_else(find_native_edge_exe) {
            Some(p) => {
                let name = if p.to_string_lossy().to_lowercase().contains("chrome") {
                    "chrome"
                } else {
                    "msedge"
                };
                (p, name)
            }
            None => return Err("未找到本机 Chrome 或 Edge 浏览器。".to_string()),
        }
    } else {
        match find_native_edge_exe().or_else(find_native_chrome_exe) {
            Some(p) => {
                let name = if p.to_string_lossy().to_lowercase().contains("chrome") {
                    "chrome"
                } else {
                    "msedge"
                };
                (p, name)
            }
            None => return Err("未找到本机 Edge 或 Chrome 浏览器。".to_string()),
        }
    };

    match Command::new(&exe)
        .arg(&clean_url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(_) => Ok(json!({
            "ok": true,
            "status": "opened_in_user_browser",
            "browser": browser_name,
            "url": clean_url,
            "message": format!("已在你的日常 {browser_name} 浏览器新标签页打开链接（保留全部登录态）。"),
        })),
        Err(e) => Err(format!("打开日常浏览器失败: {e}")),
    }
}

pub fn launch_clean_edge(state_root: &Path, url: &str, port: u16) -> Value {
    let exe = match find_native_edge_exe() {
        Some(p) => p,
        None => {
            return json!({
                "ok": false,
                "status": "edge_not_found",
                "message": "未找到本机 Microsoft Edge 可执行文件。",
            });
        }
    };
    let profile_dir = state_root.join("edge_agent_profile");
    let _ = std::fs::create_dir_all(&profile_dir);
    let args = build_clean_edge_args(&profile_dir, port, url);
    match Command::new(&exe)
        .args(&args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(_) => json!({
            "ok": true,
            "status": "launched",
            "cdp_url": format!("http://127.0.0.1:{port}"),
            "profile_dir": profile_dir.display().to_string(),
            "message": "已启动持久化工作 Edge（登录一次长期复用，与日常浏览器隔离）。",
        }),
        Err(e) => json!({
            "ok": false,
            "status": "launch_error",
            "message": format!("启动 Edge 失败: {e}"),
        }),
    }
}

#[cfg(windows)]
pub fn ensure_dpi_aware() {
    use windows_sys::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

#[cfg(not(windows))]
pub fn ensure_dpi_aware() {}

#[cfg(windows)]
pub fn get_screen_metrics() -> ScreenMetrics {
    use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN,
        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };
    unsafe {
        let dpi = GetDpiForSystem().max(96);
        ScreenMetrics {
            virtual_left: GetSystemMetrics(SM_XVIRTUALSCREEN),
            virtual_top: GetSystemMetrics(SM_YVIRTUALSCREEN),
            virtual_width: GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
            virtual_height: GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
            primary_width: GetSystemMetrics(SM_CXSCREEN).max(1),
            primary_height: GetSystemMetrics(SM_CYSCREEN).max(1),
            dpi,
            scale: dpi as f32 / 96.0,
        }
    }
}

#[cfg(windows)]
pub fn current_process_elevated() -> Option<bool> {
    process_elevation(unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() })
}

#[cfg(windows)]
fn process_elevation(proc_h: windows_sys::Win32::Foundation::HANDLE) -> Option<bool> {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::OpenProcessToken;

    unsafe {
        let mut tok: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(proc_h, TOKEN_QUERY, &mut tok) == 0 {
            return None;
        }
        let mut elev = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret = 0;
        let ok = GetTokenInformation(
            tok,
            TokenElevation,
            &mut elev as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret,
        );
        CloseHandle(tok);
        (ok != 0).then_some(elev.TokenIsElevated != 0)
    }
}

#[cfg(windows)]
fn query_process_info(pid: u32) -> (String, bool) {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if pid == 0 {
        return (String::new(), true);
    }
    unsafe {
        let proc_h: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if proc_h.is_null() {
            return (String::new(), true);
        }
        let mut proc_name = String::new();
        let mut buf = vec![0u16; 512];
        let mut len: u32 = buf.len() as u32;
        if QueryFullProcessImageNameW(proc_h, 0, buf.as_mut_ptr(), &mut len) != 0 {
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            proc_name = full.rsplit('\\').next().unwrap_or("").to_string();
        }
        let is_elevated = process_elevation(proc_h).unwrap_or(true);
        CloseHandle(proc_h);
        (proc_name, is_elevated)
    }
}

#[cfg(windows)]
pub fn get_window_info(target: Option<isize>) -> Option<WindowInfo> {
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsIconic, IsWindow,
    };

    unsafe {
        let fg: HWND = GetForegroundWindow();
        let hwnd: HWND = match target {
            Some(h) if h != 0 => h as HWND,
            _ => fg,
        };
        if hwnd.is_null() || IsWindow(hwnd) == 0 {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let title_len = GetWindowTextLengthW(hwnd);
        let title = if title_len > 0 {
            let mut buf = vec![0u16; (title_len + 1) as usize];
            let got = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            String::from_utf16_lossy(&buf[..got.max(0) as usize])
        } else {
            String::new()
        };
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let dwm_ok = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut rect as *mut _ as *mut _,
            std::mem::size_of::<RECT>() as u32,
        ) == 0;
        if !dwm_ok && GetWindowRect(hwnd, &mut rect) == 0 {
            return None;
        }
        let (process_name, is_elevated) = query_process_info(pid);
        Some(WindowInfo {
            hwnd: hwnd as isize,
            pid,
            process_name,
            title,
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
            is_minimized: IsIconic(hwnd) != 0,
            is_foreground: hwnd == fg,
            is_elevated,
        })
    }
}

#[cfg(windows)]
pub fn get_window_at_point(px: i32, py: i32) -> Option<WindowInfo> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, WindowFromPoint, GA_ROOT};
    unsafe {
        let hwnd = WindowFromPoint(POINT { x: px, y: py });
        if hwnd.is_null() {
            return None;
        }
        let root = GetAncestor(hwnd, GA_ROOT);
        let target = if root.is_null() { hwnd } else { root };
        get_window_info(Some(target as isize))
    }
}

#[cfg(windows)]
pub fn list_windows(gate: &ActionGate, max_windows: usize) -> Vec<WindowInfo> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, IsWindowVisible};

    struct Ctx<'a> {
        gate: &'a ActionGate,
        out: Vec<WindowInfo>,
        max_n: usize,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut Ctx<'_>);
        if ctx.out.len() >= ctx.max_n {
            return 0;
        }
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        if let Some(info) = get_window_info(Some(hwnd as isize)) {
            let w = info.right - info.left;
            let h = info.bottom - info.top;
            if (info.title.trim().is_empty()) || (!info.is_minimized && (w < 40 || h < 40)) {
                return 1;
            }
            if ctx
                .gate
                .is_privacy_blacklisted(&info.process_name, &info.title)
                .is_some()
            {
                return 1;
            }
            ctx.out.push(info);
        }
        1
    }

    let mut ctx = Ctx {
        gate,
        out: Vec::new(),
        max_n: max_windows.clamp(1, 100),
    };
    unsafe {
        EnumWindows(Some(enum_proc), &mut ctx as *mut _ as LPARAM);
    }
    ctx.out
}

#[cfg(windows)]
pub fn focus_window(hwnd: isize) -> Result<bool, String> {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, IsIconic, IsWindow, SetForegroundWindow, ShowWindow,
        SwitchToThisWindow, SW_RESTORE,
    };
    unsafe {
        let target = hwnd as HWND;
        if target.is_null() || IsWindow(target) == 0 {
            return Err("window_not_found".to_string());
        }
        if IsIconic(target) != 0 {
            ShowWindow(target, SW_RESTORE);
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
        SetForegroundWindow(target);
        std::thread::sleep(std::time::Duration::from_millis(60));
        if GetForegroundWindow() != target {
            SwitchToThisWindow(target, 1);
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
        Ok(GetForegroundWindow() == target)
    }
}

#[cfg(windows)]
pub fn capture_rect_rgb(left: i32, top: i32, width: i32, height: i32) -> Result<(u32, u32, Vec<u8>), String> {
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, SRCCOPY,
    };

    let w = width.max(1);
    let h = height.max(1);
    unsafe {
        let screen_dc = GetDC(std::ptr::null_mut());
        if screen_dc.is_null() {
            return Err("GetDC failed".to_string());
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return Err("CreateCompatibleDC failed".to_string());
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [std::mem::zeroed(); 1],
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if hbm.is_null() || bits.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return Err("CreateDIBSection failed".to_string());
        }
        let old = SelectObject(mem_dc, hbm);
        let blt_ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, left, top, SRCCOPY | CAPTUREBLT);
        let mut rgb = vec![0u8; (w as usize) * (h as usize) * 3];
        if blt_ok != 0 {
            let bgra = std::slice::from_raw_parts(bits as *const u8, (w as usize) * (h as usize) * 4);
            for i in 0..((w as usize) * (h as usize)) {
                rgb[i * 3] = bgra[i * 4 + 2];
                rgb[i * 3 + 1] = bgra[i * 4 + 1];
                rgb[i * 3 + 2] = bgra[i * 4];
            }
        }
        SelectObject(mem_dc, old);
        DeleteObject(hbm);
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        if blt_ok == 0 {
            return Err("BitBlt failed".to_string());
        }
        Ok((w as u32, h as u32, rgb))
    }
}

#[cfg(windows)]
pub fn show_tutor_overlay(left: i32, top: i32, right: i32, bottom: i32, duration_ms: u64) {
    spawn_layered_ring(left, top, right, bottom, duration_ms, false);
}

#[cfg(windows)]
pub fn spawn_click_halo(px: i32, py: i32) {
    spawn_layered_ring(px - 24, py - 24, px + 24, py + 24, 150, true);
}

#[cfg(windows)]
static ACTIVE_HALOS: AtomicU32 = AtomicU32::new(0);

#[cfg(windows)]
pub fn clean_click_frame() -> bool {
    ACTIVE_HALOS.load(Ordering::Acquire) == 0
}

#[cfg(windows)]
fn spawn_layered_ring(left: i32, top: i32, right: i32, bottom: i32, duration_ms: u64, is_halo: bool) {
    struct Halo(bool);
    impl Drop for Halo {
        fn drop(&mut self) {
            if self.0 { ACTIVE_HALOS.fetch_sub(1, Ordering::Release); }
        }
    }
    if is_halo { ACTIVE_HALOS.fetch_add(1, Ordering::Release); }
    let halo = Halo(is_halo);
    std::thread::spawn(move || unsafe {
        let _guard = halo;
        use windows_sys::Win32::Foundation::{COLORREF, POINT, SIZE};
        use windows_sys::Win32::Graphics::Gdi::{
            CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
            SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
            BLENDFUNCTION, DIB_RGB_COLORS,
        };
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, UpdateLayeredWindow,
            SW_SHOWNOACTIVATE, ShowWindow, ULW_ALPHA, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        };

        let pad = 6i32;
        let x = left - pad;
        let y = top - pad;
        let w = (right - left + pad * 2).max(24);
        let h = (bottom - top + pad * 2).max(24);

        let cls: Vec<u16> = "BobPilotOverlayRs\0".encode_utf16().collect();
        let hinst = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(DefWindowProcW),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls.as_ptr(),
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls.as_ptr(),
            cls.as_ptr(),
            WS_POPUP,
            x,
            y,
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        let screen_dc = GetDC(std::ptr::null_mut());
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [std::mem::zeroed(); 1],
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if !hbm.is_null() && !bits.is_null() {
            let old = SelectObject(mem_dc, hbm);
            let px_buf = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
            let cx = w as f32 / 2.0;
            let cy = h as f32 / 2.0;
            let rad = (w.min(h) as f32 / 2.0) - 3.0;
            for py in 0..h {
                for px in 0..w {
                    let idx = ((py * w + px) * 4) as usize;
                    let alpha: f32 = if is_halo {
                        let d = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt();
                        if (d - rad).abs() <= 2.4 { 220.0 } else { 0.0 }
                    } else {
                        let border = px < 4 || px >= w - 4 || py < 4 || py >= h - 4;
                        if border { 235.0 } else { 22.0 }
                    };
                    if alpha > 0.0 {
                        let a = alpha / 255.0;
                        px_buf[idx] = (255.0 * a) as u8;     // B
                        px_buf[idx + 1] = (145.0 * a) as u8; // G
                        px_buf[idx + 2] = (47.0 * a) as u8;  // R (#2F91FF)
                        px_buf[idx + 3] = alpha as u8;
                    }
                }
            }
            let pt_dst = POINT { x, y };
            let size = SIZE { cx: w, cy: h };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(hwnd, screen_dc, &pt_dst, &size, mem_dc, &pt_src, COLORREF::default(), &blend, ULW_ALPHA);
            std::thread::sleep(std::time::Duration::from_millis(duration_ms.clamp(120, 4000)));
            SelectObject(mem_dc, old);
            DeleteObject(hbm);
        }
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        DestroyWindow(hwnd);
    });
}

#[cfg(windows)]
static LAST_AGENT_INPUT_TICK: AtomicU32 = AtomicU32::new(0);

#[cfg(windows)]
extern "system" {
    fn GetTickCount() -> u32;
}

#[cfg(windows)]
#[inline]
fn mark_agent_input_now() {
    let t = unsafe { GetTickCount() };
    let own = input_tick()
        .filter(|tick| t.wrapping_sub(*tick) <= 16)
        .unwrap_or(t);
    LAST_AGENT_INPUT_TICK.store(own, Ordering::Release);
}

fn dist_to_seg_f32(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let len2 = abx * abx + aby * aby;
    if len2 <= 1e-6 {
        return ((px - ax).powi(2) + (py - ay).powi(2)).sqrt();
    }
    let t = (((px - ax) * abx + (py - ay) * aby) / len2).clamp(0.0, 1.0);
    let qx = ax + abx * t;
    let qy = ay + aby * t;
    ((px - qx).powi(2) + (py - qy).powi(2)).sqrt()
}

fn point_in_poly(px: f32, py: f32, verts: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = verts.len() - 1;
    for i in 0..verts.len() {
        let (xi, yi) = verts[i];
        let (xj, yj) = verts[j];
        let intersects = ((yi > py) != (yj > py))
            && (px < (xj - xi) * (py - yi) / (yj - yi + 1e-6) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Pure software premultiplied-BGRA renderer for the distinct cyan-blue AI floating cursor
/// (`56x32`, pointer hotspot at `(2, 2)`) with a compact dark slate `"AI"` pill badge.
pub fn render_ai_cursor_bitmap(buf: &mut [u8], w: u32, h: u32) {
    let wi = w as usize;
    let hi = h as usize;
    if buf.len() < wi * hi * 4 || wi == 0 || hi == 0 {
        return;
    }
    buf.fill(0);

    // Pointer arrow polygon (hotspot at (2, 2))
    let arrow: &[(f32, f32)] = &[
        (2.0, 2.0),
        (2.0, 22.0),
        (7.2, 17.6),
        (10.8, 24.4),
        (13.8, 23.0),
        (10.2, 16.4),
        (16.8, 16.2),
    ];

    // Rounded pill badge bounds: x in [20, 52], y in [12, 28]
    let pill_l = 20.0f32;
    let pill_r = 52.0f32;
    let pill_t = 12.0f32;
    let pill_b = 28.0f32;
    let pill_rad = (pill_b - pill_t) / 2.0;
    let pill_cy = (pill_t + pill_b) / 2.0;
    let pill_seg_l = pill_l + pill_rad;
    let pill_seg_r = pill_r - pill_rad;

    // Analytical vector strokes for "AI" inside the pill badge
    let ai_segs: &[(f32, f32, f32, f32)] = &[
        // 'A'
        (28.5, 24.0, 32.0, 16.0),
        (32.0, 16.0, 35.5, 24.0),
        (29.8, 21.4, 34.2, 21.4),
        // 'I'
        (40.0, 16.0, 43.2, 16.0),
        (41.6, 16.0, 41.6, 24.0),
        (40.0, 24.0, 43.2, 24.0),
    ];

    let blend_premul = |dst: &mut [u8], idx: usize, sr: f32, sg: f32, sb: f32, sa: f32| {
        let a = sa.clamp(0.0, 1.0);
        if a <= 0.002 {
            return;
        }
        let db = dst[idx] as f32 / 255.0;
        let dg = dst[idx + 1] as f32 / 255.0;
        let dr = dst[idx + 2] as f32 / 255.0;
        let da = dst[idx + 3] as f32 / 255.0;
        let inv = 1.0 - a;
        let out_a = (a + da * inv).clamp(0.0, 1.0);
        let out_r = (sr / 255.0) * a + dr * inv;
        let out_g = (sg / 255.0) * a + dg * inv;
        let out_b = (sb / 255.0) * a + db * inv;
        dst[idx] = (out_b * 255.0).round().clamp(0.0, 255.0) as u8;
        dst[idx + 1] = (out_g * 255.0).round().clamp(0.0, 255.0) as u8;
        dst[idx + 2] = (out_r * 255.0).round().clamp(0.0, 255.0) as u8;
        dst[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    };

    for py in 0..hi {
        let fy = py as f32 + 0.5;
        for px in 0..wi {
            let fx = px as f32 + 0.5;
            let idx = (py * wi + px) * 4;

            // Arrow SDF distance
            let mut min_edge = f32::MAX;
            let mut j = arrow.len() - 1;
            for i in 0..arrow.len() {
                let d = dist_to_seg_f32(fx, fy, arrow[j].0, arrow[j].1, arrow[i].0, arrow[i].1);
                if d < min_edge {
                    min_edge = d;
                }
                j = i;
            }
            let inside = point_in_poly(fx, fy, arrow);
            let sd_arrow = if inside { -min_edge } else { min_edge };

            // Soft cyan halo around arrow
            if sd_arrow > 0.0 && sd_arrow < 3.4 {
                let glow = ((3.4 - sd_arrow) / 3.4).powi(2) * 0.34;
                blend_premul(buf, idx, 56.0, 189.0, 248.0, glow);
            }
            // Dark navy outline rim
            let rim_cov = (1.15 - sd_arrow).clamp(0.0, 1.0);
            if rim_cov > 0.0 {
                blend_premul(buf, idx, 10.0, 24.0, 48.0, rim_cov * 0.96);
            }
            // Cyan-blue pointer fill
            let fill_cov = (-0.15 - sd_arrow).clamp(0.0, 1.0);
            if fill_cov > 0.0 {
                blend_premul(buf, idx, 56.0, 189.0, 248.0, fill_cov);
            }

            // Pill badge background + border
            let cq = fx.clamp(pill_seg_l, pill_seg_r);
            let pill_d = ((fx - cq).powi(2) + (fy - pill_cy).powi(2)).sqrt() - pill_rad;
            let pill_fill = (0.5 - pill_d).clamp(0.0, 1.0);
            if pill_fill > 0.0 {
                blend_premul(buf, idx, 15.0, 23.0, 42.0, pill_fill * 0.94);
            }
            let pill_bd = (0.65 - (pill_d + 0.6).abs()).clamp(0.0, 1.0);
            if pill_bd > 0.0 {
                blend_premul(buf, idx, 56.0, 189.0, 248.0, pill_bd * 0.98);
            }

            // Crisp vector "AI" glyph
            if fx >= 26.0 && fx <= 46.0 && fy >= 14.0 && fy <= 26.0 {
                let mut gd = f32::MAX;
                for &(ax, ay, bx, by) in ai_segs {
                    let d = dist_to_seg_f32(fx, fy, ax, ay, bx, by);
                    if d < gd {
                        gd = d;
                    }
                }
                let g_cov = (1.1 - gd).clamp(0.0, 1.0);
                if g_cov > 0.0 {
                    blend_premul(buf, idx, 224.0, 242.0, 254.0, g_cov);
                }
            }
        }
    }
}

#[cfg(windows)]
struct AiCursorOverlay {
    hwnd: windows_sys::Win32::Foundation::HWND,
    screen_dc: windows_sys::Win32::Graphics::Gdi::HDC,
    mem_dc: windows_sys::Win32::Graphics::Gdi::HDC,
    hbm: windows_sys::Win32::Graphics::Gdi::HBITMAP,
    old_obj: windows_sys::Win32::Graphics::Gdi::HGDIOBJ,
    w: i32,
    h: i32,
}

#[cfg(windows)]
impl AiCursorOverlay {
    fn new(px: i32, py: i32) -> Option<Self> {
        use windows_sys::Win32::Graphics::Gdi::{
            CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
            SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        };
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW,
            SetWindowDisplayAffinity, ShowWindow, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE,
            WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
            WS_EX_TRANSPARENT, WS_POPUP,
        };
        let w = 56i32;
        let h = 32i32;
        unsafe {
            let cls: Vec<u16> = "BobPilotAiCursorRs\0".encode_utf16().collect();
            let hinst = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(DefWindowProcW),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: cls.as_ptr(),
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW,
                cls.as_ptr(),
                cls.as_ptr(),
                WS_POPUP,
                px - 2,
                py - 2,
                w,
                h,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return None;
            }
            // Never pollute BobPilot's own pre/post ROI captures.
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);

            let screen_dc = GetDC(std::ptr::null_mut());
            if screen_dc.is_null() {
                DestroyWindow(hwnd);
                return None;
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                ReleaseDC(std::ptr::null_mut(), screen_dc);
                DestroyWindow(hwnd);
                return None;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [std::mem::zeroed(); 1],
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let hbm = CreateDIBSection(
                screen_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if hbm.is_null() || bits.is_null() {
                if !hbm.is_null() {
                    DeleteObject(hbm);
                }
                DeleteDC(mem_dc);
                ReleaseDC(std::ptr::null_mut(), screen_dc);
                DestroyWindow(hwnd);
                return None;
            }
            let old_obj = SelectObject(mem_dc, hbm);
            let px_buf = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
            render_ai_cursor_bitmap(px_buf, w as u32, h as u32);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let overlay = Self {
                hwnd,
                screen_dc,
                mem_dc,
                hbm,
                old_obj,
                w,
                h,
            };
            overlay.move_to(px, py);
            Some(overlay)
        }
    }

    fn move_to(&self, px: i32, py: i32) {
        use windows_sys::Win32::Foundation::{COLORREF, POINT, SIZE};
        use windows_sys::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION};
        use windows_sys::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};
        let pt_dst = POINT { x: px - 2, y: py - 2 };
        let sz = SIZE {
            cx: self.w,
            cy: self.h,
        };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                self.screen_dc,
                &pt_dst,
                &sz,
                self.mem_dc,
                &pt_src,
                COLORREF::default(),
                &blend,
                ULW_ALPHA,
            );
        }
    }
}

#[cfg(windows)]
impl Drop for AiCursorOverlay {
    fn drop(&mut self) {
        use windows_sys::Win32::Graphics::Gdi::{DeleteDC, DeleteObject, ReleaseDC, SelectObject};
        use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;
        unsafe {
            SelectObject(self.mem_dc, self.old_obj);
            DeleteObject(self.hbm);
            DeleteDC(self.mem_dc);
            ReleaseDC(std::ptr::null_mut(), self.screen_dc);
            DestroyWindow(self.hwnd);
        }
    }
}

/// Politely waits until the user has stopped actively moving the mouse/typing for >= 800ms
/// (ignoring BobPilot's own recent injected input within 250ms of `LAST_AGENT_INPUT_TICK`).
/// Returns `Err("paused_user_busy")` if the user remains active beyond `max_wait_ms`.
#[cfg(windows)]
fn input_tick() -> Option<u32> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut lii = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    (unsafe { GetLastInputInfo(&mut lii) } != 0).then_some(lii.dwTime)
}
#[cfg(windows)]
pub fn idle_clock() -> (u32, u32) {
    let now = unsafe { GetTickCount() };
    (now, input_tick().map(|t| now.wrapping_sub(t)).unwrap_or(0))
}
#[cfg(windows)]
fn idle_since_human() -> u32 {
    let Some(tick) = input_tick() else { return 0 };
    let last = LAST_AGENT_INPUT_TICK.load(Ordering::Acquire);
    if last != 0 && last == tick {
        return u32::MAX;
    }
    unsafe { GetTickCount().wrapping_sub(tick) }
}
#[cfg(windows)]
pub fn wait_for_user_idle(
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
    max_wait_ms: u64,
) -> Result<(), String> {
    use crate::hitl::{interference, Mode};
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging::GetForegroundWindow,
    };
    let start = std::time::Instant::now();
    let fg = unsafe { GetForegroundWindow() };
    loop {
        if crate::input_guard::INPUT.closing() || cancel.is_some_and(|f| f.load(Ordering::Acquire))
        {
            return Err("cancelled".into());
        }
        if let Some(reason) = crate::hitl::blocked() {
            return Err(reason.into());
        }
        if ks.is_triggered() || unsafe { GetAsyncKeyState(0x1b) < 0 } {
            return Err("emergency_stopped".into());
        }
        let changed = unsafe { GetForegroundWindow() } != fg;
        let elapsed = start.elapsed().as_millis() as u64;
        match interference(true, idle_since_human(), changed, elapsed, held(&[])) {
            Mode::Running => return Ok(()),
            Mode::Yield if elapsed < max_wait_ms => {
                std::thread::sleep(std::time::Duration::from_millis(40))
            }
            _ => {
                return Err(if changed {
                    "focus_lost"
                } else {
                    "paused_user_busy"
                }
                .into())
            }
        }
    }
}

#[cfg(windows)]
fn input_failed(sent: usize) -> Value {
    crate::receipt::action(json!({
        "ok": false, "status": "input_failed", "completed_inputs": sent
    }))
}

#[cfg(windows)]
fn send_mouse_flag(flags: u32, mouse_data: u32) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEINPUT,
    };
    let sent = unsafe {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: mouse_data,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        SendInput(1, &input, std::mem::size_of::<INPUT>() as i32)
    };
    if sent != 0 {
        mark_agent_input_now();
    }
    sent == 1
}

#[cfg(windows)]
fn get_cursor_pos() -> (i32, i32) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}

#[cfg(windows)]
fn check_calm_guard(expected_pos: (i32, i32), target_hwnd: isize, ks: &KillSwitch) -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    if crate::input_guard::INPUT.closing() {
        return Err("cancelled".into());
    }
    if ks.is_triggered() {
        return Err("emergency_stopped".to_string());
    }
    unsafe {
        if (GetAsyncKeyState(0x1B) as u16 & 0x8000) != 0 {
            let _ = ks.trigger("esc_pressed");
            return Err("emergency_stopped".to_string());
        }
        if target_hwnd != 0 && GetForegroundWindow() as isize != target_hwnd {
            return Err("focus_lost".to_string());
        }
    }
    if let Some(reason) = crate::hitl::blocked() {
        return Err(reason.into());
    }
    if idle_since_human() < 1500 {
        return Err("human_takeover".into());
    }
    let cur = get_cursor_pos();
    let dx = (cur.0 - expected_pos.0) as f64;
    let dy = (cur.1 - expected_pos.1) as f64;
    if (dx * dx + dy * dy).sqrt() > 45.0 {
        return Err("human_takeover".to_string());
    }
    Ok(())
}

/// Detects if a target window belongs to an elevated (Administrator/UIPI-protected) process
/// that a standard-privilege BobPilot cannot inject mouse/keyboard input into.
#[cfg(windows)]
pub fn is_window_elevated(hwnd: isize) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    if hwnd == 0 {
        return false;
    }
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd as _, &mut pid);
        if pid == 0 {
            return false;
        }
        let hproc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if hproc.is_null() {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let elevated = process_elevation(hproc).unwrap_or(true);
        CloseHandle(hproc);
        elevated
    }
}

#[cfg(windows)]
pub fn move_and_click(
    target_hwnd: isize,
    rect: (i32, i32, i32, i32),
    x_norm: f64,
    y_norm: f64,
    button: &str,
    double_click: bool,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
        MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;

    if target_hwnd != 0 && is_window_elevated(target_hwnd) {
        return crate::receipt::action(json!({
            "ok": false,
            "status": "elevated_window_uipi",
            "message": "目标窗口以管理员权限运行（UIPI 隔离），普通权限的 BobPilot 无法向其发送鼠标点击，请手动操作或以管理员权限运行。"
        }));
    }

    if let Err(status) = wait_for_user_idle(ks, cancel, 6000) {
        return crate::receipt::action(json!({ "ok": false, "status": status, "message": status }));
    }

    let (tx, ty) = norm_to_screen_pixel(rect, x_norm, y_norm);
    // A pointer approach is safe to replan only before the first button-down.
    // Drop the lease and overlay before yielding. Never retry a dispatched click.
    let bound = get_window_info(Some(target_hwnd));
    let mut yielded = false;
    let (_lease, orig_pos, ai_cursor, last_pos) = loop {
        let Some(lease) = crate::input_guard::INPUT.enter() else {
            return cancelled_input(0);
        };
        let origin = get_cursor_pos();
        let cursor = AiCursorOverlay::new(origin.0, origin.1);
        let mut last = origin;
        let approach = (|| -> Result<(), String> {
            for (px, py) in generate_bezier_points(origin.0, origin.1, tx, ty, 14) {
                check_calm_guard(last, target_hwnd, ks)?;
                if let Some(ov) = &cursor {
                    ov.move_to(px, py);
                }
                if unsafe { SetCursorPos(px, py) } == 0 {
                    return Err("input_failed".into());
                }
                mark_agent_input_now();
                last = (px, py);
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
            check_calm_guard(last, target_hwnd, ks)
        })();
        match approach {
            Ok(()) => break (lease, origin, cursor, last),
            Err(reason) if reason == "human_takeover" && !yielded => {
                drop(cursor);
                drop(lease);
                yielded = true;
                if let Err(status) = wait_for_user_idle(ks, cancel, 4000) {
                    return crate::hitl::reject(&status);
                }
                if !bound
                    .as_ref()
                    .is_some_and(|w| document_current(w) && w.bbox() == rect)
                {
                    return crate::hitl::reject("focus_lost");
                }
            }
            Err(status) => return crate::hitl::reject(&status),
        }
    };
    let (down, up) = match button {
        "right" => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        "middle" => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
    };
    let clicks = if double_click { 2 } else { 1 };
    for i in 0..clicks {
        if let Err(status) = check_calm_guard(last_pos, target_hwnd, ks) {
            return crate::receipt::action(
                json!({"ok":false,"status":status,"completed_inputs":i*2}),
            );
        }
        if !send_mouse_flag(down, 0) {
            return input_failed(i * 2);
        }
        for _ in 0..9 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            if cancel.is_some_and(|c| c.load(Ordering::Acquire))
                || check_calm_guard(last_pos, target_hwnd, ks).is_err()
            {
                break;
            }
        }
        if !send_mouse_flag(up, 0) && !send_mouse_flag(up, 0) {
            return input_failed(i * 2 + 1);
        }
        if i + 1 < clicks {
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
    }
    drop(ai_cursor);
    if check_calm_guard(last_pos, target_hwnd, ks).is_ok() {
        unsafe {
            SetCursorPos(orig_pos.0, orig_pos.1);
        }
        mark_agent_input_now();
    }
    spawn_click_halo(tx, ty);
    crate::receipt::action(json!({
        "ok": true,
        "status": "ok",
        "clicked_px": [tx, ty],
        "button": button,
        "double_click": double_click,
    }))
}

#[cfg(windows)]
pub fn drag_between(
    target_hwnd: isize,
    rect: (i32, i32, i32, i32),
    x1_norm: f64,
    y1_norm: f64,
    x2_norm: f64,
    y2_norm: f64,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP};
    use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;

    if let Err(status) = wait_for_user_idle(ks, cancel, 6000) {
        return crate::receipt::action(json!({ "ok": false, "status": status, "message": status }));
    }

    let (sx, sy) = norm_to_screen_pixel(rect, x1_norm, y1_norm);
    let (tx, ty) = norm_to_screen_pixel(rect, x2_norm, y2_norm);
    let Some(_lease) = crate::input_guard::INPUT.enter() else {
        return cancelled_input(0);
    };
    let orig_pos = get_cursor_pos();
    let ai_cursor = AiCursorOverlay::new(sx, sy);
    if unsafe { SetCursorPos(sx, sy) } == 0 {
        return input_failed(0);
    }
    mark_agent_input_now();
    std::thread::sleep(std::time::Duration::from_millis(30));
    if let Err(status) = check_calm_guard((sx, sy), target_hwnd, ks) {
        drop(ai_cursor);
        return crate::receipt::action(json!({ "ok": false, "status": status }));
    }
    if !send_mouse_flag(MOUSEEVENTF_LEFTDOWN, 0) {
        return input_failed(0);
    }
    let mut last_pos = (sx, sy);
    let mut status_err: Option<String> = None;
    let mut drag_inputs_sent = 1; // Mouse down has already been dispatched.
    for (px, py) in generate_bezier_points(sx, sy, tx, ty, 16) {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            status_err = Some("cancelled".into());
            break;
        }
        if let Err(status) = check_calm_guard(last_pos, target_hwnd, ks) {
            status_err = Some(status);
            break;
        }
        if let Some(ov) = &ai_cursor {
            ov.move_to(px, py);
        }
        if unsafe { SetCursorPos(px, py) } == 0 {
            status_err = Some("input_failed".into());
            break;
        }
        mark_agent_input_now();
        last_pos = (px, py);
        drag_inputs_sent += 1;
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // ALWAYS release mouse button even on abort.
    if !send_mouse_flag(MOUSEEVENTF_LEFTUP, 0)
        && !send_mouse_flag(MOUSEEVENTF_LEFTUP, 0)
        && status_err.is_none()
    {
        status_err = Some("input_failed".into());
    }
    drop(ai_cursor);
    if let Some(st) = status_err {
        return crate::receipt::action(json!({ "ok": false, "status": st, "drag_inputs_sent": drag_inputs_sent }));
    }
    if check_calm_guard((tx, ty), target_hwnd, ks).is_ok() {
        unsafe {
            SetCursorPos(orig_pos.0, orig_pos.1);
        }
        mark_agent_input_now();
    }
    crate::receipt::action(json!({ "ok": true, "status": "ok", "from_px": [sx, sy], "to_px": [tx, ty] }))
}

#[cfg(windows)]
pub fn scroll_at(
    target_hwnd: isize,
    rect: (i32, i32, i32, i32),
    dy: i32,
    x_norm: f64,
    y_norm: f64,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_WHEEL;
    use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;

    if let Err(status) = wait_for_user_idle(ks, cancel, 6000) {
        return crate::receipt::action(json!({ "ok": false, "status": status, "message": status }));
    }
    let Some(_lease) = crate::input_guard::INPUT.enter() else {
        return cancelled_input(0);
    };
    let orig_pos = get_cursor_pos();
    let (tx, ty) = norm_to_screen_pixel(rect, x_norm, y_norm);
    if unsafe { SetCursorPos(tx, ty) } == 0 {
        return input_failed(0);
    }
    mark_agent_input_now();
    if let Err(status) = check_calm_guard((tx, ty), target_hwnd, ks) {
        return crate::receipt::action(json!({ "ok": false, "status": status }));
    }
    let delta = (-dy.clamp(-4000, 4000)) as u32;
    let sent = send_mouse_flag(MOUSEEVENTF_WHEEL, delta);
    if check_calm_guard((tx, ty), target_hwnd, ks).is_ok() {
        unsafe {
            SetCursorPos(orig_pos.0, orig_pos.1);
        }
        mark_agent_input_now();
    }
    if !sent {
        return input_failed(0);
    }
    crate::receipt::action(json!({ "ok": true, "status": "ok", "dy": dy }))
}

#[cfg(windows)]
static HOST_CONSOLE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetConsoleWindow() -> isize;
    fn FreeConsole() -> i32;
}
#[cfg(windows)]
pub fn detach_hud_console() {
    unsafe {
        HOST_CONSOLE.store(GetConsoleWindow(), Ordering::Release);
        if FreeConsole() == 0 && GetConsoleWindow() != 0 {
            panic!("HUD console isolation failed");
        }
    }
}
#[cfg(windows)]
fn blocked_host(pid: u32, process: &str, hwnd: isize, host: isize) -> bool {
    // Under ConPTY the visible terminal is not GetConsoleWindow().
    pid == 0
        || pid == std::process::id()
        || hwnd == 0
        || hwnd == host
        || process.is_empty()
        || matches!(
            process.to_ascii_lowercase().as_str(),
            "bob-pilot.exe"
                | "conhost.exe"
                | "windowsterminal.exe"
                | "openconsole.exe"
                | "wezterm-gui.exe"
        )
}
#[cfg(windows)]
fn held(keys: &[u16]) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    [0x10, 0x11, 0x12, 0x5b, 0x5c, 1, 2, 4]
        .iter()
        .chain(keys)
        .any(|&vk| unsafe { GetAsyncKeyState(vk as i32) < 0 })
}
#[cfg(windows)]
fn dispatch_keys(keys: &[u16], prior: usize) -> Result<(), Value> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    };
    let events: Vec<_> = keys
        .iter()
        .chain(keys.iter().rev())
        .enumerate()
        .map(|(i, &vk)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if i >= keys.len() { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        })
        .collect();
    let Some(_lease) = crate::input_guard::INPUT.enter() else {
        return Err(cancelled_input(prior));
    };
    let busy = held(keys);
    let result = crate::input_guard::chord(&events, busy, |slice| unsafe {
        SendInput(
            slice.len() as _,
            slice.as_ptr(),
            std::mem::size_of::<INPUT>() as _,
        ) as usize
    });
    if result.as_ref().err().is_none_or(|e| e.inserted > 0) {
        mark_agent_input_now();
    }
    result.map_err(|e| {
        crate::receipt::action(json!({
            "ok":false,"status":if busy{"paused_user_busy"}else{"input_failed"},
            "completed_inputs":prior+e.inserted,"release_pending":e.pending,
            "outcome_unknown":e.inserted>0
        }))
    })
}
#[cfg(windows)]
fn cancelled_input(prior: usize) -> Value {
    crate::receipt::action(json!({"ok":false,"status":"cancelled","completed_inputs":prior}))
}
#[cfg(windows)]
fn tap_vk(vk: u16, _hold_ms: u64, prior: usize) -> Result<(), Value> {
    dispatch_keys(&[vk], prior)
}

#[cfg(windows)]
fn vk_from_name(name: &str) -> Option<u16> {
    match name {
        "ctrl" => Some(0x11),
        "alt" => Some(0x12),
        "shift" => Some(0x10),
        "win" => Some(0x5B),
        "enter" => Some(0x0D),
        "tab" => Some(0x09),
        "esc" => Some(0x1B),
        "space" => Some(0x20),
        "backspace" => Some(0x08),
        "delete" => Some(0x2E),
        "up" => Some(0x26),
        "down" => Some(0x28),
        "left" => Some(0x25),
        "right" => Some(0x27),
        "home" => Some(0x24),
        "end" => Some(0x23),
        s if s.len() == 1 => {
            let ch = s.as_bytes()[0].to_ascii_uppercase();
            if ch.is_ascii_alphanumeric() {
                Some(ch as u16)
            } else {
                None
            }
        }
        s if s.starts_with('f') && s.len() <= 3 => {
            let num: u16 = s[1..].parse().ok()?;
            if (1..=12).contains(&num) {
                Some(0x6F + num)
            } else {
                None
            }
        }
        _ => None,
    }
}


/// Only standard, unmasked native EDITs in the authorised foreground window
/// participate. Do not enumerate controls or return any of the field contents.
#[cfg(windows)]
fn edit_contains(hwnd: isize, expected: &str, gate: &ActionGate) -> Option<(isize, bool)> {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let win = get_window_info(Some(hwnd))?;
    if !win.is_foreground
        || win.process_name.is_empty()
        || crate::uia_html::is_uia_forbidden_process(&win.process_name)
        || gate
            .is_privacy_blacklisted(&win.process_name, &win.title)
            .is_some()
    {
        return None;
    }
    unsafe {
        let mut gui: GUITHREADINFO = std::mem::zeroed();
        gui.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(0, &mut gui) == 0 || gui.hwndFocus.is_null() {
            return None;
        }
        let focus = gui.hwndFocus;
        let mut pid = 0;
        GetWindowThreadProcessId(focus, &mut pid);
        if pid != win.pid || GetAncestor(focus, GA_ROOT) as isize != hwnd {
            return None;
        }
        let mut class = [0u16; 32];
        let n = GetClassNameW(focus, class.as_mut_ptr(), class.len() as i32);
        if !String::from_utf16_lossy(&class[..n.max(0) as usize]).eq_ignore_ascii_case("edit")
            || GetWindowLongW(focus, GWL_STYLE) & ES_PASSWORD != 0
        {
            return None;
        }
        let query = |id, w, l| {
            let mut result = 0;
            (SendMessageTimeoutW(
                focus,
                id,
                w,
                l,
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                60,
                &mut result,
            ) != 0)
                .then_some(result)
        };
        const EM_GETPASSWORDCHAR: u32 = 0x00d2;
        if query(EM_GETPASSWORDCHAR, 0, 0)? != 0 {
            return None;
        }
        let length = query(WM_GETTEXTLENGTH, 0, 0)?;
        if length > 8192 {
            return None;
        }
        let mut buf = vec![0u16; length + 1];
        let read = query(WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize)?;
        if read != length || GetForegroundWindow() as isize != hwnd {
            return None;
        }
        let needle = expected.encode_utf16().collect::<Vec<_>>();
        Some((
            focus as isize,
            buf[..read].windows(needle.len()).any(|w| w == needle),
        ))
    }
}

#[cfg(windows)]
pub fn type_checked(
    text: &str,
    hwnd: isize,
    enter: bool,
    gate: &ActionGate,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    if let Some(v) = crate::hitl::native_guard(hwnd, gate) {
        return v;
    }
    let can_read = !enter && !text.is_empty() && text.chars().count() <= 500 && !ks.is_triggered();
    let before = if can_read {
        edit_contains(hwnd, text, gate)
    } else {
        None
    };
    let mut r = type_unicode_text(text, Some(hwnd), enter, ks, cancel);
    // The receipt withholds the text even when local readback succeeds.
    r["value_redacted"] = json!(true);
    r["readback_verified"] = Value::Null;
    if let Some((id, false)) = before {
        if r["ok"] == true
            && !ks.is_triggered()
            && !cancel.is_some_and(|f| f.load(Ordering::Relaxed))
        {
            std::thread::sleep(std::time::Duration::from_millis(45));
            r["readback_verified"] = json!(edit_contains(hwnd, text, gate) == Some((id, true)));
        }
    }
    crate::receipt::action(r)
}

#[cfg(windows)]
pub fn type_unicode_text(
    text: &str,
    target_hwnd: Option<isize>,
    press_enter: bool,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    type_unicode_text_inner(text, target_hwnd, press_enter, ks, cancel, None)
}

#[cfg(windows)]
fn type_unicode_text_inner(
    text: &str,
    target_hwnd: Option<isize>,
    press_enter: bool,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
    document: Option<&WindowInfo>,
) -> Value {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    if ks.is_triggered() {
        return crate::receipt::action(json!({ "ok": false, "status": "emergency_stopped" }));
    }
    if let Err(status) = wait_for_user_idle(ks, cancel, 6000) {
        return crate::receipt::action(json!({ "ok": false, "status": status, "message": status }));
    }
    if let Some(h) = target_hwnd {
        if h != 0 && is_window_elevated(h) {
            return crate::receipt::action(json!({
                "ok": false,
                "status": "elevated_window_uipi",
                "message": "目标窗口以管理员权限运行（UIPI 隔离），普通权限的 BobPilot 无法向其输入文字，请手动操作或以管理员权限运行。"
            }));
        }
        unsafe {
            if h != 0 && GetForegroundWindow() as isize != h {
                return crate::receipt::action(json!({ "ok": false, "status": "focus_lost" }));
            }
        }
    }
    if document.is_none() {
        if let Some(hwnd) = target_hwnd {
            if let Some(v) = crate::hitl::native_guard(hwnd, &ks.input_gate()) {
                return v;
            }
        }
    }
    let interrupted = |sent: usize| {
        let status = if let Some(reason) = crate::hitl::blocked() {
            reason
        } else if held(&[]) || idle_since_human() < 1500 {
            "human_takeover"
        } else if ks.is_triggered() {
            "emergency_stopped"
        } else if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
            "cancelled"
        } else if target_hwnd.is_some_and(|h| h != 0 && unsafe { GetForegroundWindow() } as isize != h) {
            "focus_lost"
        } else if document.is_some_and(|target| !document_current(target)) {
            "target_changed"
        } else {
            return None;
        };
        Some(crate::receipt::action(json!({"ok":false, "status":status, "completed_utf16_units":sent})))
    };
    if text.chars().count() > 500 {
        return crate::receipt::action(json!({"ok":false,"status":"invalid_args","max_chars":500}));
    }
    let clean = text;
    for (sent, code_unit) in clean.encode_utf16().enumerate() {
        if let Some(error) = interrupted(sent) {
            return error;
        }
        let Some(_lease) = crate::input_guard::INPUT.enter() else {
            return cancelled_input(sent * 2);
        };
        unsafe {
            let inputs = [
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: 0,
                            wScan: code_unit,
                            dwFlags: KEYEVENTF_UNICODE,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                },
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: 0,
                            wScan: code_unit,
                            dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                },
            ];
            let written = SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
            if written != 2 {
                if written == 1 {
                    // Release the inserted key-down without replaying the character.
                    SendInput(1, &inputs[1], std::mem::size_of::<INPUT>() as i32);
                }
                return input_failed(sent * 2 + written as usize);
            }
        }
        mark_agent_input_now();
        std::thread::sleep(std::time::Duration::from_millis(6));
    }
    if press_enter {
        if let Some(error) = interrupted(clean.encode_utf16().count()) { return error; }
        if let Err(err) = tap_vk(0x0D, 20, clean.encode_utf16().count() * 2) {
            return err;
        }
    }
    crate::receipt::action(json!({ "ok": true, "status": "ok", "char_count": clean.chars().count(), "press_enter": press_enter }))
}

#[cfg(windows)]
pub fn parsed_keys(args: &Value) -> Vec<String> {
    args["keys"]
        .as_array()
        .and_then(|arr| arr.iter().map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default()
}
#[cfg(windows)]
pub fn start_dictation(host: isize, ks: &KillSwitch) -> Value {
    if host == 0
        || !get_window_info(Some(host))
            .is_some_and(|w| w.pid == std::process::id() && w.is_foreground)
    {
        return cancelled_input(0);
    }
    if wait_for_user_idle(ks, None, 6000).is_err()
        || ks.is_triggered()
        || !get_window_info(Some(host))
            .is_some_and(|w| w.pid == std::process::id() && w.is_foreground)
    {
        return cancelled_input(0);
    }
    dispatch_keys(&[0x5b, 0x48], 0)
        .err()
        .unwrap_or_else(|| crate::receipt::action(json!({"ok":true,"status":"ok"})))
}

#[cfg(windows)]
pub fn press_hotkey(
    keys: &[String],
    target_hwnd: Option<isize>,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    press_hotkey_inner(keys, target_hwnd, ks, cancel, None)
}

#[cfg(windows)]
fn check_key_target(w: &WindowInfo, keys: &[String], gate: &ActionGate) -> Result<(), Value> {
    let fail = |s: &str| crate::receipt::action(json!({"ok":false,"status":s}));
    if let Some(err) = gate.check_control_mode("desktop_hotkey") {
        return Err(crate::receipt::action(err));
    }
    if !w.is_foreground || w.is_minimized {
        return Err(fail("focus_lost"));
    }
    if blocked_host(
        w.pid,
        &w.process_name,
        w.hwnd,
        HOST_CONSOLE.load(Ordering::Acquire),
    ) || w.hwnd == unsafe { GetConsoleWindow() }
    {
        return Err(fail("denied"));
    }
    if w.is_elevated || is_window_elevated(w.hwnd) {
        return Err(fail("elevated_window_uipi"));
    }
    if gate
        .is_privacy_blacklisted(&w.process_name, &w.title)
        .is_some()
    {
        return Err(fail("privacy_blacklist"));
    }
    let dec = gate.evaluate(
        &crate::safety::ActionRequest {
            channel: "desktop".into(),
            action: "desktop_key".into(),
            target: keys.join("+"),
            origin_or_process: w.process_name.clone(),
            window_title: w.title.clone(),
            ..Default::default()
        },
        false,
    );
    if !dec.allowed {
        return Err(fail(if dec.requires_human_confirm {
            "requires_human_confirm"
        } else {
            "denied"
        }));
    }
    Ok(())
}

#[cfg(windows)]
fn press_hotkey_inner(
    keys: &[String],
    target_hwnd: Option<isize>,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
    guard: Option<(&WindowInfo, Option<u32>)>,
) -> Value {
    let fail = |status: &str| crate::receipt::action(json!({"ok":false,"status":status}));
    let Ok(norm) = normalize_hotkey_combo(keys) else {
        return fail("denied");
    };
    let Some(vks) = norm
        .iter()
        .map(|s| vk_from_name(s))
        .collect::<Option<Vec<_>>>()
    else {
        return fail("invalid_args");
    };
    if ks.is_triggered() {
        return fail("emergency_stopped");
    }
    if target_hwnd == Some(0) {
        return fail("denied");
    }
    let Some(bound) = get_window_info(target_hwnd) else {
        return fail("window_not_found");
    };
    if let Err(err) = check_key_target(&bound, &norm, &ks.input_gate()) {
        return err;
    }
    if let Err(status) = wait_for_user_idle(ks, cancel, 6000) {
        return fail(&status);
    }
    let Some(current) = get_window_info(Some(bound.hwnd)) else {
        return fail("window_not_found");
    };
    if !same_document(&bound, &current)
        || guard.is_some_and(|(target, _)| !same_document(target, &current))
    {
        return fail("target_changed");
    }
    if let Err(err) = check_key_target(&current, &norm, &ks.input_gate()) {
        return err;
    }
    if guard.and_then(|(_, seq)| seq).is_some_and(|seq| {
        !same_clipboard(seq, unsafe {
            windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber()
        })
    }) {
        return fail("clipboard_changed");
    }
    if cancel.is_some_and(|f| f.load(Ordering::Acquire)) {
        return fail("cancelled");
    }
    if let Err(reason) = check_calm_guard(get_cursor_pos(), bound.hwnd, ks) {
        return fail(&reason);
    }
    if let Err(err) = dispatch_keys(&vks, 0) {
        return err;
    }
    crate::receipt::action(json!({"ok":true,"status":"ok"}))
}

#[test]
#[cfg(windows)]
fn hotkey_host_and_malformed_keys_fail_closed() {
    assert!(blocked_host(std::process::id(), "x", 2, 0));
    assert!(blocked_host(12, "Bob-Pilot.exe", 2, 0));
    assert!(blocked_host(12, "conhost.exe", 2, 0));
    assert!(blocked_host(12, "x", 8, 8));
    assert!(parsed_keys(&json!({"keys":["ctrl",1]})).is_empty());
}

#[cfg(windows)]
pub fn press_escape(
    target_hwnd: Option<isize>,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    if ks.is_triggered() {
        return crate::receipt::action(json!({ "ok": false, "status": "emergency_stopped" }));
    }
    if let Err(status) = wait_for_user_idle(ks, cancel, 6000) {
        return crate::receipt::action(json!({ "ok": false, "status": status, "message": status }));
    }
    if let Some(h) = target_hwnd {
        if h != 0 && is_window_elevated(h) {
            return crate::receipt::action(json!({
                "ok": false,
                "status": "elevated_window_uipi",
                "message": "目标窗口以管理员权限运行（UIPI 隔离），普通权限的 BobPilot 无法向其输入文字，请手动操作或以管理员权限运行。"
            }));
        }
        unsafe {
            if h != 0 && GetForegroundWindow() as isize != h {
                return crate::receipt::action(json!({ "ok": false, "status": "focus_lost" }));
            }
        }
    }
    if let Err(err) = tap_vk(0x1B, 20, 0) {
        return err;
    }
    crate::receipt::action(json!({ "ok": true, "status": "ok" }))
}

/// Formats, sanitizes, and truncates clipboard text while detecting TSV spreadsheet layout.
pub fn format_clipboard_read_result(raw: &str, max_chars: usize) -> Value {
    let cap = max_chars.clamp(100, 60_000);
    let sanitized = crate::state::sanitize_text(raw);
    let total_chars = sanitized.chars().count();
    let truncated = total_chars > cap;
    let text: String = if truncated {
        sanitized.chars().take(cap).collect()
    } else {
        sanitized
    };
    let rows = if text.is_empty() { 0 } else { text.lines().count() };
    let looks_like_tsv = text.contains('\t');
    json!({
        "ok": true,
        "status": "ok",
        "char_count": total_chars,
        "rows": rows,
        "looks_like_tsv": looks_like_tsv,
        "truncated": truncated,
        "text": text,
    })
}

#[cfg(windows)]
pub fn read_clipboard_text(gate: &ActionGate, max_chars: usize) -> Result<Value, String> {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, OpenClipboard,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

    if let Some(fg) = get_window_info(None) {
        if gate.is_privacy_blacklisted(&fg.process_name, &fg.title).is_some() {
            return Err("privacy_blacklist: 敏感窗口前台时禁止读取剪贴板".to_string());
        }
    }

    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err("OpenClipboard failed".to_string());
        }
        let handle = GetClipboardData(CF_UNICODETEXT as u32);
        if handle.is_null() {
            CloseClipboard();
            return Ok(format_clipboard_read_result("", max_chars));
        }
        let byte_size = GlobalSize(handle as *mut _);
        let ptr = GlobalLock(handle as *mut _) as *const u16;
        let text = if !ptr.is_null() && byte_size >= 2 {
            let max_units = byte_size / 2;
            let slice = std::slice::from_raw_parts(ptr, max_units);
            let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
            let decoded = String::from_utf16_lossy(&slice[..len]);
            GlobalUnlock(handle as *mut _);
            decoded
        } else {
            if !ptr.is_null() {
                GlobalUnlock(handle as *mut _);
            }
            String::new()
        };
        CloseClipboard();
        Ok(format_clipboard_read_result(&text, max_chars))
    }
}

#[cfg(windows)]
pub fn stage_draft_to_clipboard(text: &str) -> Result<Value, String> {
    stage_clipboard(text).map(|(receipt, _)| receipt)
}

#[cfg(windows)]
fn stage_clipboard(text: &str) -> Result<(Value, u32), String> {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard,
        RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_MESSAGE,
    };

    if text.trim().is_empty() || text.contains('\0') {
        return Err("Draft text empty or contains NUL".into());
    }

    fn put(format: u32, data: &[u16]) -> Result<(), String> {
        if format == 0 {
            return Err("RegisterClipboardFormat failed".into());
        }
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(data));
            if handle.is_null() {
                return Err("GlobalAlloc failed".into());
            }
            let dest = GlobalLock(handle).cast::<u16>();
            if dest.is_null() {
                GlobalFree(handle);
                return Err("GlobalLock failed".into());
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), dest, data.len());
            GlobalUnlock(handle);
            if SetClipboardData(format, handle).is_null() {
                GlobalFree(handle);
                return Err("SetClipboardData failed".into());
            }
            // The system owns the handle after a successful SetClipboardData.
            Ok(())
        }
    }
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let flags = [
        "ExcludeClipboardContentFromMonitorProcessing",
        "CanIncludeInClipboardHistory",
        "CanUploadClipboardDataToCloud",
    ];
    let seq = unsafe {
        // Supply a real owner when emptying the clipboard, without taking focus.
        let class = [83u16, 84, 65, 84, 73, 67, 0]; // STATIC
        let owner = CreateWindowExW(
            0,
            class.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if owner.is_null() {
            return Err("Clipboard owner unavailable".into());
        }
        if OpenClipboard(owner) == 0 {
            DestroyWindow(owner);
            return Err("OpenClipboard failed".into());
        }
        let staged = (|| -> Result<u32, String> {
            if EmptyClipboard() == 0 {
                return Err("EmptyClipboard failed".into());
            }
            for name in flags {
                let format: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
                put(RegisterClipboardFormatW(format.as_ptr()), &[0, 0])?;
            }
            put(CF_UNICODETEXT as u32, &wide)?;
            // Record the generation while other writers are still excluded.
            Ok(GetClipboardSequenceNumber())
        })();
        let closed = CloseClipboard();
        DestroyWindow(owner);
        if closed == 0 {
            return Err("CloseClipboard failed".into());
        }
        staged?
    };
    Ok((
        json!({
            "ok": true,
            "message": "draft_staged_to_clipboard",
            "char_count": text.chars().count(),
            "privacy_flags_set": flags,
            "user_action_required": "请切换至目标聊天输入框，手动按 Ctrl+V 粘贴并自行确认后发送。",
        }),
        seq,
    ))
}

/// Validates an Excel/KDocs cell reference or range (`A1`, `D12`, `A1:H50`, `AA10:ZZ200`).
pub fn is_valid_cell_ref(cell_ref: &str) -> bool {
    let s = cell_ref.trim();
    if s.is_empty() || s.len() > 32 {
        return false;
    }
    let check_single = |part: &str| -> bool {
        let mut chars = part.chars().peekable();
        let mut letters = 0usize;
        while let Some(&c) = chars.peek() {
            if c.is_ascii_alphabetic() {
                letters += 1;
                if letters > 3 {
                    return false;
                }
                chars.next();
            } else {
                break;
            }
        }
        if letters == 0 {
            return false;
        }
        let mut digits = 0usize;
        for c in chars {
            if c.is_ascii_digit() {
                digits += 1;
                if digits > 6 {
                    return false;
                }
            } else {
                return false;
            }
        }
        digits > 0
    };
    match s.split_once(':') {
        Some((a, b)) => !a.contains(':') && !b.contains(':') && check_single(a) && check_single(b),
        None => check_single(s),
    }
}

/// Converts a 0-based column index to an Excel column label (`0 -> A`, `25 -> Z`, `26 -> AA`).
pub fn excel_col_label(col_idx: usize) -> String {
    let mut n = col_idx + 1;
    let mut out = Vec::new();
    while n > 0 {
        let rem = (n - 1) % 26;
        out.push((b'A' + rem as u8) as char);
        n = (n - 1) / 26;
    }
    out.into_iter().rev().collect()
}

/// Produces a compact row/column summary with 1-based row numbers and Excel column letters.
pub fn summarize_tsv_table(tsv: &str, max_preview_rows: usize) -> Value {
    let lines: Vec<&str> = tsv.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let non_empty_lines: Vec<&str> = if lines.last() == Some(&"") {
        lines[..lines.len().saturating_sub(1)].to_vec()
    } else {
        lines
    };
    let row_count = non_empty_lines.len();
    let col_count = non_empty_lines
        .iter()
        .map(|l| l.split('\t').count())
        .max()
        .unwrap_or(0);
    let col_headers: Vec<String> = (0..col_count.min(26)).map(excel_col_label).collect();
    let cap = max_preview_rows.clamp(1, 100);
    let mut preview = Vec::with_capacity(row_count.min(cap));
    for (idx, line) in non_empty_lines.iter().take(cap).enumerate() {
        let cells: Vec<String> = line
            .split('\t')
            .take(26)
            .map(|c| {
                let s = crate::state::sanitize_text(c.trim());
                if s.chars().count() > 80 {
                    format!("{}…", s.chars().take(80).collect::<String>())
                } else {
                    s.to_string()
                }
            })
            .collect();
        preview.push(json!({
            "row": idx + 1,
            "cells": cells,
        }));
    }
    json!({
        "row_count": row_count,
        "col_count": col_count,
        "col_labels": col_headers,
        "preview_truncated": row_count > cap,
        "preview_rows": preview,
    })
}

pub fn parse_name_box(args: &Value) -> Result<Option<(f64, f64)>, Value> {
    if args.get("name_box_x_norm").is_none() && args.get("name_box_y_norm").is_none() {
        return Ok(None);
    }
    let coordinate = |k: &str| args[k].as_f64().filter(|n| (0.0..=1000.0).contains(n));
    coordinate("name_box_x_norm").zip(coordinate("name_box_y_norm")).map(Some)
        .ok_or_else(|| json!({"ok":false,"status":"invalid_args","message":"name_box_x_norm and name_box_y_norm must both be in 0..1000"}))
}

fn same_document(expected: &WindowInfo, current: &WindowInfo) -> bool {
    expected.hwnd != 0
        && expected.pid != 0
        && current.is_foreground
        && current.hwnd == expected.hwnd
        && current.pid == expected.pid
        && current.process_name == expected.process_name
        && current.title == expected.title
}

#[cfg(windows)]
fn document_current(target: &WindowInfo) -> bool {
    get_window_info(Some(target.hwnd)).is_some_and(|w| same_document(target, &w))
}

fn same_clipboard(staged: u32, current: u32) -> bool {
    staged != 0 && staged == current
}

#[test]
fn document_and_clipboard_changes_invalidate_a_paste() {
    let original = WindowInfo {
        hwnd: 10,
        pid: 3,
        process_name: "example".into(),
        title: "sheet A".into(),
        left: 0,
        top: 0,
        right: 10,
        bottom: 10,
        is_minimized: false,
        is_foreground: true,
        is_elevated: false,
    };
    let mut now = original.clone();
    assert!(same_document(&original, &now));
    now.title = "sheet B".into();
    assert!(!same_document(&original, &now));
    now.title = original.title.clone();
    now.is_foreground = false;
    assert!(!same_document(&original, &now));
    assert!(same_clipboard(3, 3));
    assert!(!same_clipboard(3, 4));
    assert!(!same_clipboard(0, 0));
    assert_eq!(parse_name_box(&json!({})).unwrap(), None);
    assert_eq!(
        parse_name_box(&json!({"name_box_x_norm":0,"name_box_y_norm":1000})).unwrap(),
        Some((0., 1000.))
    );
    for invalid in [
        json!({"name_box_x_norm":10}),
        json!({"name_box_x_norm":-1,"name_box_y_norm":0}),
        json!({"name_box_x_norm":"3","name_box_y_norm":1}),
    ] {
        assert_eq!(
            parse_name_box(&invalid).unwrap_err()["status"],
            "invalid_args"
        );
    }
}

#[cfg(windows)]
fn paste_text_atomic(
    target: &WindowInfo,
    text: &str,
    press_enter: bool,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    let hwnd = target.hwnd;
    if let Err(status) = wait_for_user_idle(ks, cancel, 6000) {
        return json!({"ok":false,"status":status});
    }
    if hwnd != 0 {
        if is_window_elevated(hwnd) {
            return json!({
                "ok": false,
                "status": "elevated_window_uipi",
                "message": "目标窗口以管理员权限运行（UIPI 隔离），普通权限的 BobPilot 无法向其输入文字。"
            });
        }
        unsafe {
            if GetForegroundWindow() as isize != hwnd {
                return json!({ "ok": false, "status": "focus_lost" });
            }
        }
    }
    if !text.trim().is_empty() {
        if !document_current(target) {
            return json!({"ok":false,"status":"target_changed"});
        }
        let seq = match stage_clipboard(text) {
            Ok((_, seq)) => seq,
            Err(e) => return json!({ "ok": false, "status": "clipboard_error", "message": e }),
        };
        let hk = press_hotkey_inner(
            &["ctrl".into(), "v".into()],
            Some(hwnd),
            ks,
            cancel,
            Some((target, Some(seq))),
        );
        if hk["ok"] != true {
            return hk;
        }
        mark_agent_input_now();
        std::thread::sleep(std::time::Duration::from_millis(45));
    }
    if press_enter {
        // Switching windows after Ctrl+V must never deliver Enter to a new target.
        if let Err(mut err) = guarded_focus(hwnd, ks, cancel, true) {
            if !text.trim().is_empty() {
                err["completed_inputs"] = json!(4);
            }
            return err;
        }
        if !document_current(target) {
            return json!({"ok":false,"status":"target_changed","completed_inputs":if text.trim().is_empty() { 0 } else { 4 }});
        }
        if let Err(err) = tap_vk(0x0D, 18, if text.trim().is_empty() { 0 } else { 4 }) {
            return err;
        }
    }
    json!({
        "ok": true,
        "status": "ok",
        "char_count": text.chars().count(),
        "press_enter": press_enter,
    })
}

/// Reject the entire request if any cell is malformed. Filtering would shift
/// continuation indices and could turn a bad request into a partial write.
pub fn parse_cells(args: &Value) -> Vec<(String, String)> {
    args["cells"]
        .as_array()
        .filter(|arr| arr.len() <= 50)
        .and_then(|arr| {
            arr.iter()
                .map(|item| Some((item["cell"].as_str()?.into(), item["text"].as_str()?.into())))
                .collect::<Option<Vec<_>>>()
        })
        .unwrap_or_default()
}

#[test]
fn malformed_cell_does_not_shift_resume_indices() {
    let args = json!({"cells":[{"cell":"A1","text":"ok"},{"cell":"A2"}]});
    assert!(parse_cells(&args).is_empty());
    assert_eq!(
        parse_cells(&json!({"cells":[{"cell":"A1","text":"ok"}]})).len(),
        1
    );
}

/// The copy shortcut may have been swallowed by the app. Never return
/// pre-existing clipboard contents as spreadsheet data.
fn fresh_copy(before: u32, after: u32, stable: u32, clip: Value) -> Value {
    if before == 0 || after == 0 || before == after || stable != after {
        return json!({"ok":false, "status":"clipboard_unchanged", "clipboard_changed":false});
    }
    let mut result = clip;
    result["clipboard_changed"] = json!(true);
    result
}

pub(crate) fn cell_xy(name: &str) -> Option<(usize, usize)> {
    let name = name.trim();
    if !is_valid_cell_ref(name) || name.contains(':') {
        return None;
    }
    let i = name.find(|c: char| c.is_ascii_digit())?;
    let col = name[..i].bytes().fold(0usize, |n, c| {
        n * 26 + (c.to_ascii_uppercase() - b'A' + 1) as usize
    });
    let row = name[i..].parse::<usize>().ok()?;
    if row == 0 || name[i..].starts_with('0') {
        return None;
    }
    Some((col, row))
}

// Only copy cells the caller asked us to write. A dense range takes one
// round trip. Never include neighbouring cells to verify a sparse selection.
fn readback_plan(cells: &[(String, String)]) -> Vec<(String, String)> {
    use std::collections::BTreeMap;
    let mut ordered = BTreeMap::new();
    for (name, text) in cells {
        let Some((x, y)) = cell_xy(name) else {
            return vec![];
        };
        if ordered.insert((y, x), text.as_str()).is_some() {
            return vec![];
        }
    }
    if ordered.is_empty() {
        return vec![];
    }
    let x1 = ordered.keys().map(|k| k.1).min().unwrap();
    let x2 = ordered.keys().map(|k| k.1).max().unwrap();
    let y1 = ordered.keys().next().unwrap().0;
    let y2 = ordered.keys().next_back().unwrap().0;
    if ordered.len() > 1 && (x2 - x1 + 1) * (y2 - y1 + 1) == ordered.len() {
        let range = format!(
            "{}{y1}:{}{y2}",
            excel_col_label(x1 - 1),
            excel_col_label(x2 - 1)
        );
        let rows = (y1..=y2)
            .map(|y| {
                (x1..=x2)
                    .map(|x| ordered[&(y, x)])
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect::<Vec<_>>();
        vec![(range, rows.join("\n"))]
    } else {
        cells.to_vec()
    }
}

fn matches_readback(clip: &Value, expected: &str) -> bool {
    let Some(text) = clip["text"].as_str() else {
        return false;
    };
    let normalized = text.replace("\r\n", "\n");
    clip["ok"] == true
        && clip["truncated"] == false
        && clip["clipboard_changed"] == true
        && !expected.is_empty()
        && !expected.contains("[REDACTED]")
        && crate::state::sanitize_text(expected) == expected
        && normalized.strip_suffix('\n').unwrap_or(&normalized) == expected
}

#[cfg(windows)]
pub(crate) fn guarded_focus(
    hwnd: isize,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
    verify: bool,
) -> Result<(), Value> {
    if let Err(status) = wait_for_user_idle(ks, cancel, if verify { 0 } else { 6000 }) {
        return Err(json!({"ok":false,"status":status}));
    }
    let Some(_lease) = crate::input_guard::INPUT.enter() else {
        return Err(cancelled_input(0));
    };
    if verify {
        if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } as isize
            != hwnd
        {
            return Err(json!({"ok":false,"status":"focus_lost"}));
        }
        return Ok(());
    }
    match focus_window(hwnd) {
        Ok(true) => Ok(()),
        Ok(false) => Err(json!({"ok":false,"status":"focus_not_confirmed"})),
        Err(e) => Err(json!({"ok":false,"status":"focus_failed","message":e})),
    }
}

/// L1 fast-path for online `<canvas>` spreadsheets: focus -> optional `Ctrl+G` range (or `Ctrl+A`)
/// -> `Ctrl+C` -> privacy-checked clipboard read + row/column summary + `duration_ms`.
#[cfg(windows)]
pub fn sheet_read_tsv(
    hwnd: isize,
    range: Option<&str>,
    gate: &ActionGate,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    let result = sheet_read_tsv_inner(hwnd, range, gate, ks, cancel, false, None);
    crate::receipt::finish("sheet_read_tsv", result)
}

#[cfg(windows)]
fn sheet_read_tsv_inner(
    hwnd: isize,
    range: Option<&str>,
    gate: &ActionGate,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
    verify: bool,
    name_box: Option<(f64, f64)>,
) -> Value {
    let t0 = std::time::Instant::now();
    let info = match get_window_info(Some(hwnd)) {
        Some(i) => i,
        None => return json!({ "ok": false, "status": "window_not_found", "message": "找不到目标窗口" }),
    };
    if hwnd == 0 || crate::uia_html::is_uia_forbidden_process(&info.process_name) {
        return json!({"ok":false,"status":"denied"});
    }
    if let Some(reason) = gate.is_privacy_blacklisted(&info.process_name, &info.title) {
        return json!({ "ok": false, "status": "privacy_blacklist", "message": reason });
    }
    if let Some(r) = range {
        let rt = r.trim();
        if !rt.is_empty() && !is_valid_cell_ref(rt) {
            return json!({
                "ok": false,
                "status": "invalid_args",
                "message": format!("无效单元格范围: {rt}（示例：A1:H50）"),
            });
        }
    }
    if let Err(error) = guarded_focus(hwnd, ks, cancel, verify) { return error; }
    std::thread::sleep(std::time::Duration::from_millis(80));
    if !document_current(&info) { return json!({"ok":false,"status":"target_changed"}); }
    if let Some(r) = range.map(str::trim).filter(|s| !s.is_empty()) {
        let key = if let Some((x,y)) = name_box {
            let click = move_and_click(hwnd, info.bbox(), x, y, "left", false, ks, cancel);
            if click["ok"] != true { return click; }
            "a"
        } else { "g" };
        let hk_g = press_hotkey_inner(&["ctrl".into(), key.into()], Some(hwnd), ks, cancel, Some((&info, None)));
        if hk_g.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            return hk_g;
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
        let p = type_unicode_text_inner(r, Some(hwnd), true, ks, cancel, Some(&info));
        if p.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            return p;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    } else {
        let hk_a = press_hotkey_inner(&["ctrl".into(), "a".into()], Some(hwnd), ks, cancel, Some((&info, None)));
        if hk_a.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            return hk_a;
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
    use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
    let before_copy = unsafe { GetClipboardSequenceNumber() };
    let hk_c = press_hotkey_inner(&["ctrl".into(), "c".into()], Some(hwnd), ks, cancel, Some((&info, None)));
    if hk_c.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return hk_c;
    }
    // Wait for a fresh clipboard generation. Do not read an old value even
    // transiently if Ctrl+C didn't put data on the clipboard.
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(900);
    let after_copy = loop {
        if ks.is_triggered() { return json!({"ok":false,"status":"emergency_stopped"}); }
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) { return json!({"ok":false,"status":"cancelled"}); }
        if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } as isize != hwnd {
            return json!({"ok":false,"status":"focus_lost"});
        }
        let seq = unsafe { GetClipboardSequenceNumber() };
        if before_copy != 0 && seq != 0 && seq != before_copy { break seq; }
        if std::time::Instant::now() >= deadline {
            return fresh_copy(before_copy, seq, seq, Value::Null);
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    };
    match read_clipboard_text(gate, 40_000) {
        Ok(raw) => {
            if !document_current(&info) { return json!({"ok":false,"status":"target_changed"}); }
            let mut clip = fresh_copy(before_copy, after_copy, unsafe { GetClipboardSequenceNumber() }, raw);
            if clip["ok"] != true { return clip; }
            let summary = summarize_tsv_table(clip["text"].as_str().unwrap_or(""), 40);
            if let Some(obj) = clip.as_object_mut() {
                obj.insert("table_summary".into(), summary);
                obj.insert("range".into(), json!(range.unwrap_or("all")));
                obj.insert("duration_ms".into(), json!(t0.elapsed().as_millis() as u64));
            }
            clip
        }
        Err(e) => json!({
            "ok": false,
            "status": "clipboard_error",
            "message": e,
            "duration_ms": t0.elapsed().as_millis() as u64,
        }),
    }
}

/// L1 batch cell writer for online `<canvas>` spreadsheets (`1..=50` cells).
/// Checks KillSwitch, cancel flag, and foreground window lock before every cell.
#[cfg(windows)]
pub fn sheet_fill_cells(
    hwnd: isize,
    cells: &[(String, String)],
    name_box_xy_norm: Option<(f64, f64)>,
    gate: &ActionGate,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    let start = std::time::Instant::now();
    let target = get_window_info(Some(hwnd));
    let filtered;
    let original = cells.len();
    let mut cells = cells;
    if let (Some(t), Some(w)) = (crate::hitl::current(), target.as_ref()) {
        let surface = crate::hitl::Surface::Native(hwnd, w.pid);
        if t.checked(&surface) {
            let Some(frame) = crate::uia_html::handoff_frame(hwnd, w.pid, gate) else {
                return crate::hitl::reject("anchor_unavailable");
            };
            filtered = match crate::hitl::skip_cells(&t, &surface, &frame, cells) {
                Ok(v) => v,
                Err(e) => return e,
            };
            cells = &filtered;
            if cells.is_empty() {
                return crate::receipt::finish(
                    "sheet_fill_cells",
                    json!({"ok":true,"status":"HUMAN_EDITED","filled_count":0,"skipped_human_edited":original}),
                );
            }
        }
    }
    let mut result = sheet_fill_cells_inner(
        hwnd,
        cells,
        name_box_xy_norm,
        gate,
        ks,
        cancel,
        target.as_ref(),
    );
    result["skipped_human_edited"] = json!(original - cells.len());
    if result["ok"] == true {
        let plan = readback_plan(cells);
        let mut verified = 0;
        let mut reason = "unverified";
        for (range, expected) in &plan {
            if !target.as_ref().is_some_and(document_current) {
                reason = "target_changed";
                break;
            }
            let clip = sheet_read_tsv_inner(hwnd, Some(range), gate, ks, cancel, true, name_box_xy_norm);
            if !target.as_ref().is_some_and(document_current) || clip["status"] == "target_changed" {
                reason = "target_changed";
                break;
            }
            if !matches_readback(&clip, expected) {
                reason = if clip["ok"] == true { "mismatch" } else { "readback_unavailable" };
                result["verification_status"] = clip["status"].clone();
                break;
            }
            verified += if plan.len() == 1 { cells.len() } else { 1 };
        }
        let matched = verified == cells.len();
        result["verified_count"] = json!(verified);
        result["readback_verified"] = json!(matched);
        result["verification"] = json!(if matched { "matched" } else { reason });
        result["duration_ms"] = json!(start.elapsed().as_millis() as u64);
    }
    crate::receipt::finish("sheet_fill_cells", result)
}

#[cfg(windows)]
fn sheet_fill_cells_inner(
    hwnd: isize,
    cells: &[(String, String)],
    name_box_xy_norm: Option<(f64, f64)>,
    gate: &ActionGate,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
    target: Option<&WindowInfo>,
) -> Value {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    let t0 = std::time::Instant::now();
    if cells.is_empty() || cells.len() > 50 {
        return json!({
            "ok": false,
            "status": "invalid_args",
            "message": "cells 数量必须在 1..=50 之间",
        });
    }
    let mut seen = std::collections::HashSet::new();
    for (cell_ref, text) in cells {
        if !seen.insert(cell_ref.trim().to_ascii_uppercase()) || text.contains(['\t','\r','\n','\0']) || text.trim().is_empty() {
            return json!({"ok":false,"status":"invalid_args","message":"每个地址仅可写一次，值须为非空单行文本"});
        }
        if cell_xy(cell_ref).is_none() {
            return json!({
                "ok": false,
                "status": "invalid_args",
                "message": format!("无效单元格地址: {cell_ref}"),
            });
        }
    }
    let info = match target.cloned() {
        Some(i) => i,
        None => return json!({ "ok": false, "status": "window_not_found", "message": "找不到目标窗口" }),
    };
    if hwnd == 0 || crate::uia_html::is_uia_forbidden_process(&info.process_name) {
        return json!({"ok":false,"status":"denied"});
    }
    if let Some(reason) = gate.is_privacy_blacklisted(&info.process_name, &info.title) {
        return json!({ "ok": false, "status": "privacy_blacklist", "message": reason });
    }
    if let Err(error) = guarded_focus(hwnd, ks, cancel, false) { return error; }
    std::thread::sleep(std::time::Duration::from_millis(80));
    let mut filled_cells = Vec::with_capacity(cells.len());
    for (cell_ref, text) in cells {
        if ks.is_triggered() {
            return json!({
                "ok": false,
                "status": "emergency_stopped",
                "total": cells.len(),
                "filled_count": filled_cells.len(),
                "filled_cells": filled_cells,
                "duration_ms": t0.elapsed().as_millis() as u64,
            });
        }
        if cancel.map(|c| c.load(Ordering::Relaxed)) == Some(true) {
            return json!({
                "ok": false,
                "status": "cancelled",
                "total": cells.len(),
                "filled_count": filled_cells.len(),
                "filled_cells": filled_cells,
                "duration_ms": t0.elapsed().as_millis() as u64,
            });
        }
        unsafe {
            if GetForegroundWindow() as isize != hwnd {
                return json!({
                    "ok": false,
                    "status": "focus_lost",
                    "total": cells.len(),
                    "filled_count": filled_cells.len(),
                    "filled_cells": filled_cells,
                    "duration_ms": t0.elapsed().as_millis() as u64,
                });
            }
        }
        let Some(current) = get_window_info(Some(hwnd)).filter(|w| same_document(&info,w)) else {
            return json!({"ok":false,"status":"target_changed","filled_count":filled_cells.len(),"total":cells.len()});
        };
        if gate.is_privacy_blacklisted(&current.process_name, &current.title).is_some() {
            return json!({"ok":false,"status":"privacy_blacklist","filled_count":filled_cells.len(),"total":cells.len()});
        }
        // Jump to target cell via Name Box click or Ctrl+G
        if let Some((nx, ny)) = name_box_xy_norm {
            let clk = move_and_click(hwnd, current.bbox(), nx, ny, "left", false, ks, cancel);
            if clk.get("ok").and_then(|v| v.as_bool()) != Some(true) {
                return json!({
                    "ok": false,
                    "status": clk.get("status").and_then(|v| v.as_str()).unwrap_or("click_failed"),
                    "message": clk.get("message").and_then(|v| v.as_str()).unwrap_or(""),
                    "total": cells.len(),
                    "filled_count": filled_cells.len(),
                    "filled_cells": filled_cells,
                    "duration_ms": t0.elapsed().as_millis() as u64,
                });
            }
        }
        let key = if name_box_xy_norm.is_some() { "a" } else { "g" };
        let select = press_hotkey_inner(&["ctrl".into(), key.into()], Some(hwnd), ks, cancel, Some((&info, None)));
        if select.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            return json!({
                "ok": false,
                "status": select.get("status").and_then(|v| v.as_str()).unwrap_or("hotkey_failed"),
                "completed_inputs": select["completed_inputs"].as_u64().unwrap_or(0),
                "total": cells.len(),
                "filled_count": filled_cells.len(),
                "filled_cells": filled_cells,
                "duration_ms": t0.elapsed().as_millis() as u64,
            });
        }
        if name_box_xy_norm.is_none() {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let nav = type_unicode_text_inner(cell_ref.trim(), Some(hwnd), true, ks, cancel, Some(&info));
        if nav.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            return json!({
                "ok": false,
                "status": nav.get("status").and_then(|v| v.as_str()).unwrap_or("nav_failed"),
                "completed_inputs": nav["completed_inputs"].as_u64().or_else(|| nav["completed_utf16_units"].as_u64()).unwrap_or(0),
                "completed_utf16_units": nav["completed_utf16_units"].as_u64().unwrap_or(0),
                "total": cells.len(),
                "filled_count": filled_cells.len(),
                "filled_cells": filled_cells,
                "duration_ms": t0.elapsed().as_millis() as u64,
            });
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
        let pasted = paste_text_atomic(&info, text, true, ks, cancel);
        if pasted.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            return json!({
                "ok": false,
                "status": pasted.get("status").and_then(|v| v.as_str()).unwrap_or("paste_failed"),
                "completed_inputs": pasted["completed_inputs"].as_u64().unwrap_or(0),
                "total": cells.len(),
                "filled_count": filled_cells.len(),
                "filled_cells": filled_cells,
                "duration_ms": t0.elapsed().as_millis() as u64,
            });
        }
        if let Some(t) = crate::hitl::current() {
            t.cell_sent(crate::hitl::Surface::Native(hwnd, current.pid), cell_ref);
        }
        filled_cells.push(cell_ref.trim().to_string());
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    json!({
        "ok": true,
        "status": "ok",
        "total": cells.len(),
        "filled_count": filled_cells.len(),
        "filled_cells": filled_cells,
        "duration_ms": t0.elapsed().as_millis() as u64,
    })
}

/// Executes a bounded sequence (`1..=12`) of desktop actions (`focus`, `click`, `hotkey`, `paste`, `type`, `sleep`).
#[cfg(windows)]
pub fn desktop_batch(
    hwnd: isize,
    steps: &[Value],
    gate: &ActionGate,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    let result = desktop_batch_inner(hwnd, steps, gate, ks, cancel);
    crate::receipt::finish("desktop_batch", result)
}

#[cfg(windows)]
fn desktop_batch_inner(
    hwnd: isize,
    steps: &[Value],
    gate: &ActionGate,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    let t0 = std::time::Instant::now();
    if hwnd == 0 || steps.is_empty() || steps.len() > 12 {
        return json!({
            "ok": false,
            "status": "invalid_args",
            "message": "steps 数量必须在 1..=12 之间",
        });
    }
    let info = match get_window_info(Some(hwnd)) {
        Some(i) => i,
        None => return json!({ "ok": false, "status": "window_not_found", "message": "找不到目标窗口" }),
    };
    if let Some(reason) = gate.is_privacy_blacklisted(&info.process_name, &info.title) {
        return json!({ "ok": false, "status": "privacy_blacklist", "message": reason });
    }
    let mut results = Vec::with_capacity(steps.len());
    let mut skipped = 0usize;
    for (idx, step) in steps.iter().enumerate() {
        // A batch can outlive a window, or switch into a protected document.
        let Some(info) = get_window_info(Some(hwnd)).filter(|w| w.pid == info.pid) else {
            return json!({"ok":false,"status":"target_changed","completed_steps":idx-skipped,"skipped_human_edited":skipped,"results":results});
        };
        if gate.is_privacy_blacklisted(&info.process_name, &info.title).is_some() {
            return json!({"ok":false,"status":"privacy_blacklist","completed_steps":idx-skipped,"skipped_human_edited":skipped,"results":results});
        }
        if ks.is_triggered() {
            return json!({
                "ok": false,
                "status": "emergency_stopped",
                "completed_steps": idx-skipped,"skipped_human_edited":skipped,
                "results": results,
                "duration_ms": t0.elapsed().as_millis() as u64,
            });
        }
        if cancel.map(|c| c.load(Ordering::Relaxed)) == Some(true) {
            return json!({
                "ok": false,
                "status": "cancelled",
                "completed_steps": idx-skipped,"skipped_human_edited":skipped,
                "results": results,
                "duration_ms": t0.elapsed().as_millis() as u64,
            });
        }
        let op = step
            .get("op")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if let Some(reason) = crate::hitl::blocked() {
            return json!({"ok":false,"status":reason,"completed_steps":idx-skipped,"skipped_human_edited":skipped,"results":results});
        }
        if crate::uia_html::modal(hwnd) {
            return json!({"ok":false,"status":"WAITING_FOR_HUMAN","completed_steps":idx-skipped,"results":results});
        }
        if matches!(op.as_str(), "type" | "paste" | "hotkey") {
            if let Some(error) = crate::hitl::native_guard(hwnd, gate) {
                if crate::hitl::batch_skip(&error) {
                    skipped += 1;
                    results.push(json!({"index":idx,"op":op,"result":error,"skipped":true}));
                    continue;
                }
                return json!({"ok":false,"status":error["status"],"completed_steps":idx-skipped,"skipped_human_edited":skipped,"results":results});
            }
        }
        let request = crate::safety::ActionRequest {
            channel:"desktop".into(),
            action: match op.as_str() {
                "focus"=>"focus_window","click"=>"desktop_click","hotkey"=>"desktop_key",
                "paste"|"type"=>"desktop_type",_=>""
            }.into(),
            origin_or_process:info.process_name.clone(),
            window_title:info.title.clone(),
            press_enter:step["press_enter"]==true,
            target:step["keys"].as_array().map(|ks|ks.iter().filter_map(|v|v.as_str()).collect::<Vec<_>>().join("+")).unwrap_or_default(),
            ..Default::default()
        };
        let r = if !request.action.is_empty() && !gate.evaluate(&request,false).allowed {
            json!({"ok":false,"status":"denied"})
        } else { match op.as_str() {
            "focus" => match guarded_focus(hwnd, ks, cancel, false) {
                Ok(()) => json!({"ok":true,"status":"ok"}),
                Err(err) => err,
            },
            "click" => {
                let x = step.get("x_norm").and_then(|v| v.as_f64()).unwrap_or(-1.0);
                let y = step.get("y_norm").and_then(|v| v.as_f64()).unwrap_or(-1.0);
                let btn = step.get("button").and_then(|v| v.as_str()).unwrap_or("left");
                let dbl = step.get("double_click").and_then(|v| v.as_bool()).unwrap_or(false);
                if !(0.0..=1000.0).contains(&x) || !(0.0..=1000.0).contains(&y) {
                    json!({ "ok": false, "status": "invalid_args", "message": "click 需要 x_norm/y_norm (0..1000)" })
                } else {
                    let (px, py) = norm_to_screen_pixel(info.bbox(), x, y);
                    let before = clean_click_frame().then(|| capture_rect_rgb(px-24, py-24, 48, 48).ok()).flatten();
                    let mut click = move_and_click(hwnd, info.bbox(), x, y, btn, dbl, ks, cancel);
                    if click["ok"] == true {
                        std::thread::sleep(std::time::Duration::from_millis(240));
                        if clean_click_frame() {
                            if let (Some((w,h,a)),Ok((w2,h2,b))) = (before, capture_rect_rgb(px-24,py-24,48,48)) {
                                click["roi_changed"] = json!(compute_roi_changed(w,h,&a,w2,h2,&b,500.0,500.0,24));
                            }
                        }
                    }
                    click
                }
            }
            "hotkey" => {
                let keys=parsed_keys(step);
                press_hotkey(&keys, Some(hwnd), ks, cancel)
            }
            "paste" => {
                let text = step.get("text").and_then(|v| v.as_str()).unwrap_or("");
                let enter = step.get("press_enter").and_then(|v| v.as_bool()).unwrap_or(false);
                paste_text_atomic(&info, text, enter, ks, cancel)
            }
            "type" => {
                let text = step.get("text").and_then(|v| v.as_str()).unwrap_or("");
                let enter = step.get("press_enter").and_then(|v| v.as_bool()).unwrap_or(false);
                type_checked(text, hwnd, enter, gate, ks, cancel)
            }
            "sleep" => {
                let ms = step.get("ms").and_then(|v| v.as_u64()).unwrap_or(100).clamp(10, 3000);
                std::thread::sleep(std::time::Duration::from_millis(ms));
                json!({ "ok": true, "status": "ok", "ms": ms })
            }
            other => json!({ "ok": false, "status": "invalid_args", "message": format!("未知 batch op: {other}") }),
        }};
        let r = if op == "focus" {
            crate::receipt::finish("desktop_focus_window", r)
        } else {
            crate::receipt::action(r)
        };
        let ok = r.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        results.push(json!({ "index": idx, "op": op, "result": r }));
        if !ok {
            return json!({
                "ok": false,
                "status": "step_failed",
                "failed_index": idx,
                "completed_steps": idx-skipped,"skipped_human_edited":skipped,
                "results": results,
                "duration_ms": t0.elapsed().as_millis() as u64,
            });
        }
    }
    json!({
        "ok": true,
        "status": if skipped==steps.len() {"HUMAN_EDITED"}else{"ok"},
        "skipped_human_edited":skipped,
        "completed_steps":steps.len()-skipped,
        "results": results,
        "duration_ms": t0.elapsed().as_millis() as u64,
    })
}

/// L3 read-only magnifying glass: captures a normalized rectangle (`0..1000`) of a window at full resolution.
#[cfg(windows)]
pub fn capture_zoom_crop_png(
    hwnd: Option<isize>,
    x1_norm: f64,
    y1_norm: f64,
    x2_norm: f64,
    y2_norm: f64,
    gate: &ActionGate,
    ocr: bool,
) -> Result<(Value, Vec<u8>), String> {
    let info = get_window_info(hwnd).ok_or_else(|| "window_not_found".to_string())?;
    if let Some(reason) = gate.is_privacy_blacklisted(&info.process_name, &info.title) {
        return Err(format!("privacy_blacklist: {reason}"));
    }
    let nx1 = x1_norm.clamp(0.0, 1000.0);
    let ny1 = y1_norm.clamp(0.0, 1000.0);
    let nx2 = x2_norm.clamp(0.0, 1000.0);
    let ny2 = y2_norm.clamp(0.0, 1000.0);
    let (left_n, right_n) = if nx1 <= nx2 { (nx1, nx2) } else { (nx2, nx1) };
    let (top_n, bottom_n) = if ny1 <= ny2 { (ny1, ny2) } else { (ny2, ny1) };
    if right_n - left_n < 10.0 || bottom_n - top_n < 10.0 {
        return Err("zoom crop area too small (min 10x10 in 0..1000 coords)".to_string());
    }
    let (wl, wt, wr, wb) = info.bbox();
    let ww = (wr - wl).max(1) as f64;
    let wh = (wb - wt).max(1) as f64;
    let cx1 = wl + ((left_n / 1000.0) * ww).round() as i32;
    let cy1 = wt + ((top_n / 1000.0) * wh).round() as i32;
    let cx2 = wl + ((right_n / 1000.0) * ww).round() as i32;
    let cy2 = wt + ((bottom_n / 1000.0) * wh).round() as i32;
    let cw = (cx2 - cx1).max(16);
    let ch = (cy2 - cy1).max(16);
    let (w, h, rgb) = capture_rect_rgb(cx1, cy1, cw, ch)?;
    let (ow, oh, out_rgb) = downscale_rgb_bilinear(w, h, &rgb, 1280);
    let png = encode_png_rgb(ow, oh, &out_rgb)?;
    let mut meta = json!({
        "ok": true,
        "hwnd": info.hwnd,
        "process_name": info.process_name,
        "title": info.title,
        "crop_norm": [left_n, top_n, right_n, bottom_n],
        "width": ow,
        "height": oh,
        "bytes": png.len(),
    });
    if ocr {
        meta["ocr"] = crate::ocr::recognize(ow, oh, &out_rgb);
    }
    Ok((meta, png))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn invalid_sheet_and_batch_inputs_stop_before_desktop_access() {
        let td = tempfile::tempdir().unwrap();
        let gate = ActionGate::from_state_root(td.path());
        let ks = KillSwitch::new(td.path());
        let result = sheet_fill_cells(0, &[("password=hiddenvalue".into(), "test".into())],
            None, &gate, &ks, None);
        assert_eq!(result["execution_status"], "failed");
        assert_eq!(result["filled_count"], 0);
        assert!(result["message"].as_str().unwrap().contains("[REDACTED]"));
        assert!(!result.to_string().contains("hiddenvalue"));
        let batch = desktop_batch(0, &[], &gate, &ks, None);
        assert_eq!(batch["completed_steps"], 0);
        assert_eq!(batch["execution_status"], "failed");
    }

    #[test]
    fn stale_or_racing_copy_never_returns_old_text() {
        for (before,after,end) in [(1,1,1),(0,2,2),(1,2,3)] {
            let result = fresh_copy(before,after,end,json!({"ok":true,"text":"old data"}));
            assert!(result.get("text").is_none());
            assert_eq!(result["clipboard_changed"],false);
        }
    }

    #[test]
    fn dense_and_sparse_readback_avoid_neighbour_disclosure() {
        let cells = [("B3".into(),"2".into()), ("A3".into(),"1".into())];
        assert_eq!(readback_plan(&cells), vec![("A3:B3".into(),"1\t2".into())]);
        let sparse = [("A2".into(),"1".into()), ("B4".into(),"2".into())];
        assert_eq!(readback_plan(&sparse), sparse);
        let clip = json!({"ok":true,"clipboard_changed":true,"truncated":false,"text":"1\t2\r\n"});
        assert!(matches_readback(&clip,"1\t2"));
        assert!(!matches_readback(&clip,"1\t3"));
        assert!(cell_xy("A0").is_none());
    }

    #[test]
    fn sheet_preview_and_validation_errors_are_sanitized() {
        let summary = summarize_tsv_table("safe\tpassword=hiddenvalue", 4);
        assert!(!summary.to_string().contains("hiddenvalue"));
        assert_eq!(summary["preview_rows"][0]["cells"][0], "safe");
        let bad = crate::receipt::finish("sheet_read_tsv", json!({
            "ok": false, "status": "invalid_args", "message": "range token=hiddenvalue"
        }));
        assert!(!bad.to_string().contains("hiddenvalue"));
        assert_eq!(bad["execution_status"], "failed");
    }

    #[test]
    fn bezier_ends_at_target() {
        let pts = generate_bezier_points(10, 20, 500, 400, 12);
        assert_eq!(pts.len(), 12);
        assert_eq!(*pts.last().unwrap(), (500, 400));
    }

    #[test]
    fn roi_diff_detects_local_mark_and_ignores_banner() {
        let w = 200u32;
        let h = 200u32;
        let base = vec![240u8; (w * h * 3) as usize];
        assert!(!compute_roi_changed(w, h, &base, w, h, &base, 500.0, 500.0, 24));

        let mut marked = base.clone();
        for y in 95..105 {
            for x in 95..105 {
                let idx = ((y * w + x) * 3) as usize;
                marked[idx] = 20;
                marked[idx + 1] = 20;
                marked[idx + 2] = 20;
            }
        }
        assert!(compute_roi_changed(w, h, &base, w, h, &marked, 500.0, 500.0, 24));

        let mut banner = base.clone();
        for y in 0..20 {
            for x in 0..w {
                let idx = ((y * w + x) * 3) as usize;
                banner[idx] = 10;
                banner[idx + 1] = 20;
                banner[idx + 2] = 200;
            }
        }
        assert!(!compute_roi_changed(w, h, &base, w, h, &banner, 500.0, 500.0, 24));
    }

    #[test]
    fn clean_edge_args_never_contain_automation_flag() {
        let args = build_clean_edge_args(Path::new(r"C:\tmp\edge_cdp"), 9222, "https://www.youtube.com/");
        assert!(args.iter().any(|a| a == "--remote-debugging-port=9222"));
        assert!(!args.iter().any(|a| a.contains("enable-automation")));
    }

    #[test]
    fn validate_browser_url_blocks_unsafe_schemes() {
        assert!(validate_http_url_for_browser("https://www.youtube.com/").is_ok());
        assert!(validate_http_url_for_browser("http://127.0.0.1:8080/").is_ok());
        assert!(validate_http_url_for_browser("javascript:alert(1)").is_err());
        assert!(validate_http_url_for_browser("file:///C:/Windows/System32").is_err());
        assert!(validate_http_url_for_browser("https://example.com/\"evil").is_err());
    }

    #[test]
    fn png_encoder_and_ahash_work() {
        let rgb = vec![128u8; 16 * 16 * 3];
        let png = encode_png_rgb(16, 16, &rgb).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        let ha = compute_ahash_hex(16, 16, &rgb);
        assert_eq!(ha.len(), 16);
        assert_eq!(hamming_distance_hex(&ha, &ha), 0);
    }

    #[test]
    fn ai_cursor_bitmap_renders_cyan_pointer_and_transparent_corners() {
        let (w, h) = (56u32, 32u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        render_ai_cursor_bitmap(&mut buf, w, h);
        // Bottom-left and top-right corners remain strictly transparent.
        assert_eq!(buf[((h - 1) * w * 4 + 3) as usize], 0);
        assert_eq!(buf[((w - 1) * 4 + 3) as usize], 0);
        // Interior of cyan arrow around (5, 13) has strong alpha and blue > red.
        let idx = ((13 * w + 5) * 4) as usize;
        let (b, g, r, a) = (buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3]);
        assert!(a > 200);
        assert!(b > r && g > r);
        // Inside pill badge around (36, 20) is opaque dark slate.
        let pidx = ((20 * w + 36) * 4) as usize;
        assert!(buf[pidx + 3] > 200);
    }

    #[test]
    fn format_clipboard_read_result_detects_tsv_truncates_and_redacts() {
        let tsv = "列A\t列B\n值1\t值2\n";
        let res = format_clipboard_read_result(tsv, 500);
        assert_eq!(res["ok"], true);
        assert_eq!(res["looks_like_tsv"], true);
        assert_eq!(res["rows"], 2);
        assert_eq!(res["truncated"], false);

        let long_secret = format!("sk-1234567890abcdef1234567890abcdef {}", "a".repeat(200));
        let res2 = format_clipboard_read_result(&long_secret, 100);
        assert_eq!(res2["truncated"], true);
        let txt = res2["text"].as_str().unwrap();
        assert!(!txt.contains("sk-1234567890abcdef1234567890abcdef"));
        assert!(txt.chars().count() <= 100);
    }

    #[test]
    fn cell_ref_validation_and_tsv_summary_work() {
        assert!(is_valid_cell_ref("A1"));
        assert!(is_valid_cell_ref("D12"));
        assert!(is_valid_cell_ref("A1:H50"));
        assert!(is_valid_cell_ref("AA10:ZZ200"));
        assert!(!is_valid_cell_ref(""));
        assert!(!is_valid_cell_ref("1A"));
        assert!(!is_valid_cell_ref("A1:B2:C3"));
        assert!(!is_valid_cell_ref("AAAA1"));
        assert!(!is_valid_cell_ref("A1;rm -rf"));

        assert_eq!(excel_col_label(0), "A");
        assert_eq!(excel_col_label(25), "Z");
        assert_eq!(excel_col_label(26), "AA");

        let tsv = "序号\t事项\t进度\n1\t天窗变更\t已提醒艾总\n2\t护窗栏杆\t合约编写中\n";
        let sum = summarize_tsv_table(tsv, 2);
        assert_eq!(sum["row_count"], 3);
        assert_eq!(sum["col_count"], 3);
        assert_eq!(sum["col_labels"][0], "A");
        assert_eq!(sum["col_labels"][2], "C");
        assert_eq!(sum["preview_truncated"], true);
        assert_eq!(sum["preview_rows"].as_array().unwrap().len(), 2);
        assert_eq!(sum["preview_rows"][1]["row"], 2);
    }
}

// Isolated test processes only. Never broadcast to the test runner's own console.
#[cfg(all(test, windows))]
#[test]
fn detached_hud_survives_private_console_interrupt() {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleProcessList(p: *mut u32, n: u32) -> u32;
        fn GenerateConsoleCtrlEvent(code: u32, group: u32) -> i32;
        fn SetConsoleCtrlHandler(cb: usize, ignore: i32) -> i32;
    }
    let runner = || {
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args([
            "--exact",
            "win32_desktop::detached_hud_survives_private_console_interrupt",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        c
    };
    let role = std::env::var("BOB_TEST_CONSOLE_ROLE").unwrap_or_default();
    if role == "hud" {
        detach_hud_console();
        assert_eq!(unsafe { GetConsoleWindow() }, 0);
        std::fs::write("detached", b"ready").unwrap();
        std::thread::sleep(Duration::from_millis(400));
        std::fs::write("survived", b"done").unwrap();
    } else if role == "sender" {
        let alone = || {
            let mut ids = [0u32; 4];
            assert_eq!(unsafe { GetConsoleProcessList(ids.as_mut_ptr(), 4) }, 1);
            assert_eq!(ids[0], std::process::id());
        };
        alone();
        let mut hud = runner()
            .env("BOB_TEST_CONSOLE_ROLE", "hud")
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !Path::new("detached").exists() {
            assert!(start.elapsed() < Duration::from_secs(6));
            std::thread::sleep(Duration::from_millis(5));
        }
        alone();
        unsafe {
            assert_ne!(SetConsoleCtrlHandler(0, 1), 0);
            assert_ne!(GenerateConsoleCtrlEvent(0, 0), 0);
        }
        assert!(hud.wait().unwrap().success());
        assert!(Path::new("survived").exists());
    } else {
        let tmp = tempfile::tempdir().unwrap();
        let result = runner()
            .current_dir(tmp.path())
            .env("BOB_TEST_CONSOLE_ROLE", "sender")
            .creation_flags(0x08000000) // CREATE_NO_WINDOW: a private console without a visible window
            .status()
            .unwrap();
        assert!(result.success() && tmp.path().join("survived").exists());
    }
}
