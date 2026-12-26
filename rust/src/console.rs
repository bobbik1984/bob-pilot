//! Pure-Rust embedded loopback-only Geek "Advanced" Web Console (zero new crates).
//! Enforces strict Host validation (anti-DNS-rebinding) and per-session random bearer token.

use crate::brain::{
    load_console_brain_state, ping_model_connectivity,
    save_console_brain_config, save_provider_key_slot,
};
use crate::mcp::build_connect_spec;
use crate::safety::KillSwitch;
use crate::state::{
    clear_recent_chat, load_agents_md, load_prefs, read_budget_status,
    save_agents_md, save_prefs_patch, AuditLogger,
};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CONSOLE_HTML: &str = include_str!("console.html");
mod onboarding;

struct ConsoleHandle {
    port: u16,
    token: String,
}

impl ConsoleHandle {
    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/?token={}", self.port, self.token)
    }
}

fn console_singleton() -> &'static Mutex<Option<ConsoleHandle>> {
    static HANDLE: OnceLock<Mutex<Option<ConsoleHandle>>> = OnceLock::new();
    HANDLE.get_or_init(|| Mutex::new(None))
}

fn generate_session_token() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let stack_addr = (&nanos as *const u64) as usize as u64;

    let mix = |mut x: u64| -> u64 {
        x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    };
    let a = mix(nanos ^ pid.rotate_left(17));
    let b = mix(seq ^ stack_addr.rotate_left(29) ^ a);
    format!("{a:016x}{b:016x}")
}

/// Ensures the loopback console server is running for `state_root` and returns its tokenized URL.
pub fn ensure_console_started(state_root: PathBuf) -> Result<String, String> {
    let mut guard = console_singleton()
        .lock()
        .map_err(|_| "console mutex poisoned".to_string())?;
    if let Some(h) = guard.as_ref() {
        return Ok(h.url());
    }
    let handle = start_console_listener(state_root)?;
    let url = handle.url();
    *guard = Some(handle);
    Ok(url)
}

fn start_console_listener(state_root: PathBuf) -> Result<ConsoleHandle, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("bind loopback console failed: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?
        .port();
    let token = generate_session_token();
    let tok_srv = token.clone();

    std::thread::spawn(move || {
        for incoming in listener.incoming() {
            let Ok(mut stream) = incoming else { continue };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
            handle_connection(&mut stream, &state_root, port, &tok_srv);
        }
    });

    Ok(ConsoleHandle { port, token })
}

/// Computes a DPI-aware centered desktop rectangle `(x, y, w, h)` clamped to the primary screen.
pub fn compute_centered_console_rect(screen_w: i32, screen_h: i32, scale: f32) -> (i32, i32, i32, i32) {
    let s = scale.clamp(1.0, 2.5);
    let target_w = (960.0 * s).round() as i32;
    let target_h = (840.0 * s).round() as i32;
    let w = target_w.min((screen_w - 48).max(720));
    let h = target_h.min((screen_h - 64).max(560));
    let x = ((screen_w - w) / 2).max(16);
    let y = ((screen_h - h) / 2).max(16);
    (x, y, w, h)
}

const WM_WIN_CMD: u32 = 0x8000 + 88;
const WIN_CMD_DRAG: usize = 1;
const WIN_CMD_MINIMIZE: usize = 2;
const WIN_CMD_TOGGLE_MAX: usize = 3;
const WIN_CMD_CLOSE: usize = 4;
#[cfg(windows)]
const WIN_CMD_THEME: usize = 5;

#[cfg(windows)]
static CONSOLE_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

#[cfg(windows)]
pub fn is_console_window_open() -> bool {
    let raw = CONSOLE_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        return false;
    }
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(raw as windows_sys::Win32::Foundation::HWND) != 0
    }
}

#[cfg(not(windows))]
pub fn is_console_window_open() -> bool {
    false
}

/// Starts the embedded console (if not running) and opens it inside a true native Win32
/// desktop window owned by `bob-pilot.exe` (embedded WebView2 with isolated data directory,
/// zero Microsoft Edge sync popups or browser chrome).
pub fn open_advanced_console(state_root: &Path) -> Result<String, String> {
    open_console_for_owner(state_root, 0)
}

pub fn open_console_for_owner(state_root: &Path, owner: isize) -> Result<String, String> {
    open_window(state_root, owner, false)
}

#[cfg(windows)]
pub fn needs_setup(root: &Path) -> bool {
    onboarding::needs_setup(root)
}

#[cfg(windows)]
pub fn welcome_if_needed(root: &Path, owner: isize) -> bool {
    needs_setup(root) && open_window(root, owner, true).is_ok()
}

