//! Pure Win32 per-pixel alpha Spinning Fibonacci Orb HUD + docked single-pill input
//! + expanding reply card (zero WebView2, zero Electron, zero click fall-through).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrbState {
    Nap,
    Think,
    Stopped,
}

/// Pure software premultiplied-BGRA renderer for the 64-dot 3D Fibonacci sphere.
/// Fills a nearly-invisible circular hit-test disc (alpha=2) inside the sphere radius
/// so clicks/drags hitting gaps between dots NEVER fall through to windows behind the orb.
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

    let cx = size as f32 / 2.0;
    let cy = size as f32 / 2.0;
    let base_r = size as f32 * 0.40;
    let hit_r2 = (base_r * 1.12).powi(2);

    // Circular hit-test mask (corners stay alpha=0 click-through; interior captures mouse cleanly).
    for py in 0..w {
        let dy = py as f32 - cy;
        for px in 0..w {
            let dx = px as f32 - cx;
            if dx * dx + dy * dy <= hit_r2 {
                let idx = (py * w + px) * 4;
                buf[idx + 3] = 2;
            }
        }
    }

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
    use crate::brain::{run_agent_turn, AgentReply, WinHttpTransport};
    use crate::safety::KillSwitch;
    use crate::state::{load_prefs, save_prefs_patch};
    use crate::win32_desktop::{
        ensure_dpi_aware, get_screen_metrics, launch_clean_edge, stage_draft_to_clipboard,
    };
    use serde_json::{json, Map};
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;
    use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush, DeleteDC, DeleteObject,
        GetDC, InvalidateRect, ReleaseDC, SelectObject, SetBkColor, SetTextColor, AC_SRC_ALPHA,
        AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLEARTYPE_QUALITY,
        DIB_RGB_COLORS, HBRUSH, HDC,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, UnregisterHotKey, MOD_ALT,
        MOD_NOREPEAT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CallWindowProcW, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyMenu, DispatchMessageW, GetCursorPos, GetMessageW, GetWindowTextLengthW,
        GetWindowTextW, IsWindowVisible, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage,
        RegisterClassW, SendMessageW, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer,
        SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
        TrackPopupMenu, TranslateMessage, UpdateLayeredWindow, BS_PUSHBUTTON, EN_CHANGE,
        ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, GWLP_WNDPROC, HWND_TOPMOST,
        IDC_ARROW, LWA_ALPHA, MF_CHECKED, MF_SEPARATOR, MF_STRING, MSG, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, TPM_LEFTALIGN, TPM_RETURNCMD,
        TPM_RIGHTBUTTON, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_APP, WM_COMMAND,
        WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_ERASEBKGND, WM_HOTKEY,
        WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP, WM_SETFONT,
        WM_TIMER, WNDCLASSW, WS_CHILD, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        WS_VISIBLE, WS_VSCROLL,
    };

    const TIMER_ANIM: usize = 1;
    const TIMER_SYNC: usize = 2;
    const TIMER_SMOKE: usize = 3;
    const HOTKEY_TOGGLE: i32 = 1;
    const WM_HUD_EVENT: u32 = WM_APP + 10;
    const EM_SETCUEBANNER: u32 = 0x1501;

    const ID_EDIT_INPUT: isize = 1001;
    const ID_BTN_SEND: isize = 1002;
    const ID_BTN_COPY: isize = 2001;
    const ID_BTN_CLOSE_REPLY: isize = 2002;

    const CMD_CTRL_OBSERVE: usize = 101;
    const CMD_CTRL_TUTOR: usize = 102;
    const CMD_CTRL_COPILOT: usize = 103;
    const CMD_CTRL_AUTO: usize = 104;
    const CMD_WX_READONLY: usize = 201;
    const CMD_WX_DRAFT: usize = 202;
    const CMD_WX_CONFIRM: usize = 203;
    const CMD_TOGGLE_INPUT: usize = 300;
    const CMD_TOGGLE_KILL: usize = 301;
    const CMD_OPEN_EDGE: usize = 302;
    const CMD_TOGGLE_STEALTH: usize = 303;
    const CMD_CLEAR_HISTORY: usize = 304;
    const CMD_EXIT: usize = 399;

    enum HudUiEvent {
        Progress { seq: u64, text: String },
        Finished { seq: u64, reply: AgentReply },
    }

    struct HudState {
        state_root: std::path::PathBuf,
        ks: KillSwitch,
        scale: f32,
        screen_w: i32,
        screen_h: i32,
        orb_hwnd: HWND,
        input_hwnd: HWND,
        edit_hwnd: HWND,
        send_btn_hwnd: HWND,
        reply_hwnd: HWND,
        reply_meta_hwnd: HWND,
        reply_edit_hwnd: HWND,
        reply_steps_hwnd: HWND,
        orb_size: u32,
        input_w: i32,
        input_h: i32,
        reply_w: i32,
        reply_h: i32,
        orb_x: i32,
        orb_y: i32,
        dragging: bool,
        drag_moved: bool,
        drag_down_pt: POINT,
        drag_win_pt: POINT,
        poke_at: Option<Instant>,
        last_sim_t: f32,
        last_frame: Instant,
        dark_mode: bool,
        stealth: bool,
        input_visible: bool,
        reply_visible: bool,
        is_working: bool,
        request_seq: u64,
        cancel_flag: Option<Arc<AtomicBool>>,
        working_text: String,
        last_reply_text: String,
        control_mode: String,
        wechat_mode: String,
        is_stopped: bool,
        history: Arc<Mutex<Vec<(String, String)>>>,
        event_queue: Arc<Mutex<VecDeque<HudUiEvent>>>,
        pixel_buf: Vec<u8>,
        bg_brush: HBRUSH,
        card_brush: HBRUSH,
        old_edit_proc: isize,
    }

    thread_local! {
        static HUD_STATE: RefCell<Option<HudState>> = const { RefCell::new(None) };
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    unsafe fn apply_win11_round(hwnd: HWND, border_color: COLORREF) {
        let pref_round: u32 = 2; // DWMWCP_ROUND
        let _ = DwmSetWindowAttribute(hwnd, 33, &pref_round as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(hwnd, 34, &border_color as *const _ as *const _, 4);
    }

    unsafe fn layout_docked_windows(st: &HudState, reassert_topmost: bool) {
        let z_flags = if reassert_topmost { SWP_NOACTIVATE } else { SWP_NOACTIVATE };
        SetWindowPos(st.orb_hwnd, HWND_TOPMOST, st.orb_x, st.orb_y, st.orb_size as i32, st.orb_size as i32, z_flags);

        let gap = (6.0 * st.scale).round() as i32;
        let orb_cx = st.orb_x + (st.orb_size as i32) / 2;
        let in_x = (orb_cx - st.input_w / 2).clamp(12, (st.screen_w - st.input_w - 12).max(12));
        let in_y = (st.orb_y + st.orb_size as i32 + gap).clamp(12, (st.screen_h - st.input_h - 12).max(12));
        SetWindowPos(st.input_hwnd, HWND_TOPMOST, in_x, in_y, st.input_w, st.input_h, z_flags);

        let rp_x = (orb_cx - st.reply_w / 2).clamp(12, (st.screen_w - st.reply_w - 12).max(12));
        let below_y = in_y + st.input_h + gap;
        let rp_y = if below_y + st.reply_h <= st.screen_h - 16 {
            below_y
        } else {
            (st.orb_y - st.reply_h - gap).max(12)
        };
        SetWindowPos(st.reply_hwnd, HWND_TOPMOST, rp_x, rp_y, st.reply_w, st.reply_h, z_flags);
    }

    unsafe fn refresh_theme_brushes(st: &mut HudState) {
        if !st.bg_brush.is_null() { DeleteObject(st.bg_brush); }
        if !st.card_brush.is_null() { DeleteObject(st.card_brush); }
        let (pill_bg, card_bg, border) = if st.dark_mode {
            (rgb(20, 25, 34), rgb(24, 29, 40), rgb(82, 128, 224))
        } else {
            (rgb(246, 248, 252), rgb(252, 253, 255), rgb(175, 190, 214))
        };
        st.bg_brush = CreateSolidBrush(pill_bg);
        st.card_brush = CreateSolidBrush(card_bg);
        apply_win11_round(st.input_hwnd, border);
        apply_win11_round(st.reply_hwnd, border);
        InvalidateRect(st.input_hwnd, std::ptr::null(), 1);
        InvalidateRect(st.reply_hwnd, std::ptr::null(), 1);
    }

    unsafe fn sync_input_controls(st: &HudState) {
        let txt_len = GetWindowTextLengthW(st.edit_hwnd);
        let cue = if st.is_working {
            if st.working_text.is_empty() { "正在思考与执行…" } else { st.working_text.as_str() }
        } else {
            "问点什么…"
        };
        let cue_w = wide(cue);
        SendMessageW(st.edit_hwnd, EM_SETCUEBANNER, 1, cue_w.as_ptr() as LPARAM);
        let btn_lbl = if st.is_working && txt_len == 0 { "■" } else { "↑" };
        SetWindowTextW(st.send_btn_hwnd, wide(btn_lbl).as_ptr());
    }

    unsafe fn submit_prompt(prompt: String) {
        let trimmed = prompt.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let spawned = HUD_STATE.with(|cell| {
            let mut b = cell.borrow_mut();
            let st = b.as_mut()?;
            if let Some(old_c) = &st.cancel_flag {
                old_c.store(true, Ordering::Relaxed);
            }
            st.request_seq += 1;
            let seq = st.request_seq;
            let cancel = Arc::new(AtomicBool::new(false));
            st.cancel_flag = Some(cancel.clone());
            st.is_working = true;
            st.working_text = "正在思考下一步…".to_string();
            SetWindowTextW(st.edit_hwnd, wide("").as_ptr());
            sync_input_controls(st);
            Some((
                st.state_root.clone(),
                st.orb_hwnd as isize,
                st.history.clone(),
                st.event_queue.clone(),
                seq,
                cancel,
            ))
        });

        if let Some((root, orb_h_raw, hist_arc, q_arc, seq, cancel)) = spawned {
            std::thread::spawn(move || {
                let transport = WinHttpTransport;
                let q_prog = q_arc.clone();
                let progress_cb = move |txt: String| {
                    if let Ok(mut q) = q_prog.lock() {
                        q.push_back(HudUiEvent::Progress { seq, text: txt });
                    }
                    unsafe {
                        PostMessageW(orb_h_raw as HWND, WM_HUD_EVENT, 0, 0);
                    }
                };
                let mut local_hist = hist_arc.lock().map(|g| g.clone()).unwrap_or_default();
                let reply = run_agent_turn(&root, &trimmed, &mut local_hist, &cancel, &transport, &progress_cb);
                if let Ok(mut g) = hist_arc.lock() {
                    *g = local_hist;
                }
                if let Ok(mut q) = q_arc.lock() {
                    q.push_back(HudUiEvent::Finished { seq, reply });
                }
                unsafe {
                    PostMessageW(orb_h_raw as HWND, WM_HUD_EVENT, 0, 0);
                }
            });
        }
    }

    unsafe fn paint_orb(st: &mut HudState) {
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
        } else if st.is_working {
            OrbState::Think
        } else {
            OrbState::Nap
        };
        render_orb_frame(&mut st.pixel_buf, st.orb_size, st.last_sim_t, orb_state, poke_gain, st.dark_mode);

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
            let pt_dst = POINT { x: st.orb_x, y: st.orb_y };
            let sz = SIZE { cx: st.orb_size as i32, cy: st.orb_size as i32 };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(st.orb_hwnd, screen_dc, &pt_dst, &sz, mem_dc, &pt_src, COLORREF::default(), &blend, ULW_ALPHA);
            SelectObject(mem_dc, old);
            DeleteObject(hbm);
        }
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
    }

    unsafe extern "system" fn edit_subclass_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let old_proc = HUD_STATE.with(|c| c.borrow().as_ref().map(|s| s.old_edit_proc).unwrap_or(0));
        if msg == WM_KEYDOWN {
            if wparam == 0x0D {
                // Enter -> submit or interrupt+submit
                let len = GetWindowTextLengthW(hwnd);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let got = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
                    let text = String::from_utf16_lossy(&buf[..got.max(0) as usize]);
                    submit_prompt(text);
                }
                return 0;
            }
            if wparam == 0x1B {
                // Escape -> cancel active task or hide reply card
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        if st.is_working {
                            if let Some(c) = &st.cancel_flag { c.store(true, Ordering::Relaxed); }
                        } else if st.reply_visible {
                            st.reply_visible = false;
                            ShowWindow(st.reply_hwnd, SW_HIDE);
                        }
                    }
                });
                return 0;
            }
        }
        if old_proc != 0 {
            let f: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT = std::mem::transmute(old_proc);
            CallWindowProcW(Some(f), hwnd, msg, wparam, lparam)
        } else {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }

    unsafe extern "system" fn input_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_ERASEBKGND => {
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow().as_ref() {
                        windows_sys::Win32::Graphics::Gdi::FillRect(wparam as HDC, &rc, st.bg_brush);
                    }
                });
                1
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORBTN => {
                let hdc = wparam as HDC;
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow().as_ref() {
                        let (fg, bg) = if st.dark_mode {
                            (rgb(242, 246, 255), rgb(20, 25, 34))
                        } else {
                            (rgb(18, 24, 38), rgb(246, 248, 252))
                        };
                        SetTextColor(hdc, fg);
                        SetBkColor(hdc, bg);
                        st.bg_brush as LRESULT
                    } else {
                        0
                    }
                })
            }
            WM_COMMAND => {
                let id = (wparam & 0xFFFF) as isize;
                let code = ((wparam >> 16) & 0xFFFF) as u32;
                if id == ID_EDIT_INPUT && code == EN_CHANGE {
                    HUD_STATE.with(|cell| {
                        if let Some(st) = cell.borrow().as_ref() {
                            sync_input_controls(st);
                        }
                    });
                } else if id == ID_BTN_SEND {
                    let (text, working, cancel) = HUD_STATE.with(|cell| {
                        if let Some(st) = cell.borrow().as_ref() {
                            let len = GetWindowTextLengthW(st.edit_hwnd);
                            let txt = if len > 0 {
                                let mut buf = vec![0u16; (len + 1) as usize];
                                let got = GetWindowTextW(st.edit_hwnd, buf.as_mut_ptr(), buf.len() as i32);
                                String::from_utf16_lossy(&buf[..got.max(0) as usize])
                            } else {
                                String::new()
                            };
                            (txt, st.is_working, st.cancel_flag.clone())
                        } else {
                            (String::new(), false, None)
                        }
                    });
                    if !text.trim().is_empty() {
                        submit_prompt(text);
                    } else if working {
                        if let Some(c) = cancel { c.store(true, Ordering::Relaxed); }
                    }
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe extern "system" fn reply_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_ERASEBKGND => {
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow().as_ref() {
                        windows_sys::Win32::Graphics::Gdi::FillRect(wparam as HDC, &rc, st.card_brush);
                    }
                });
                1
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let hdc = wparam as HDC;
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow().as_ref() {
                        let (fg, bg) = if st.dark_mode {
                            (rgb(238, 243, 252), rgb(24, 29, 40))
                        } else {
                            (rgb(18, 24, 38), rgb(252, 253, 255))
                        };
                        SetTextColor(hdc, fg);
                        SetBkColor(hdc, bg);
                        st.card_brush as LRESULT
                    } else {
                        0
                    }
                })
            }
            WM_COMMAND => {
                let id = (wparam & 0xFFFF) as isize;
                if id == ID_BTN_CLOSE_REPLY {
                    HUD_STATE.with(|cell| {
                        if let Some(st) = cell.borrow_mut().as_mut() {
                            st.reply_visible = false;
                            ShowWindow(st.reply_hwnd, SW_HIDE);
                        }
                    });
                } else if id == ID_BTN_COPY {
                    let txt = HUD_STATE.with(|c| c.borrow().as_ref().map(|s| s.last_reply_text.clone()).unwrap_or_default());
                    if !txt.is_empty() {
                        let _ = stage_draft_to_clipboard(&txt);
                    }
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe extern "system" fn orb_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_HUD_EVENT => {
                let events: Vec<HudUiEvent> = HUD_STATE.with(|cell| {
                    cell.borrow()
                        .as_ref()
                        .and_then(|st| st.event_queue.lock().ok().map(|mut q| q.drain(..).collect()))
                        .unwrap_or_default()
                });
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        for ev in events {
                            match ev {
                                HudUiEvent::Progress { seq, text } => {
                                    if seq == st.request_seq {
                                        st.working_text = text;
                                        sync_input_controls(st);
                                    }
                                }
                                HudUiEvent::Finished { seq, reply } => {
                                    if seq != st.request_seq {
                                        continue;
                                    }
                                    st.is_working = false;
                                    st.working_text.clear();
                                    st.cancel_flag = None;
                                    sync_input_controls(st);
                                    let meta = if reply.model.is_empty() {
                                        "BobPilot".to_string()
                                    } else if reply.spend_summary.is_empty() {
                                        reply.model.clone()
                                    } else {
                                        format!("{} · {}", reply.model, reply.spend_summary)
                                    };
                                    SetWindowTextW(st.reply_meta_hwnd, wide(&meta).as_ptr());
                                    let body = reply.reply.replace("\r\n", "\n").replace('\n', "\r\n");
                                    st.last_reply_text = reply.reply;
                                    SetWindowTextW(st.reply_edit_hwnd, wide(&body).as_ptr());
                                    let steps_txt = if reply.steps.is_empty() {
                                        String::new()
                                    } else {
                                        format!("步骤: {}", reply.steps.join(" → "))
                                    };
                                    SetWindowTextW(st.reply_steps_hwnd, wide(&steps_txt).as_ptr());
                                    st.reply_visible = true;
                                    layout_docked_windows(st, true);
                                    ShowWindow(st.reply_hwnd, SW_SHOWNOACTIVATE);
                                }
                            }
                        }
                    }
                });
                0
            }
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
                            let next_dark = p.theme != "light";
                            if next_dark != st.dark_mode {
                                st.dark_mode = next_dark;
                                refresh_theme_brushes(st);
                            }
                            if !st.dragging {
                                SetWindowPos(st.orb_hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                                if st.input_visible {
                                    SetWindowPos(st.input_hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                                }
                                if st.reply_visible {
                                    SetWindowPos(st.reply_hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                                }
                            }
                        } else if wparam == TIMER_ANIM {
                            paint_orb(st);
                        }
                    }
                });
                0
            }
            WM_HOTKEY => {
                if wparam as i32 == HOTKEY_TOGGLE {
                    HUD_STATE.with(|cell| {
                        if let Some(st) = cell.borrow_mut().as_mut() {
                            let vis = IsWindowVisible(st.orb_hwnd) != 0;
                            if vis {
                                ShowWindow(st.orb_hwnd, SW_HIDE);
                                ShowWindow(st.input_hwnd, SW_HIDE);
                                ShowWindow(st.reply_hwnd, SW_HIDE);
                            } else {
                                layout_docked_windows(st, true);
                                ShowWindow(st.orb_hwnd, SW_SHOW);
                                if st.input_visible {
                                    ShowWindow(st.input_hwnd, SW_SHOW);
                                    SetForegroundWindow(st.input_hwnd);
                                    SetFocus(st.edit_hwnd);
                                }
                                if st.reply_visible {
                                    ShowWindow(st.reply_hwnd, SW_SHOWNOACTIVATE);
                                }
                            }
                        }
                    });
                }
                0
            }
            WM_LBUTTONDOWN => {
                let mut cur = POINT { x: 0, y: 0 };
                GetCursorPos(&mut cur);
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        st.dragging = true;
                        st.drag_moved = false;
                        st.drag_down_pt = cur;
                        st.drag_win_pt = POINT { x: st.orb_x, y: st.orb_y };
                        st.poke_at = Some(Instant::now());
                    }
                });
                SetCapture(hwnd);
                0
            }
            WM_MOUSEMOVE => {
                let mut cur = POINT { x: 0, y: 0 };
                GetCursorPos(&mut cur);
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        if st.dragging {
                            let dx = cur.x - st.drag_down_pt.x;
                            let dy = cur.y - st.drag_down_pt.y;
                            if dx.abs() + dy.abs() > 4 {
                                st.drag_moved = true;
                            }
                            if st.drag_moved {
                                st.orb_x = (st.drag_win_pt.x + dx).clamp(0, (st.screen_w - st.orb_size as i32).max(0));
                                st.orb_y = (st.drag_win_pt.y + dy).clamp(0, (st.screen_h - st.orb_size as i32).max(0));
                                layout_docked_windows(st, true);
                            }
                        }
                    }
                });
                0
            }
            WM_LBUTTONUP => {
                ReleaseCapture();
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        let was_drag = st.dragging && st.drag_moved;
                        st.dragging = false;
                        st.drag_moved = false;
                        if was_drag {
                            let mut patch = Map::new();
                            patch.insert("x".to_string(), json!(st.orb_x));
                            patch.insert("y".to_string(), json!(st.orb_y));
                            let _ = save_prefs_patch(&st.state_root, &patch);
                            layout_docked_windows(st, true);
                        } else {
                            // Quick click on orb toggles/focuses the single-pill input bar!
                            st.input_visible = true;
                            layout_docked_windows(st, true);
                            ShowWindow(st.input_hwnd, SW_SHOW);
                            SetForegroundWindow(st.input_hwnd);
                            SetFocus(st.edit_hwnd);
                        }
                    }
                });
                0
            }
            WM_RBUTTONUP => {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                let hmenu = CreatePopupMenu();
                let (cm, wm, stopped, stealth, in_vis, root) = HUD_STATE.with(|cell| {
                    let b = cell.borrow();
                    let st = b.as_ref().unwrap();
                    (
                        st.control_mode.clone(),
                        st.wechat_mode.clone(),
                        st.is_stopped,
                        st.stealth,
                        st.input_visible,
                        st.state_root.clone(),
                    )
                });
                let flag_if = |cond: bool| MF_STRING | if cond { MF_CHECKED } else { 0 };
                AppendMenuW(hmenu, flag_if(in_vis), CMD_TOGGLE_INPUT, wide("显示/隐藏输入框").as_ptr());
                AppendMenuW(hmenu, MF_STRING, CMD_CLEAR_HISTORY, wide("清空对话上下文").as_ptr());
                AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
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
                    CMD_TOGGLE_INPUT => {
                        HUD_STATE.with(|cell| {
                            if let Some(st) = cell.borrow_mut().as_mut() {
                                st.input_visible = !st.input_visible;
                                ShowWindow(st.input_hwnd, if st.input_visible { SW_SHOW } else { SW_HIDE });
                                if !st.input_visible {
                                    st.reply_visible = false;
                                    ShowWindow(st.reply_hwnd, SW_HIDE);
                                }
                            }
                        });
                    }
                    CMD_CLEAR_HISTORY => {
                        HUD_STATE.with(|cell| {
                            if let Some(st) = cell.borrow_mut().as_mut() {
                                if let Ok(mut h) = st.history.lock() { h.clear(); }
                                st.reply_visible = false;
                                ShowWindow(st.reply_hwnd, SW_HIDE);
                            }
                        });
                    }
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
                    CMD_OPEN_EDGE => { let _ = launch_clean_edge(&root, "https://www.youtube.com/", 9222); }
                    CMD_TOGGLE_STEALTH => {
                        let next = !stealth;
                        HUD_STATE.with(|cell| {
                            if let Some(st) = cell.borrow_mut().as_mut() {
                                st.stealth = next;
                                let aff = if next { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
                                SetWindowDisplayAffinity(st.orb_hwnd, aff);
                                SetWindowDisplayAffinity(st.input_hwnd, aff);
                                SetWindowDisplayAffinity(st.reply_hwnd, aff);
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
    let scale = metrics.scale.max(1.0);
    let orb_size = (84.0 * scale).round().clamp(72.0, 160.0) as u32;
    let input_w = (350.0 * scale).round() as i32;
    let input_h = (42.0 * scale).round() as i32;
    let reply_w = (350.0 * scale).round() as i32;
    let reply_h = (250.0 * scale).round() as i32;

    let prefs = load_prefs(&state_root);
    let default_x = (metrics.primary_width - orb_size as i32 - 160).max(20);
    let default_y = (metrics.primary_height - orb_size as i32 - 140).max(20);
    let orb_x = prefs.x.unwrap_or(default_x).clamp(16, (metrics.primary_width - orb_size as i32 - 16).max(16));
    let orb_y = prefs.y.unwrap_or(default_y).clamp(16, (metrics.primary_height - orb_size as i32 - 16).max(16));
    let dark_mode = prefs.theme != "light";
    let ks = KillSwitch::new(&state_root);

    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let cls_orb = wide("BobPilotOrbHudRs");
        let cls_in = wide("BobPilotInputPillRs");
        let cls_rp = wide("BobPilotReplyCardRs");

        RegisterClassW(&WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(orb_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls_orb.as_ptr(),
        });
        RegisterClassW(&WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(input_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls_in.as_ptr(),
        });
        RegisterClassW(&WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(reply_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls_rp.as_ptr(),
        });

        let orb_hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls_orb.as_ptr(),
            wide("BobPilot Orb").as_ptr(),
            WS_POPUP | WS_VISIBLE,
            orb_x,
            orb_y,
            orb_size as i32,
            orb_size as i32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        if orb_hwnd.is_null() {
            return Err("CreateWindowExW failed for BobPilot Orb".to_string());
        }

        let input_hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls_in.as_ptr(),
            wide("BobPilot Input").as_ptr(),
            WS_POPUP | WS_VISIBLE,
            orb_x,
            orb_y + orb_size as i32 + 6,
            input_w,
            input_h,
            orb_hwnd,
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        SetLayeredWindowAttributes(input_hwnd, 0, 236, LWA_ALPHA);

        let reply_hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls_rp.as_ptr(),
            wide("BobPilot Reply").as_ptr(),
            WS_POPUP,
            orb_x,
            orb_y + orb_size as i32 + input_h + 12,
            reply_w,
            reply_h,
            orb_hwnd,
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        SetLayeredWindowAttributes(reply_hwnd, 0, 242, LWA_ALPHA);

        let font_ui = CreateFontW(
            (15.0 * scale).round() as i32,
            0, 0, 0, 400, 0, 0, 0, 1, 0, 0, CLEARTYPE_QUALITY as u32, 0,
            wide("Microsoft YaHei UI").as_ptr(),
        );
        let font_small = CreateFontW(
            (12.0 * scale).round() as i32,
            0, 0, 0, 400, 0, 0, 0, 1, 0, 0, CLEARTYPE_QUALITY as u32, 0,
            wide("Microsoft YaHei UI").as_ptr(),
        );

        let pad = (12.0 * scale).round() as i32;
        let btn_w = (34.0 * scale).round() as i32;
        let btn_h = (28.0 * scale).round() as i32;
        let edit_h = (24.0 * scale).round() as i32;

        let edit_hwnd = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            wide("").as_ptr(),
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            pad,
            (input_h - edit_h) / 2,
            input_w - pad * 2 - btn_w - 4,
            edit_h,
            input_hwnd,
            ID_EDIT_INPUT as _,
            hinst,
            std::ptr::null(),
        );
        SendMessageW(edit_hwnd, WM_SETFONT, font_ui as usize, 1);

        let send_btn_hwnd = CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide("↑").as_ptr(),
            WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON as u32,
            input_w - pad - btn_w + 4,
            (input_h - btn_h) / 2,
            btn_w,
            btn_h,
            input_hwnd,
            ID_BTN_SEND as _,
            hinst,
            std::ptr::null(),
        );
        SendMessageW(send_btn_hwnd, WM_SETFONT, font_ui as usize, 1);

        // Reply card child controls
        let r_pad = (10.0 * scale).round() as i32;
        let hdr_h = (22.0 * scale).round() as i32;
        let ftr_h = (20.0 * scale).round() as i32;
        let sm_btn_w = (44.0 * scale).round() as i32;
        let x_btn_w = (24.0 * scale).round() as i32;

        let reply_meta_hwnd = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide("BobPilot").as_ptr(),
            WS_CHILD | WS_VISIBLE,
            r_pad,
            (7.0 * scale).round() as i32,
            reply_w - r_pad * 2 - sm_btn_w - x_btn_w - 8,
            hdr_h,
            reply_hwnd,
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        SendMessageW(reply_meta_hwnd, WM_SETFONT, font_small as usize, 1);

        let copy_btn = CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide("复制").as_ptr(),
            WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON as u32,
            reply_w - r_pad - sm_btn_w - x_btn_w - 4,
            (5.0 * scale).round() as i32,
            sm_btn_w,
            hdr_h,
            reply_hwnd,
            ID_BTN_COPY as _,
            hinst,
            std::ptr::null(),
        );
        SendMessageW(copy_btn, WM_SETFONT, font_small as usize, 1);

        let close_btn = CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide("×").as_ptr(),
            WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON as u32,
            reply_w - r_pad - x_btn_w,
            (5.0 * scale).round() as i32,
            x_btn_w,
            hdr_h,
            reply_hwnd,
            ID_BTN_CLOSE_REPLY as _,
            hinst,
            std::ptr::null(),
        );
        SendMessageW(close_btn, WM_SETFONT, font_small as usize, 1);

        let reply_edit_hwnd = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            wide("").as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE as u32 | ES_READONLY as u32 | ES_AUTOVSCROLL as u32,
            r_pad,
            hdr_h + (10.0 * scale).round() as i32,
            reply_w - r_pad * 2,
            reply_h - hdr_h - ftr_h - (18.0 * scale).round() as i32,
            reply_hwnd,
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        SendMessageW(reply_edit_hwnd, WM_SETFONT, font_ui as usize, 1);

        let reply_steps_hwnd = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide("").as_ptr(),
            WS_CHILD | WS_VISIBLE,
            r_pad,
            reply_h - ftr_h - (5.0 * scale).round() as i32,
            reply_w - r_pad * 2,
            ftr_h,
            reply_hwnd,
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        SendMessageW(reply_steps_hwnd, WM_SETFONT, font_small as usize, 1);

        let old_edit_proc = SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, edit_subclass_proc as *const () as isize);

        let mut init_state = HudState {
            state_root,
            is_stopped: ks.is_triggered(),
            ks,
            scale,
            screen_w: metrics.primary_width,
            screen_h: metrics.primary_height,
            orb_hwnd,
            input_hwnd,
            edit_hwnd,
            send_btn_hwnd,
            reply_hwnd,
            reply_meta_hwnd,
            reply_edit_hwnd,
            reply_steps_hwnd,
            orb_size,
            input_w,
            input_h,
            reply_w,
            reply_h,
            orb_x,
            orb_y,
            dragging: false,
            drag_moved: false,
            drag_down_pt: POINT { x: 0, y: 0 },
            drag_win_pt: POINT { x: orb_x, y: orb_y },
            poke_at: None,
            last_sim_t: 0.0,
            last_frame: Instant::now(),
            dark_mode,
            stealth: false,
            input_visible: true,
            reply_visible: false,
            is_working: false,
            request_seq: 0,
            cancel_flag: None,
            working_text: String::new(),
            last_reply_text: String::new(),
            control_mode: prefs.control_mode,
            wechat_mode: prefs.wechat_mode,
            history: Arc::new(Mutex::new(Vec::new())),
            event_queue: Arc::new(Mutex::new(VecDeque::new())),
            pixel_buf: vec![0u8; (orb_size * orb_size * 4) as usize],
            bg_brush: std::ptr::null_mut(),
            card_brush: std::ptr::null_mut(),
            old_edit_proc,
        };
        refresh_theme_brushes(&mut init_state);
        layout_docked_windows(&init_state, true);
        paint_orb(&mut init_state);
        sync_input_controls(&init_state);

        HUD_STATE.with(|cell| {
            *cell.borrow_mut() = Some(init_state);
        });

        let _ = RegisterHotKey(orb_hwnd, HOTKEY_TOGGLE, MOD_ALT | MOD_NOREPEAT, 0x20);
        SetTimer(orb_hwnd, TIMER_ANIM, 33, None);
        SetTimer(orb_hwnd, TIMER_SYNC, 400, None);
        if let Some(ms) = smoke_exit_ms {
            SetTimer(orb_hwnd, TIMER_SMOKE, ms.max(150) as u32, None);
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
    fn orb_renderer_draws_dots_and_solid_hit_disc() {
        let mut buf = vec![0u8; 80 * 80 * 4];
        render_orb_frame(&mut buf, 80, 0.5, OrbState::Think, 1.0, true);
        // Center pixel inside orb always has alpha >= 2 so clicks never fall through!
        let center_a = buf[(40 * 80 + 40) * 4 + 3];
        assert!(center_a >= 2);
        // Corner pixel outside hit disc stays strictly transparent.
        assert_eq!(buf[3], 0);
    }
}
