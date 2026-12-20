//! Pure Win32 DPIv2 desktop perception, capture, ROI diff, Bezier actuator,
//! Calm Guard, click-through layered overlays, privacy clipboard & clean Edge launcher.

use crate::safety::{normalize_hotkey_combo, ActionGate, KillSwitch};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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
fn query_process_info(pid: u32) -> (String, bool) {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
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
        let mut is_elevated = true;
        let mut tok: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(proc_h, TOKEN_QUERY, &mut tok) != 0 {
            let mut elev = TOKEN_ELEVATION { TokenIsElevated: 0 };
            let mut ret: u32 = 0;
            if GetTokenInformation(
                tok,
                TokenElevation,
                &mut elev as *mut _ as *mut _,
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut ret,
            ) != 0
            {
                is_elevated = elev.TokenIsElevated != 0;
            }
            CloseHandle(tok);
        }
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
    spawn_layered_ring(px - 24, py - 24, px + 24, py + 24, 320, true);
}

#[cfg(windows)]
fn spawn_layered_ring(left: i32, top: i32, right: i32, bottom: i32, duration_ms: u64, is_halo: bool) {
    std::thread::spawn(move || unsafe {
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
fn send_mouse_flag(flags: u32, mouse_data: u32) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEINPUT,
    };
    unsafe {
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
        SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
    }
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
        CloseHandle(hproc);
    }
    false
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
) -> Value {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
        MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;

    if target_hwnd != 0 && is_window_elevated(target_hwnd) {
        return json!({
            "ok": false,
            "status": "elevated_window_uipi",
            "message": "目标窗口以管理员权限运行（UIPI 隔离），普通权限的 BobPilot 无法向其发送鼠标点击，请手动操作或以管理员权限运行。"
        });
    }

    let (tx, ty) = norm_to_screen_pixel(rect, x_norm, y_norm);
    let start = get_cursor_pos();
    let path = generate_bezier_points(start.0, start.1, tx, ty, 14);
    let mut last_pos = start;
    for (px, py) in path {
        if let Err(status) = check_calm_guard(last_pos, target_hwnd, ks) {
            return json!({ "ok": false, "status": status, "message": status });
        }
        unsafe {
            SetCursorPos(px, py);
        }
        last_pos = (px, py);
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    if let Err(status) = check_calm_guard(last_pos, target_hwnd, ks) {
        return json!({ "ok": false, "status": status, "message": status });
    }
    // Hover settle so UWP Settings controls register pointer enter before click.
    std::thread::sleep(std::time::Duration::from_millis(25));
    let (down, up) = match button {
        "right" => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        "middle" => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
    };
    let clicks = if double_click { 2 } else { 1 };
    for i in 0..clicks {
        send_mouse_flag(down, 0);
        std::thread::sleep(std::time::Duration::from_millis(45));
        send_mouse_flag(up, 0);
        if i + 1 < clicks {
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
    }
    spawn_click_halo(tx, ty);
    json!({
        "ok": true,
        "status": "ok",
        "clicked_px": [tx, ty],
        "button": button,
        "double_click": double_click,
    })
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
) -> Value {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP};
    use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;

    let (sx, sy) = norm_to_screen_pixel(rect, x1_norm, y1_norm);
    let (tx, ty) = norm_to_screen_pixel(rect, x2_norm, y2_norm);
    unsafe { SetCursorPos(sx, sy) };
    std::thread::sleep(std::time::Duration::from_millis(30));
    if let Err(status) = check_calm_guard((sx, sy), target_hwnd, ks) {
        return json!({ "ok": false, "status": status });
    }
    send_mouse_flag(MOUSEEVENTF_LEFTDOWN, 0);
    let mut last_pos = (sx, sy);
    let mut status_err: Option<String> = None;
    for (px, py) in generate_bezier_points(sx, sy, tx, ty, 16) {
        if let Err(status) = check_calm_guard(last_pos, target_hwnd, ks) {
            status_err = Some(status);
            break;
        }
        unsafe { SetCursorPos(px, py) };
        last_pos = (px, py);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // ALWAYS release mouse button even on abort.
    send_mouse_flag(MOUSEEVENTF_LEFTUP, 0);
    if let Some(st) = status_err {
        return json!({ "ok": false, "status": st });
    }
    json!({ "ok": true, "status": "ok", "from_px": [sx, sy], "to_px": [tx, ty] })
}

#[cfg(windows)]
pub fn scroll_at(target_hwnd: isize, rect: (i32, i32, i32, i32), dy: i32, x_norm: f64, y_norm: f64, ks: &KillSwitch) -> Value {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_WHEEL;
    use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;

    let (tx, ty) = norm_to_screen_pixel(rect, x_norm, y_norm);
    unsafe { SetCursorPos(tx, ty) };
    if let Err(status) = check_calm_guard((tx, ty), target_hwnd, ks) {
        return json!({ "ok": false, "status": status });
    }
    let delta = (-dy.clamp(-4000, 4000)) as u32;
    send_mouse_flag(MOUSEEVENTF_WHEEL, delta);
    json!({ "ok": true, "status": "ok", "dy": dy })
}

#[cfg(windows)]
fn send_vk(vk: u16, key_up: bool) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    };
    unsafe {
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if key_up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
    }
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

#[cfg(windows)]
pub fn type_unicode_text(text: &str, target_hwnd: Option<isize>, press_enter: bool, ks: &KillSwitch) -> Value {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    if ks.is_triggered() {
        return json!({ "ok": false, "status": "emergency_stopped" });
    }
    if let Some(h) = target_hwnd {
        if h != 0 && is_window_elevated(h) {
            return json!({
                "ok": false,
                "status": "elevated_window_uipi",
                "message": "目标窗口以管理员权限运行（UIPI 隔离），普通权限的 BobPilot 无法向其输入文字，请手动操作或以管理员权限运行。"
            });
        }
        unsafe {
            if h != 0 && GetForegroundWindow() as isize != h {
                return json!({ "ok": false, "status": "focus_lost" });
            }
        }
    }
    let clean: String = text.chars().take(500).collect();
    for code_unit in clean.encode_utf16() {
        if ks.is_triggered() {
            return json!({ "ok": false, "status": "emergency_stopped" });
        }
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
            SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
        }
        std::thread::sleep(std::time::Duration::from_millis(6));
    }
    if press_enter {
        send_vk(0x0D, false);
        std::thread::sleep(std::time::Duration::from_millis(20));
        send_vk(0x0D, true);
    }
    json!({ "ok": true, "status": "ok", "char_count": clean.chars().count(), "press_enter": press_enter })
}