fn open_window(state_root: &Path, owner: isize, welcome: bool) -> Result<String, String> {
    let mut url = ensure_console_started(state_root.to_path_buf())?;
    if welcome {
        url.push_str("#welcome");
    }
    #[cfg(windows)]
    {
        if is_console_window_open() {
            let h = CONSOLE_HWND.load(Ordering::Relaxed) as windows_sys::Win32::Foundation::HWND;
            unsafe {
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
                };
                if IsIconic(h) != 0 {
                    ShowWindow(h, SW_RESTORE);
                } else {
                    ShowWindow(h, SW_SHOW);
                }
                SetForegroundWindow(h);
            }
            return Ok(url);
        }
        static OPENING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if OPENING.swap(true, Ordering::AcqRel) {
            return Ok(url);
        }
        let root_clone = state_root.to_path_buf();
        let url_clone = url.clone();
        std::thread::spawn(move || {
            if win32_native::run_native_webview_window(&root_clone, &url_clone, owner).is_err() && !welcome {
                let gate = crate::safety::ActionGate::from_state_root(&root_clone);
                let _ = crate::win32_desktop::open_url_in_user_browser(&url_clone, &gate);
            }
            OPENING.store(false, Ordering::Release);
        });
    }
    Ok(url)
}

#[cfg(windows)]
mod win32_native {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::sync::mpsc;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2Controller, ICoreWebView2Settings4,
    };
    use webview2_com::{
        CreateCoreWebView2ControllerCompletedHandler,
        CreateCoreWebView2EnvironmentCompletedHandler,
    };
    use windows::core::{Interface, PCWSTR, w};
    use windows::Win32::Foundation::{E_POINTER, HWND as WinHwnd, RECT as WinRect};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        FillRect, GetStockObject, InvalidateRect, SetDCBrushColor, DC_BRUSH, HDC,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, VK_LBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW,
        GetSystemMetrics, GetWindowRect, IsZoomed, LoadCursorW, PostMessageW, PostQuitMessage,
        RegisterClassW, SendMessageW, SetForegroundWindow, ShowWindow, TranslateMessage,
        HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP,
        HTTOPLEFT, HTTOPRIGHT, IDC_ARROW, MSG, SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SW_MAXIMIZE,
        SW_MINIMIZE, SW_RESTORE, SW_SHOW, WM_CLOSE, WM_DESTROY, WM_NCCALCSIZE, WM_NCHITTEST,
        WM_NCLBUTTONDOWN, WM_SIZE, WNDCLASSW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
        WM_ERASEBKGND, WS_CLIPCHILDREN, WS_SYSMENU, WS_THICKFRAME,
    };

    #[repr(C)]
    struct DwmMargins {
        cx_left: i32,
        cx_right: i32,
        cy_top: i32,
        cy_bottom: i32,
    }

    #[repr(C)]
    struct NcCalcSizeParams {
        rgrc: [RECT; 3],
        lppos: *mut std::ffi::c_void,
    }

    extern "system" {
        fn DwmExtendFrameIntoClientArea(hwnd: HWND, margins: *const DwmMargins) -> i32;
    }

    thread_local! {
        static CONTROLLER: RefCell<Option<ICoreWebView2Controller>> = const { RefCell::new(None) };
        static DARK_FRAME: Cell<bool> = const { Cell::new(true) };
    }

    // Keep the exposed resize strip in the same palette as the WebView.
    // The window class survives a close/reopen, so it must not own a theme brush.
    fn frame_color(dark: bool) -> u32 {
        if dark { 0x0A0A0A } else { 0xFAFAFA }
    }

    #[test]
    fn resize_strip_matches_webview_in_both_themes() {
        let (dark, light) = CONSOLE_HTML.split_once("html[data-theme=\"light\"]").unwrap();
        for (is_dark, rules) in [(true, dark), (false, light)] {
            let [r, g, b, _] = frame_color(is_dark).to_le_bytes();
            assert!(rules.contains(&format!("--bg-root: #{r:02x}{g:02x}{b:02x};")));
        }
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop with WebView2"]
    fn native_frame_follows_the_theme_and_reopens() {
        use std::sync::atomic::AtomicBool;
        use std::time::Instant;
        use windows_sys::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            KillTimer, SetTimer, SetWindowPos, SWP_NOMOVE, SWP_NOZORDER,
        };
        // Use the real WebView button on its STA thread. No system input.
        static TOGGLE: AtomicBool = AtomicBool::new(false);
        unsafe extern "system" fn tick(_: HWND, _: u32, _: usize, _: u32) {
            if !TOGGLE.swap(false, Ordering::Relaxed) { return; }
            CONTROLLER.with(|cell| {
                if let Some(wv) = cell.borrow().as_ref().and_then(|c| c.CoreWebView2().ok()) {
                    let _ = wv.ExecuteScript(w!("document.getElementById('themeToggleBtn')?.click()"), None);
                }
            });
        }
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let server = start_console_listener(root.to_path_buf()).unwrap();
        let wait = |check: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !check() {
                assert!(start.elapsed() < Duration::from_secs(12), "frame check timed out");
                std::thread::sleep(Duration::from_millis(80));
            }
        };
        for initial_dark in [true, false] {
            let url = server.url();
            let path = root.to_owned();
            let ui = std::thread::spawn(move || unsafe {
                let timer = SetTimer(std::ptr::null_mut(), 0, 60, Some(tick));
                let result = run_native_webview_window(&path, &url, 0);
                KillTimer(std::ptr::null_mut(), timer);
                result
            });
            wait(&is_console_window_open);
            let h = CONSOLE_HWND.load(Ordering::Relaxed) as HWND;
            let check_edges = |dark: bool| unsafe {
                let mut rect: RECT = std::mem::zeroed();
                GetClientRect(h, &mut rect);
                let (w, height) = (rect.right, rect.bottom);
                let dc = GetDC(h);
                let colors = [(2,height/2),(w-3,height/2),(w/2,2),(w/2,height-3)]
                    .map(|(x,y)| GetPixel(dc,x,y));
                ReleaseDC(h, dc);
                colors == [frame_color(dark); 4]
            };
            wait(&|| check_edges(initial_dark));
            std::thread::sleep(Duration::from_millis(1500));
            for _ in 0..12 {
                if (load_prefs(root).theme != "light") != initial_dark { break; }
                if !ui.is_finished() {
                    TOGGLE.store(true, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            assert_ne!(load_prefs(root).theme != "light", initial_dark);
            wait(&|| check_edges(!initial_dark));
            unsafe {
                SetWindowPos(h, std::ptr::null_mut(), 0, 0, 810, 620, SWP_NOMOVE | SWP_NOZORDER);
                wait(&|| check_edges(!initial_dark));
                SendMessageW(h, WM_WIN_CMD, WIN_CMD_TOGGLE_MAX, 0);
                wait(&|| IsZoomed(h) != 0);
                SendMessageW(h, WM_WIN_CMD, WIN_CMD_TOGGLE_MAX, 0);
                wait(&|| IsZoomed(h) == 0 && check_edges(!initial_dark));
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
            ui.join().unwrap().unwrap();
        }
    }

    #[test]
    #[ignore = "interactive WebView2 with an empty isolated profile"]
    fn native_welcome_saves_once_without_a_probe() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};
        // Only drive the embedded page in this test process. No desktop input.
        unsafe extern "system" fn tick(_: HWND, _: u32, _: usize, _: u32) {
            CONTROLLER.with(|cell| {
                let Some(wv) = cell.try_borrow().ok().and_then(|c|
                    c.as_ref().and_then(|ctrl| ctrl.CoreWebView2().ok())) else { return };
                let script = wide(r#"(() => {
                    const pick = id => document.getElementById('setup'+id);
                    if (!pick('Provider')?.options.length || pick('').hidden) return;
                    const logo = document.querySelector('#setup .wordmark svg').getBoundingClientRect();
                    const position = [logo.x, logo.y, pick('Title').getBoundingClientRect().top].join(',');
                    if (!pick('Done').hidden) {
                        if (position === pick('Form').dataset.origin &&
                            !pick('Key').value && !pick('Result').textContent) pick('Finish').click();
                        return;
                    }
                    if (pick('Form').dataset.submitted) return;
                    pick('Form').dataset.origin = position;
                    pick('Form').dataset.submitted = 'yes';
                    pick('Provider').selectedIndex=1;
                    pick('Provider').dispatchEvent(new Event('change'));
                    pick('Key').value='local-fixture-only';
                    pick('Key').dispatchEvent(new Event('input'));
                    pick('Save').click();
                })()"#);
                let _ = wv.ExecuteScript(PCWSTR(script.as_ptr()), None);
            });
        }
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        assert!(onboarding::needs_setup(root));
        let server = start_console_listener(root.to_owned()).unwrap();
        let url = format!("{}#welcome", server.url());
        let path = root.to_owned();
        let window = std::thread::spawn(move || unsafe {
            let timer = SetTimer(std::ptr::null_mut(), 0, 220, Some(tick));
            let result = run_native_webview_window(&path, &url, 0);
            KillTimer(std::ptr::null_mut(), timer);
            result
        });
        for _ in 0..180 {
            if window.is_finished() { break; }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(window.is_finished(), "check setup completion, secret clearing and logo alignment");
        window.join().unwrap().unwrap();
        let prefs = load_prefs(root);
        assert!(prefs.control_mode == "observe");
        let cfg = crate::brain::BrainConfig::load(root);
        assert!(!cfg.api_key.is_empty());
        assert_eq!(cfg.supports_vision, cfg.catalog.model(&cfg.provider, &cfg.model).is_some_and(|m| m.vision()));
        assert!(!onboarding::needs_setup(root));
    }

    unsafe fn apply_frame_theme(hwnd: HWND, dark: bool) {
        DARK_FRAME.set(dark);
        let enabled = i32::from(dark);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &enabled as *const _ as _, 4);
        // The page already draws its own subtle separator. Older Windows can
        // ignore this attribute; the native resize area is painted separately.
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32, &DWMWA_COLOR_NONE as *const _ as _, 4);
        InvalidateRect(hwnd, std::ptr::null(), 1);
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn apply_wv_bounds(hwnd: HWND, ctrl: &ICoreWebView2Controller) {
        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetClientRect(hwnd, &mut rc);
        let rim = if IsZoomed(hwnd) != 0 { 0 } else { 4 };
        let _ = ctrl.SetBounds(WinRect {
            left: rim,
            top: rim,
            right: (rc.right - rim).max(1),
            bottom: (rc.bottom - rim).max(1),
        });
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_ERASEBKGND => {
                let dc = wparam as HDC;
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(hwnd, &mut rc);
                let previous = SetDCBrushColor(dc, frame_color(DARK_FRAME.get()));
                FillRect(dc, &rc, GetStockObject(DC_BRUSH));
                SetDCBrushColor(dc, previous);
                1
            }
            WM_NCCALCSIZE => {
                if wparam != 0 && IsZoomed(hwnd) != 0 {
                    let params = &mut *(lparam as *mut NcCalcSizeParams);
                    let pad = GetSystemMetrics(SM_CXSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER);
                    params.rgrc[0].left += pad;
                    params.rgrc[0].top += pad;
                    params.rgrc[0].right -= pad;
                    params.rgrc[0].bottom -= pad;
                }
                0
            }
            WM_NCHITTEST => {
                if IsZoomed(hwnd) == 0 {
                    let px = (lparam & 0xFFFF) as i16 as i32;
                    let py = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                    let mut wr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                    GetWindowRect(hwnd, &mut wr);
                    let edge = 7;
                    let left = px < wr.left + edge;
                    let right = px >= wr.right - edge;
                    let top = py < wr.top + edge;
                    let bottom = py >= wr.bottom - edge;
                    let hit = match (left, right, top, bottom) {
                        (true, _, true, _) => HTTOPLEFT,
                        (_, true, true, _) => HTTOPRIGHT,
                        (true, _, _, true) => HTBOTTOMLEFT,
                        (_, true, _, true) => HTBOTTOMRIGHT,
                        (true, _, _, _) => HTLEFT,
                        (_, true, _, _) => HTRIGHT,
                        (_, _, true, _) => HTTOP,
                        (_, _, _, true) => HTBOTTOM,
                        _ => HTCLIENT,
                    };
                    if hit != HTCLIENT {
                        return hit as LRESULT;
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_SIZE => {
                CONTROLLER.with(|cell| {
                    if let Some(ctrl) = cell.borrow().as_ref() {
                        apply_wv_bounds(hwnd, ctrl);
                    }
                });
                0
            }
            m if m == WM_WIN_CMD => {
                match wparam {
                    WIN_CMD_THEME => {
                        let dark = lparam != 0;
                        if DARK_FRAME.get() != dark {
                            apply_frame_theme(hwnd, dark);
                        }
                    }
                    WIN_CMD_DRAG => {
                        if (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 {
                            ReleaseCapture();
                            SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                        }
                    }
                    WIN_CMD_MINIMIZE => {
                        use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindow, GW_OWNER, SW_HIDE};
                        let cmd = if GetWindow(hwnd, GW_OWNER).is_null() { SW_MINIMIZE } else { SW_HIDE };
                        ShowWindow(hwnd, cmd);
                    }
                    WIN_CMD_TOGGLE_MAX => {
                        if IsZoomed(hwnd) != 0 {
                            ShowWindow(hwnd, SW_RESTORE);
                        } else {
                            ShowWindow(hwnd, SW_MAXIMIZE);
                        }
                    }
                    WIN_CMD_CLOSE => {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                    _ => {}
                }
                0
            }
            WM_DESTROY => {
                CONTROLLER.with(|cell| {
                    if let Some(ctrl) = cell.borrow_mut().take() {
                        let _ = ctrl.Close();
                    }
                });
                CONSOLE_HWND.store(0, Ordering::Relaxed);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn run_native_webview_window(state_root: &Path, url: &str, owner: isize) -> Result<(), String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let prefs = load_prefs(state_root);
        let is_dark = prefs.theme != "light";
        let m = crate::win32_desktop::get_screen_metrics();
        let (x, y, w, h) = compute_centered_console_rect(m.primary_width, m.primary_height, m.scale);

        let user_data_dir = state_root.join("console_webview_data");
        let _ = std::fs::create_dir_all(&user_data_dir);
        let user_data_w = wide(&user_data_dir.to_string_lossy());
        let url_w = wide(url);

        unsafe {
            let cls = wide("BobPilotConsoleNativeWin");
            let title = wide("BobPilot · 高级设置");
            let hinst = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: crate::hud::window_icon(),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: cls.as_ptr(),
            };
            RegisterClassW(&wc);

            let style = WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU;
            // The HUD has no taskbar button. Only a separately launched
            // console should have one. Keep the native, resizable WebView2.
            let hwnd = CreateWindowExW(
                if owner == 0 { 0 } else { windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW },
                cls.as_ptr(),
                title.as_ptr(),
                style,
                x, y, w, h,
                owner as HWND,
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                CoUninitialize();
                return Err("CreateWindowExW failed".to_string());
            }
            use windows_sys::Win32::UI::WindowsAndMessaging::{WM_SETICON, ICON_SMALL, ICON_BIG};
            for size in [ICON_SMALL, ICON_BIG] {
                let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd).max(96);
                let px = if size == ICON_SMALL { 16 } else { 32 };
                let icon = crate::hud::app_icon((px * dpi / 96) as i32);
                SendMessageW(hwnd, WM_SETICON, size as usize, icon as isize);
            }
            CONSOLE_HWND.store(hwnd as isize, Ordering::Relaxed);

            // Win11 rounded corners (33) & subtle DWM drop shadow (zero native titlebar).
            let corner_pref: i32 = 2;
            let _ = DwmSetWindowAttribute(hwnd, 33, &corner_pref as *const _ as *const _, 4);
            let margins = DwmMargins { cx_left: 1, cx_right: 1, cy_top: 1, cy_bottom: 1 };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            apply_frame_theme(hwnd, is_dark);

            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);

            let env_res = {
                let (tx, rx) = mpsc::channel();
                CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
                    Box::new(move |handler| {
                        CreateCoreWebView2EnvironmentWithOptions(
                            PCWSTR::null(),
                            PCWSTR(user_data_w.as_ptr()),
                            None,
                            &handler,
                        )
                        .map_err(webview2_com::Error::WindowsError)
                    }),
                    Box::new(move |hr, env| {
                        hr?;
                        let _ = tx.send(env.ok_or_else(|| windows::core::Error::from(E_POINTER)));
                        Ok(())
                    }),
                )
                .map_err(|e| format!("WebView2 env init failed: {e}"))?;
                rx.recv()
                    .map_err(|_| "WebView2 env channel closed".to_string())?
                    .map_err(|e| format!("WebView2 env error: {e}"))
            };
            let env = match env_res {
                Ok(e) => e,
                Err(msg) => {
                    windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
                    CoUninitialize();
                    return Err(msg);
                }
            };

            let win_hwnd = WinHwnd(hwnd as *mut _);
            let ctrl_res = {
                let (tx, rx) = mpsc::channel();
                CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
                    Box::new(move |handler| {
                        env.CreateCoreWebView2Controller(win_hwnd, &handler)
                            .map_err(webview2_com::Error::WindowsError)
                    }),
                    Box::new(move |hr, ctrl| {
                        hr?;
                        let _ = tx.send(ctrl.ok_or_else(|| windows::core::Error::from(E_POINTER)));
                        Ok(())
                    }),
                )
                .map_err(|e| format!("WebView2 controller init failed: {e}"))?;
                rx.recv()
                    .map_err(|_| "WebView2 controller channel closed".to_string())?
                    .map_err(|e| format!("WebView2 controller error: {e}"))
            };
            let ctrl = match ctrl_res {
                Ok(c) => c,
                Err(msg) => {
                    windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
                    CoUninitialize();
                    return Err(msg);
                }
            };

            apply_wv_bounds(hwnd, &ctrl);
            let _ = ctrl.SetIsVisible(true);

            if let Ok(wv) = ctrl.CoreWebView2() {
                if let Ok(settings) = wv.Settings() {
                    let _ = settings.SetIsStatusBarEnabled(false);
                    let _ = settings.SetAreDefaultContextMenusEnabled(true);
                    let _ = settings.SetIsZoomControlEnabled(false);
                    if let Ok(privacy) = settings.cast::<ICoreWebView2Settings4>() {
                        let _ = privacy.SetIsPasswordAutosaveEnabled(false);
                        let _ = privacy.SetIsGeneralAutofillEnabled(false);
                    }
                }
                let _ = wv.Navigate(PCWSTR(url_w.as_ptr()));
            }
            // Keep title strictly clean (avoid unused import warning on `w!`).
            let _ = w!("BobPilot");

            CONTROLLER.with(|cell| {
                *cell.borrow_mut() = Some(ctrl);
            });

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            CoUninitialize();
        }
        Ok(())
    }
}

