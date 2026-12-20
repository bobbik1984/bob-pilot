//! Pure Win32 per-pixel alpha Spinning Fibonacci Point Cloud Orb HUD (zero WebView2).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrbState {
    Nap,
    Think,
    Stopped,
}

/// Pure software premultiplied-BGRA renderer for the 64-dot 3D Fibonacci sphere.
pub fn render_orb_frame(
    buf: &mut [u8],
    size: u32,
    sim_t: f32,
    state: OrbState,
    poke_gain: f32,
    dark_mode: bool,
) {
    let w = size as usize;
    if buf.len() < w * w * 4 {
        return;
    }
    buf.fill(0);

    let n = 64usize;
    let golden = std::f32::consts::PI * (3.0 - 5.0f32.sqrt());
    let speed = match state {
        OrbState::Think => 1.55,
        OrbState::Nap => 0.34,
        OrbState::Stopped => 0.14,
    };
    let ay = sim_t * speed;
    let ax = 0.38 + (sim_t * 0.35).sin() * 0.14;
    let (sin_y, cos_y) = ay.sin_cos();
    let (sin_x, cos_x) = ax.sin_cos();
    let contract = match state {
        OrbState::Think => 0.87 + 0.07 * (sim_t * 4.2).sin(),
        _ => 1.0,
    } * poke_gain;

    let cx = size as f32 / 2.0;
    let cy = size as f32 / 2.0;
    let base_r = size as f32 * 0.40;

    let mut dots: Vec<(f32, f32, f32)> = Vec::with_capacity(n);
    for i in 0..n {
        let y = 1.0 - (i as f32 / (n - 1) as f32) * 2.0;
        let r = (1.0 - y * y).max(0.0).sqrt();
        let th = golden * i as f32;
        let px = th.cos() * r;
        let pz = th.sin() * r;

        let x1 = px * cos_y - pz * sin_y;
        let z1 = px * sin_y + pz * cos_y;
        let y2 = y * cos_x - z1 * sin_x;
        let z2 = y * sin_x + z1 * cos_x;

        dots.push((cx + x1 * base_r * contract, cy + y2 * base_r * contract, z2));
    }
    dots.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));

    // RGB colors (matching bob-bot / BobPilot HUD tokens).
    let (fr, fg, fb) = match state {
        OrbState::Stopped => (244.0f32, 124.0f32, 120.0f32),
        OrbState::Think => (77.0, 163.0, 255.0),
        OrbState::Nap => {
            if dark_mode { (242.0, 246.0, 255.0) } else { (31.0, 37.0, 51.0) }
        }
    };
    let (rr, rg, rb) = if dark_mode {
        (10.0f32, 14.0f32, 22.0f32)
    } else {
        (255.0f32, 255.0f32, 255.0f32)
    };

    let scale = (size as f32 / 80.0).max(0.8);
    for (dx, dy, dz) in dots {
        let depth = (dz + 1.0) * 0.5;
        let dot_r = (1.2 + 2.0 * depth) * scale;
        let rim_r = dot_r + 1.15 * scale;
        let alpha_scale = (0.28 + 0.72 * depth.powf(1.2)).clamp(0.0, 1.0);

        let x0 = (dx - rim_r - 1.0).floor().max(0.0) as i32;
        let y0 = (dy - rim_r - 1.0).floor().max(0.0) as i32;
        let x1 = (dx + rim_r + 1.0).ceil().min((size - 1) as f32) as i32;
        let y1 = (dy + rim_r + 1.0).ceil().min((size - 1) as f32) as i32;

        for py in y0..=y1 {
            for px in x0..=x1 {
                let dist = ((px as f32 - dx).powi(2) + (py as f32 - dy).powi(2)).sqrt();
                if dist > rim_r + 0.8 {
                    continue;
                }
                let fill_cov = (dot_r + 0.5 - dist).clamp(0.0, 1.0);
                let rim_cov = ((rim_r + 0.5 - dist).clamp(0.0, 1.0) - fill_cov).max(0.0);
                let src_a = (fill_cov * alpha_scale + rim_cov * 0.65 * alpha_scale).clamp(0.0, 1.0);
                if src_a <= 0.004 {
                    continue;
                }
                let (sr, sg, sb) = if fill_cov + rim_cov > 0.001 {
                    let wf = fill_cov / (fill_cov + rim_cov);
                    let wr = 1.0 - wf;
                    (fr * wf + rr * wr, fg * wf + rg * wr, fb * wf + rb * wr)
                } else {
                    (fr, fg, fb)
                };

                // Premultiplied alpha-over blend into BGRA buffer.
                let idx = ((py as usize) * w + (px as usize)) * 4;
                let dst_b = buf[idx] as f32 / 255.0;
                let dst_g = buf[idx + 1] as f32 / 255.0;
                let dst_r = buf[idx + 2] as f32 / 255.0;
                let dst_a = buf[idx + 3] as f32 / 255.0;

                let inv = 1.0 - src_a;
                let out_b = (sb / 255.0) * src_a + dst_b * inv;
                let out_g = (sg / 255.0) * src_a + dst_g * inv;
                let out_r = (sr / 255.0) * src_a + dst_r * inv;
                let out_a = src_a + dst_a * inv;

                buf[idx] = (out_b * 255.0).round().clamp(0.0, 255.0) as u8;
                buf[idx + 1] = (out_g * 255.0).round().clamp(0.0, 255.0) as u8;
                buf[idx + 2] = (out_r * 255.0).round().clamp(0.0, 255.0) as u8;
                buf[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

#[cfg(windows)]
pub fn run_hud(state_root: std::path::PathBuf, smoke_exit_ms: Option<u64>) -> Result<(), String> {
    use crate::safety::KillSwitch;
    use crate::state::{load_prefs, save_prefs_patch};
    use crate::win32_desktop::{ensure_dpi_aware, get_screen_metrics, launch_clean_edge};
    use serde_json::{json, Map};
    use std::cell::RefCell;
    use std::time::Instant;
    use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        BLENDFUNCTION, DIB_RGB_COLORS,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, ReleaseCapture, UnregisterHotKey, MOD_ALT, MOD_NOREPEAT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
        GetCursorPos, GetMessageW, GetWindowRect, IsWindowVisible, KillTimer, LoadCursorW,
        PostQuitMessage, RegisterClassW, SendMessageW, SetTimer, SetWindowDisplayAffinity,
        ShowWindow, TrackPopupMenu, TranslateMessage, UpdateLayeredWindow, HTCAPTION, IDC_ARROW,
        MF_CHECKED, MF_SEPARATOR, MF_STRING, MSG, SW_HIDE, SW_SHOW, TPM_LEFTALIGN,
        TPM_RETURNCMD, TPM_RIGHTBUTTON, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
        WM_DESTROY, WM_EXITSIZEMOVE, WM_HOTKEY, WM_LBUTTONDOWN, WM_NCLBUTTONDOWN, WM_RBUTTONUP,
        WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };

    const TIMER_ANIM: usize = 1;
    const TIMER_SYNC: usize = 2;
    const TIMER_SMOKE: usize = 3;
    const HOTKEY_TOGGLE: i32 = 1;

    const CMD_CTRL_OBSERVE: usize = 101;
    const CMD_CTRL_TUTOR: usize = 102;
    const CMD_CTRL_COPILOT: usize = 103;
    const CMD_CTRL_AUTO: usize = 104;
    const CMD_WX_READONLY: usize = 201;
    const CMD_WX_DRAFT: usize = 202;
    const CMD_WX_CONFIRM: usize = 203;
    const CMD_TOGGLE_KILL: usize = 301;
    const CMD_OPEN_EDGE: usize = 302;
    const CMD_TOGGLE_STEALTH: usize = 303;
    const CMD_EXIT: usize = 399;

    struct HudState {
        state_root: std::path::PathBuf,
        ks: KillSwitch,
        orb_size: u32,
        started_at: Instant,
        poke_at: Option<Instant>,
        last_sim_t: f32,
        last_frame: Instant,
        dark_mode: bool,
        stealth: bool,
        control_mode: String,
        wechat_mode: String,
        is_stopped: bool,
        pixel_buf: Vec<u8>,
    }

    thread_local! {
        static HUD_STATE: RefCell<Option<HudState>> = const { RefCell::new(None) };
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn paint_hwnd(hwnd: HWND, st: &mut HudState) {
        let now = Instant::now();
        let dt = (now - st.last_frame).as_secs_f32().clamp(0.0, 0.05);
        st.last_frame = now;
        st.last_sim_t += dt;
        let poke_gain = if let Some(pa) = st.poke_at {
            let u = (now - pa).as_secs_f32();
            if u < 0.7 {
                1.0 + 0.14 * (u * std::f32::consts::PI * 3.0).sin() * (1.0 - u / 0.7)
            } else {
                st.poke_at = None;
                1.0
            }
        } else {
            1.0
        };
        let orb_state = if st.is_stopped {
            OrbState::Stopped
        } else {
            OrbState::Nap
        };
        render_orb_frame(
            &mut st.pixel_buf,
            st.orb_size,
            st.last_sim_t,
            orb_state,
            poke_gain,
            st.dark_mode,
        );

        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetWindowRect(hwnd, &mut rect);
        let screen_dc = GetDC(std::ptr::null_mut());
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: st.orb_size as i32,
                biHeight: -(st.orb_size as i32),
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
            std::ptr::copy_nonoverlapping(st.pixel_buf.as_ptr(), bits as *mut u8, st.pixel_buf.len());
            let pt_dst = POINT { x: rect.left, y: rect.top };
            let sz = SIZE { cx: st.orb_size as i32, cy: st.orb_size as i32 };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(hwnd, screen_dc, &pt_dst, &sz, mem_dc, &pt_src, COLORREF::default(), &blend, ULW_ALPHA);
            SelectObject(mem_dc, old);
            DeleteObject(hbm);
        }
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_TIMER => {
                if wparam == TIMER_SMOKE {
                    KillTimer(hwnd, TIMER_SMOKE);
                    PostQuitMessage(0);
                    return 0;
                }
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        if wparam == TIMER_SYNC {
                            st.is_stopped = st.ks.is_triggered();
                            let p = load_prefs(&st.state_root);
                            st.control_mode = p.control_mode;
                            st.wechat_mode = p.wechat_mode;
                            st.dark_mode = p.theme != "light";
                        } else if wparam == TIMER_ANIM {
                            paint_hwnd(hwnd, st);
                        }
                    }
                });
                0
            }
            WM_HOTKEY => {
                if wparam as i32 == HOTKEY_TOGGLE {
                    let vis = IsWindowVisible(hwnd) != 0;
                    ShowWindow(hwnd, if vis { SW_HIDE } else { SW_SHOW });
                }
                0
            }
            WM_LBUTTONDOWN => {
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        st.poke_at = Some(Instant::now());
                    }
                });
                ReleaseCapture();
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                0
            }
            WM_EXITSIZEMOVE => {
                let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                if GetWindowRect(hwnd, &mut rect) != 0 {
                    HUD_STATE.with(|cell| {
                        if let Some(st) = cell.borrow().as_ref() {
                            let mut patch = Map::new();
                            patch.insert("x".to_string(), json!(rect.left));
                            patch.insert("y".to_string(), json!(rect.top));
                            let _ = save_prefs_patch(&st.state_root, &patch);
                        }
                    });
                }
                0
            }
            WM_RBUTTONUP => {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                let hmenu = CreatePopupMenu();
                let (cm, wm, stopped, stealth, root) = HUD_STATE.with(|cell| {
                    let b = cell.borrow();
                    let st = b.as_ref().unwrap();
                    (
                        st.control_mode.clone(),
                        st.wechat_mode.clone(),
                        st.is_stopped,
                        st.stealth,
                        st.state_root.clone(),
                    )
                });
                let flag_if = |cond: bool| MF_STRING | if cond { MF_CHECKED } else { 0 };
                AppendMenuW(hmenu, flag_if(cm == "observe"), CMD_CTRL_OBSERVE, wide("权限: 只看 (Observe)").as_ptr());
                AppendMenuW(hmenu, flag_if(cm == "tutor"), CMD_CTRL_TUTOR, wide("权限: 指引 (Tutor)").as_ptr());
                AppendMenuW(hmenu, flag_if(cm == "copilot"), CMD_CTRL_COPILOT, wide("权限: 协作 (Copilot)").as_ptr());
                AppendMenuW(hmenu, flag_if(cm == "auto"), CMD_CTRL_AUTO, wide("权限: 代办 (Auto)").as_ptr());
                AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
                AppendMenuW(hmenu, flag_if(wm == "readonly"), CMD_WX_READONLY, wide("微信: 只读安全").as_ptr());
                AppendMenuW(hmenu, flag_if(wm == "draft_assist"), CMD_WX_DRAFT, wide("微信: 辅助填草稿").as_ptr());
                AppendMenuW(hmenu, flag_if(wm == "interactive_confirm"), CMD_WX_CONFIRM, wide("微信: 确认后交互").as_ptr());
                AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
                let kill_lbl = if stopped { "解除急停" } else { "紧急停止" };
                AppendMenuW(hmenu, MF_STRING, CMD_TOGGLE_KILL, wide(kill_lbl).as_ptr());
                AppendMenuW(hmenu, MF_STRING, CMD_OPEN_EDGE, wide("打开正常 Edge 工作窗").as_ptr());
                AppendMenuW(hmenu, flag_if(stealth), CMD_TOGGLE_STEALTH, wide("截屏隐身 (Stealth)").as_ptr());
                AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
                AppendMenuW(hmenu, MF_STRING, CMD_EXIT, wide("退出 BobPilot").as_ptr());

                let cmd = TrackPopupMenu(hmenu, TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_RETURNCMD, pt.x, pt.y, 0, hwnd, std::ptr::null()) as usize;
                DestroyMenu(hmenu);

                let set_pref = |k: &str, v: &str| {
                    let mut patch = Map::new();
                    patch.insert(k.to_string(), json!(v));
                    let _ = save_prefs_patch(&root, &patch);
                };
                match cmd {
                    CMD_CTRL_OBSERVE => set_pref("control_mode", "observe"),
                    CMD_CTRL_TUTOR => set_pref("control_mode", "tutor"),
                    CMD_CTRL_COPILOT => set_pref("control_mode", "copilot"),
                    CMD_CTRL_AUTO => set_pref("control_mode", "auto"),
                    CMD_WX_READONLY => set_pref("wechat_mode", "readonly"),
                    CMD_WX_DRAFT => set_pref("wechat_mode", "draft_assist"),
                    CMD_WX_CONFIRM => set_pref("wechat_mode", "interactive_confirm"),
                    CMD_TOGGLE_KILL => {
                        let ks = KillSwitch::new(&root);
                        if stopped { let _ = ks.reset(); } else { let _ = ks.trigger("hud_menu_stop"); }
                    }
                    CMD_OPEN_EDGE => {
                        let _ = launch_clean_edge(&root, "https://www.youtube.com/", 9222);
                    }
                    CMD_TOGGLE_STEALTH => {
                        let next = !stealth;
                        SetWindowDisplayAffinity(hwnd, if next { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
                        HUD_STATE.with(|cell| {
                            if let Some(st) = cell.borrow_mut().as_mut() {
                                st.stealth = next;
                            }
                        });
                    }
                    CMD_EXIT => PostQuitMessage(0),
                    _ => {}
                }
                0
            }
            WM_DESTROY => {
                UnregisterHotKey(hwnd, HOTKEY_TOGGLE);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    ensure_dpi_aware();
    let metrics = get_screen_metrics();
    let orb_size = (88.0 * metrics.scale).round().clamp(72.0, 180.0) as u32;
    let prefs = load_prefs(&state_root);
    let default_x = (metrics.primary_width - orb_size as i32 - 48).max(20);
    let default_y = (metrics.primary_height - orb_size as i32 - 96).max(20);
    let start_x = prefs
        .x
        .unwrap_or(default_x)
        .clamp(16, (metrics.primary_width - orb_size as i32 - 16).max(16));
    let start_y = prefs
        .y
        .unwrap_or(default_y)
        .clamp(16, (metrics.primary_height - orb_size as i32 - 16).max(16));
    let ks = KillSwitch::new(&state_root);

    let init_state = HudState {
        state_root,
        is_stopped: ks.is_triggered(),
        ks,
        orb_size,
        started_at: Instant::now(),
        poke_at: None,
        last_sim_t: 0.0,
        last_frame: Instant::now(),
        dark_mode: prefs.theme != "light",
        stealth: false,
        control_mode: prefs.control_mode,
        wechat_mode: prefs.wechat_mode,
        pixel_buf: vec![0u8; (orb_size * orb_size * 4) as usize],
    };
    let _ = init_state.started_at;
    HUD_STATE.with(|cell| {
        *cell.borrow_mut() = Some(init_state);
    });

    unsafe {
        let cls = wide("BobPilotOrbHudRs");
        let title = wide("BobPilot Orb");
        let hinst = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls.as_ptr(),
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            start_x,
            start_y,
            orb_size as i32,
            orb_size as i32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return Err("CreateWindowExW failed for BobPilot Orb".to_string());
        }
        HUD_STATE.with(|cell| {
            if let Some(st) = cell.borrow_mut().as_mut() {
                paint_hwnd(hwnd, st);
            }
        });
        let _ = RegisterHotKey(hwnd, HOTKEY_TOGGLE, MOD_ALT | MOD_NOREPEAT, 0x20);
        SetTimer(hwnd, TIMER_ANIM, 33, None);
        SetTimer(hwnd, TIMER_SYNC, 400, None);
        if let Some(ms) = smoke_exit_ms {
            SetTimer(hwnd, TIMER_SMOKE, ms.max(150) as u32, None);
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn run_hud(_state_root: std::path::PathBuf, _smoke_exit_ms: Option<u64>) -> Result<(), String> {
    Err("Native Win32 HUD is Windows-only".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orb_renderer_draws_premultiplied_alpha_dots() {
        let mut buf = vec![0u8; 80 * 80 * 4];
        render_orb_frame(&mut buf, 80, 0.5, OrbState::Nap, 1.0, true);
        let non_zero_alpha = buf.chunks_exact(4).filter(|px| px[3] > 0).count();
        assert!(non_zero_alpha > 200);
        // Corner pixels stay fully transparent (no white/dark box background!).
        assert_eq!(buf[3], 0);
    }
}