#[cfg(windows)]
pub fn press_hotkey(keys: &[String], target_hwnd: Option<isize>, ks: &KillSwitch) -> Value {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    let norm = match normalize_hotkey_combo(keys) {
        Ok(k) => k,
        Err(msg) => return json!({ "ok": false, "status": "denied", "message": msg }),
    };
    if ks.is_triggered() {
        return json!({ "ok": false, "status": "emergency_stopped" });
    }
    if let Some(h) = target_hwnd {
        if h != 0 && is_window_elevated(h) {
            return json!({
                "ok": false,
                "status": "elevated_window_uipi",
                "message": "目标窗口以管理员权限运行（UIPI 隔离），普通权限的 BobPilot 无法向其输入文字，请手动操作或以管理员权限运行。"
            });
        }
        unsafe {
            if h != 0 && GetForegroundWindow() as isize != h {
                return json!({ "ok": false, "status": "focus_lost" });
            }
        }
    }
    let mut vks = Vec::with_capacity(norm.len());
    for name in &norm {
        match vk_from_name(name) {
            Some(vk) => vks.push(vk),
            None => return json!({ "ok": false, "status": "invalid_args", "message": format!("Unsupported key: {name}") }),
        }
    }
    for &vk in &vks {
        send_vk(vk, false);
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    std::thread::sleep(std::time::Duration::from_millis(25));
    for &vk in vks.iter().rev() {
        send_vk(vk, true);
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    json!({ "ok": true, "status": "ok", "keys": norm })
}

#[cfg(windows)]
pub fn press_escape(target_hwnd: Option<isize>, ks: &KillSwitch) -> Value {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    if ks.is_triggered() {
        return json!({ "ok": false, "status": "emergency_stopped" });
    }
    if let Some(h) = target_hwnd {
        if h != 0 && is_window_elevated(h) {
            return json!({
                "ok": false,
                "status": "elevated_window_uipi",
                "message": "目标窗口以管理员权限运行（UIPI 隔离），普通权限的 BobPilot 无法向其输入文字，请手动操作或以管理员权限运行。"
            });
        }
        unsafe {
            if h != 0 && GetForegroundWindow() as isize != h {
                return json!({ "ok": false, "status": "focus_lost" });
            }
        }
    }
    send_vk(0x1B, false);
    std::thread::sleep(std::time::Duration::from_millis(20));
    send_vk(0x1B, true);
    json!({ "ok": true, "status": "ok" })
}

#[cfg(windows)]
pub fn stage_draft_to_clipboard(text: &str) -> Result<Value, String> {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

    if text.trim().is_empty() {
        return Err("Draft text cannot be empty".to_string());
    }
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let flags = [
        "ExcludeClipboardContentFromMonitorProcessing",
        "CanIncludeInClipboardHistory",
        "CanUploadClipboardDataToCloud",
    ];
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err("OpenClipboard failed".to_string());
        }
        EmptyClipboard();
        let byte_len = wide.len() * 2;
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if !hmem.is_null() {
            let ptr = GlobalLock(hmem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                GlobalUnlock(hmem);
            }
            SetClipboardData(CF_UNICODETEXT as u32, hmem as HANDLE);
        }
        for name in flags {
            let fmt_w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            let fmt_id = RegisterClipboardFormatW(fmt_w.as_ptr());
            if fmt_id != 0 {
                let dmem = GlobalAlloc(GMEM_MOVEABLE, 4);
                if !dmem.is_null() {
                    let dptr = GlobalLock(dmem) as *mut u32;
                    if !dptr.is_null() {
                        *dptr = 0;
                        GlobalUnlock(dmem);
                    }
                    SetClipboardData(fmt_id, dmem as HANDLE);
                }
            }
        }
        CloseClipboard();
    }
    Ok(json!({
        "ok": true,
        "message": "draft_staged_to_clipboard",
        "char_count": text.chars().count(),
        "privacy_flags_set": flags,
        "user_action_required": "请切换至目标聊天输入框，手动按 Ctrl+V 粘贴并自行确认后发送。",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