fn is_allowed_host(host: &str, port: u16) -> bool {
    let h = host.trim().to_ascii_lowercase();
    h == format!("127.0.0.1:{port}")
        || h == format!("localhost:{port}")
        || h == "127.0.0.1"
        || h == "localhost"
}

fn extract_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=')?;
        if k == key {
            return Some(v.to_string());
        }
    }
    None
}

fn write_http_response(stream: &mut TcpStream, status: u16, reason: &str, content_type: &str, body: &[u8]) {
    let hdr = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(hdr.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn write_json(stream: &mut TcpStream, status: u16, val: &Value) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Error",
    };
    let body = serde_json::to_vec(val).unwrap_or_else(|_| b"{}".to_vec());
    write_http_response(stream, status, reason, "application/json; charset=utf-8", &body);
}

#[derive(Debug)]
struct ParsedHttp {
    method: String,
    path: String,
    query: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_http_request(stream: &mut TcpStream) -> Option<ParsedHttp> {
    let mut buf = vec![0u8; 8192];
    let mut acc: Vec<u8> = Vec::with_capacity(8192);
    let header_end;
    loop {
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        acc.extend_from_slice(&buf[..n]);
        if let Some(pos) = acc.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if acc.len() > 64 * 1024 {
            return None;
        }
    }

    let hdr_str = std::str::from_utf8(&acc[..header_end]).ok()?;
    let mut lines = hdr_str.split("\r\n");
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_ascii_uppercase();
    let target = parts.next()?;
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.to_string(), String::new()),
    };

    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_len = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0)
        .min(512 * 1024);

    let mut body = acc[header_end..].to_vec();
    while body.len() < content_len {
        let need = (content_len - body.len()).min(buf.len());
        let n = stream.read(&mut buf[..need]).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
    }
    body.truncate(content_len);

    Some(ParsedHttp {
        method,
        path,
        query,
        headers,
        body,
    })
}

fn compute_mcp_latency_stats(entries: &[Value]) -> Value {
    let mut map: HashMap<String, (u64, u64, u64)> = HashMap::new(); // (count, sum_ms, max_ms)
    for e in entries {
        if e.get("event").and_then(|v| v.as_str()) != Some("mcp_tool_call") {
            continue;
        }
        let tool = e.get("tool").and_then(|v| v.as_str()).unwrap_or("unknown");
        let ms = e.get("duration_ms").and_then(|v| v.as_u64()).unwrap_or(0);
        let entry = map.entry(tool.to_string()).or_insert((0, 0, 0));
        entry.0 += 1;
        entry.1 += ms;
        if ms > entry.2 {
            entry.2 = ms;
        }
    }
    let mut rows: Vec<Value> = map
        .into_iter()
        .map(|(tool, (cnt, sum, max_ms))| {
            let avg = if cnt > 0 { sum / cnt } else { 0 };
            json!({ "tool": tool, "count": cnt, "avg_ms": avg, "max_ms": max_ms })
        })
        .collect();
    rows.sort_by(|a, b| {
        b["avg_ms"]
            .as_u64()
            .unwrap_or(0)
            .cmp(&a["avg_ms"].as_u64().unwrap_or(0))
    });
    json!(rows)
}

fn unread_apps(root:&Path)->Vec<Value>{
    #[cfg(windows)]
    {crate::consent::unread_apps::list(root)}
    #[cfg(not(windows))]
    {let _=root; vec![]}
}
fn build_console_state(state_root: &Path) -> Value {
    let mut brain = load_console_brain_state(state_root);
    let catalog = brain["catalog"].take();
    let setup = onboarding::choices(state_root, &brain, &catalog);
    let prefs = load_prefs(state_root);
    // renderAll() uses this same preference on each refresh, including changes
    // made from the HUD. Only the window thread may repaint the native frame.
    #[cfg(windows)]
    {
        let hwnd = CONSOLE_HWND.load(Ordering::Relaxed) as windows_sys::Win32::Foundation::HWND;
        if !hwnd.is_null() {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hwnd, WM_WIN_CMD, WIN_CMD_THEME, (prefs.theme != "light") as isize,
                );
            }
        }
    }
    let budget = read_budget_status(state_root);
    let ks = KillSwitch::new(state_root).status();
    let agents_md = load_agents_md(state_root);
    let chat_turns = {
        #[cfg(windows)]
        {crate::hud::debug_history::History::open(state_root).len()}
        #[cfg(not(windows))]
        {crate::state::load_recent_chat(state_root).len()}
    };
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("bob-pilot.exe"));
    let connect = build_connect_spec(state_root, &exe);
    let audit = AuditLogger::new(state_root).tail(60);
    let latency = compute_mcp_latency_stats(&audit);
    json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "state_root": state_root.display().to_string(),
        "brain": brain,
        "setup": setup,
        "catalog": catalog,
        "prefs": prefs,
        "unread_apps": unread_apps(state_root),
        "budget": budget,
        "kill_switch": ks,
        "agents_md": agents_md,
        "intents":crate::intent::settings(state_root),
        "chat_turns": chat_turns,
        "connect": connect,
        "mcp_latency": latency,
        "audit_tail": audit,
    })
}

fn handle_connection(stream: &mut TcpStream, state_root: &Path, port: u16, token: &str) {
    let Some(req) = read_http_request(stream) else {
        return;
    };
    let host = req.headers.get("host").map(String::as_str).unwrap_or("");
    if !is_allowed_host(host, port) {
        write_json(stream, 403, &json!({ "ok": false, "error": "forbidden_host" }));
        return;
    }

    // Main HTML requires ?token=<tok>
    if req.method == "GET" && (req.path == "/" || req.path == "/index.html") {
        let qtok = extract_query_param(&req.query, "token").unwrap_or_default();
        if qtok != token {
            write_http_response(
                stream,
                401,
                "Unauthorized",
                "text/plain; charset=utf-8",
                b"Unauthorized: open this console from BobPilot right-click menu or `bob-pilot console`.",
            );
            return;
        }
        let injected = format!(
            "<script>window.__BP_TOKEN__={};</script></head>",
            serde_json::to_string(token).unwrap_or_else(|_| "\"\"".into())
        );
        let html = CONSOLE_HTML.replacen("</head>", &injected, 1)
            .replacen("<!-- onboarding -->", include_str!("console/onboarding.html"), 1);
        write_http_response(stream, 200, "OK", "text/html; charset=utf-8", html.as_bytes());
        return;
    }

    if !req.path.starts_with("/api/") {
        write_json(stream, 404, &json!({ "ok": false, "error": "not_found" }));
        return;
    }

    // All API routes require X-BobPilot-Token header.
    let hdr_tok = req
        .headers
        .get("x-bobpilot-token")
        .map(String::as_str)
        .unwrap_or("");
    if hdr_tok != token {
        write_json(stream, 401, &json!({ "ok": false, "error": "unauthorized" }));
        return;
    }

    let body_json: Value = if req.body.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&req.body).unwrap_or_else(|_| json!({}))
    };

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/state") => {
            write_json(stream, 200, &build_console_state(state_root));
        }
        ("POST", "/api/catalog/refresh") => {
            let catalog = crate::model_catalog::refresh_view(state_root);
            write_json(stream, 200, &json!({"ok":true, "catalog":catalog}));
        }
        ("POST", "/api/onboarding") => match onboarding::save(state_root, &body_json) {
            Ok(()) => write_json(stream, 200, &json!({"ok":true})),
            Err(code) => write_json(stream, 400, &json!({"ok":false,"error":code})),
        },
        ("POST", "/api/brain") => match save_console_brain_config(state_root, &body_json) {
            Ok(brain) => write_json(stream, 200, &json!({ "ok": true, "brain": brain })),
            Err(e) => write_json(stream, 400, &json!({ "ok": false, "error": e })),
        },
        ("POST", "/api/provider-key") => {
            let prov = body_json.get("provider").and_then(|v| v.as_str()).unwrap_or("");
            let base = body_json.get("base_url").and_then(|v| v.as_str()).unwrap_or("");
            let key_opt = body_json.get("api_key").and_then(|v| v.as_str());
            let clear = body_json.get("clear").and_then(|v| v.as_bool()).unwrap_or(false);
            match save_provider_key_slot(state_root, prov, base, key_opt, clear) {
                Ok(brain) => write_json(stream, 200, &json!({ "ok": true, "brain": brain })),
                Err(e) => write_json(stream, 400, &json!({ "ok": false, "error": e })),
            }
        }
        ("POST", "/api/brain/ping") => {
            let prov = body_json.get("provider").and_then(|v| v.as_str()).unwrap_or("");
            let model = body_json.get("model").and_then(|v| v.as_str()).unwrap_or("");
            let base = body_json.get("base_url").and_then(|v| v.as_str()).unwrap_or("");
            let tl = body_json.get("thinking_level").and_then(|v| v.as_str()).unwrap_or("off");
            let res = ping_model_connectivity(state_root, prov, model, base, tl);
            write_json(stream, 200, &res);
        }
        #[cfg(windows)]
        ("POST", "/api/unread/revoke") => {
            let ok=body_json["id"].as_str().is_some_and(|id|crate::consent::unread_apps::revoke(state_root,id));
            write_json(stream,200,&json!({"ok":ok}));
        }
        ("POST", "/api/prefs") => {
            let patch: Map<String, Value> = body_json.as_object().cloned().unwrap_or_default();
            match save_prefs_patch(state_root, &patch) {
                Ok(prefs) => write_json(stream, 200, &json!({ "ok": true, "prefs": prefs })),
                Err(e) => write_json(stream, 400, &json!({ "ok": false, "error": e })),
            }
        }
        ("POST", "/api/intents") => {
            let response=crate::intent::manage(state_root,&body_json);
            write_json(stream,200,&response);
        }
        ("POST", "/api/agents-md") => {
            let content = body_json.get("content").and_then(|v| v.as_str()).unwrap_or("");
            match save_agents_md(state_root, content) {
                Ok(()) => write_json(stream, 200, &json!({ "ok": true })),
                Err(e) => write_json(stream, 400, &json!({ "ok": false, "error": e })),
            }
        }
        ("POST", "/api/kill-switch") => {
            let ks = KillSwitch::new(state_root);
            let mode = body_json.get("mode").and_then(|v| v.as_str()).unwrap_or("status");
            let res = match mode {
                "trigger" => ks.trigger(body_json.get("reason").and_then(|v| v.as_str()).unwrap_or("console_stop")),
                "reset" => ks.reset(),
                _ => Ok(ks.status()),
            };
            match res {
                Ok(st) => write_json(stream, 200, &json!({ "ok": true, "kill_switch": st })),
                Err(e) => write_json(stream, 400, &json!({ "ok": false, "error": e })),
            }
        }
        #[cfg(windows)]
        ("GET", "/api/diagnostics/history") => {
            let history = crate::hud::debug_history::History::open(state_root);
            write_json(stream, 200, &json!({"steps": history.diagnostics(),
                "candidate": option_env!("BOB_PILOT_PREVIEW_TAG")}));
        }
        ("POST", "/api/diagnostics/export") => match crate::diagnostics::export(state_root) {
            Ok(path) => {
                #[cfg(windows)]
                if let Some(dir) = path.parent() {
                    let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
                }
                write_json(stream, 200, &json!({"ok":true,"file":path.file_name().and_then(|s| s.to_str())}));
            }
            Err(_) => write_json(stream, 500, &json!({"error":"export_failed"})),
        },
        ("POST", "/api/chat/clear") => match clear_recent_chat(state_root) {
            Ok(()) => write_json(stream, 200, &json!({ "ok": true, "chat_turns": 0 })),
            Err(e) => write_json(stream, 400, &json!({ "ok": false, "error": e })),
        },
        ("POST", "/api/window") => {
            let action = body_json.get("action").and_then(|v| v.as_str()).unwrap_or("");
            let code = match action {
                "drag" => WIN_CMD_DRAG,
                "minimize" => WIN_CMD_MINIMIZE,
                "maximize" => WIN_CMD_TOGGLE_MAX,
                "close" => WIN_CMD_CLOSE,
                _ => 0,
            };
            #[cfg(windows)]
            if code != 0 && is_console_window_open() {
                let h = CONSOLE_HWND.load(Ordering::Relaxed) as windows_sys::Win32::Foundation::HWND;
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(h, WM_WIN_CMD, code, 0);
                }
            }
            write_json(stream, 200, &json!({ "ok": code != 0 }));
        }
        _ => write_json(stream, 404, &json!({ "ok": false, "error": "not_found" })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_request_parser_rejects_bad_host_and_missing_token() {
        assert!(is_allowed_host("127.0.0.1:54321", 54321));
        assert!(is_allowed_host("localhost:54321", 54321));
        assert!(!is_allowed_host("evil.example.com:54321", 54321));
        assert_eq!(extract_query_param("token=abc123&x=1", "token").as_deref(), Some("abc123"));
        assert!(extract_query_param("x=1", "token").is_none());
    }

    #[test]
    fn centered_console_rect_clamps_to_screen() {
        let (x, y, w, h) = compute_centered_console_rect(1920, 1080, 1.0);
        assert_eq!((w, h), (960, 840));
        assert_eq!(x, 480);
        assert_eq!(y, 120);
        let (hx, hy, hw, hh) = compute_centered_console_rect(2560, 1600, 1.5);
        assert_eq!((hw, hh), (1440, 1260));
        assert!(hx > 0 && hy > 0);
        let (sx, sy, sw, sh) = compute_centered_console_rect(800, 600, 1.0);
        assert_eq!((sw, sh), (752, 560));
        assert!(sx >= 16 && sy >= 16);
    }

    #[test]
    fn console_server_serves_auth_state_and_rejects_unauth() {
        let td = tempfile::tempdir().unwrap();
        let handle = start_console_listener(td.path().to_path_buf()).unwrap();
        let addr = format!("127.0.0.1:{}", handle.port);

        let send_raw = |req: &str| -> String {
            let mut s = TcpStream::connect(&addr).unwrap();
            s.write_all(req.as_bytes()).unwrap();
            s.flush().unwrap();
            let mut out = String::new();
            let _ = s.read_to_string(&mut out);
            out
        };

        for (method, action) in [("GET","history"), ("POST","export")] {
            let req = format!("{method} /api/diagnostics/{action} HTTP/1.1\r\nHost: {addr}\r\nContent-Length: 0\r\n");
            assert!(send_raw(&format!("{req}\r\n")).starts_with("HTTP/1.1 401"));
            #[cfg(windows)]
            if action == "history" {
                let result = send_raw(&format!("{req}X-BobPilot-Token: {}\r\n\r\n", handle.token));
                assert!(result.starts_with("HTTP/1.1 200") && result.contains("\"steps\":\"\""));
            }
        }
        assert!(!td.path().join("diagnostics").exists());

        // Bad Host -> 403
        let r_host = send_raw(&format!("GET /api/state HTTP/1.1\r\nHost: evil.com\r\nX-BobPilot-Token: {}\r\n\r\n", handle.token));
        assert!(r_host.starts_with("HTTP/1.1 403"), "got: {r_host}");

        // Missing token -> 401
        let r_unauth = send_raw(&format!("GET /api/state HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", handle.port));
        assert!(r_unauth.starts_with("HTTP/1.1 401"), "got: {r_unauth}");

        let refresh = format!("POST /api/catalog/refresh HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: 2\r\n", handle.port);
        assert!(send_raw(&format!("{refresh}\r\n{{}}")).starts_with("HTTP/1.1 401"));
        let result = send_raw(&format!("{refresh}X-BobPilot-Token: {}\r\n\r\n{{}}", handle.token));
        assert!(result.starts_with("HTTP/1.1 200"));
        assert!(result.contains("\"refresh_status\":\"disabled\""));
        assert!(!result.contains("key_hint"));

        let body=r#"{"op":"learning","enabled":false}"#;
        let post=format!("POST /api/intents HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: {}\r\n",handle.port,body.len());
        assert!(send_raw(&format!("{post}\r\n{body}")).starts_with("HTTP/1.1 401"));
        assert!(send_raw(&format!("{post}X-BobPilot-Token: {}\r\n\r\n{body}",handle.token)).contains("\"learning\":false"));
        // Authorized HTML
        let r_html = send_raw(&format!("GET /?token={} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", handle.token, handle.port));
        assert!(r_html.starts_with("HTTP/1.1 200"));
        assert!(r_html.contains("window.__BP_TOKEN__"));
        assert!(r_html.contains("BobPilot"));

        // Authorized /api/state
        let r_state = send_raw(&format!("GET /api/state HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-BobPilot-Token: {}\r\n\r\n", handle.port, handle.token));
        assert!(r_state.starts_with("HTTP/1.1 200"));
        assert!(r_state.contains("\"deepseek-flash\""));
        assert!(r_state.contains("\"qwen4-max\""));
    }
}
