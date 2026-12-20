//! Pure Win32 per-pixel alpha Spinning Fibonacci Orb HUD with top-right hover-only
//! Close (×) badge + SDF anti-aliased glass single-pill input + rounded reply card
//! (zero WebView2, zero Electron, zero click fall-through, Win10 & Win11 compatible).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrbState {
    Nap,
    Think,
    Stopped,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CloseBtnRender {
    pub alpha: f32,
    pub hovered: bool,
}

/// Pure geometry helper: orb center `(cx, cy)` inside `(stage_w, stage_h)`.
pub fn orb_center(stage_w: u32, stage_h: u32, orb_size: u32) -> (f32, f32) {
    let top_pad = stage_h.saturating_sub(orb_size) as f32;
    (stage_w as f32 / 2.0, top_pad + orb_size as f32 / 2.0)
}

/// Pure geometry helper: returns `(close_cx, close_cy, btn_r)` for the small close (×) badge
/// floating at the top-right shoulder of the Fibonacci orb.
pub fn orb_close_button(stage_w: u32, stage_h: u32, orb_size: u32, scale: f32) -> (f32, f32, f32) {
    let s = scale.max(0.8);
    let (cx, cy) = orb_center(stage_w, stage_h, orb_size);
    let base_r = orb_size as f32 * 0.40;
    let btn_r = (8.5 * s).round().max(7.0);
    let close_cx = cx + base_r * 0.90 + btn_r * 0.35;
    let close_cy = cy - base_r * 0.78;
    (close_cx, close_cy, btn_r)
}

/// Pure geometry helper: returns `(cx, cy, r)` for the circular send/stop button
/// mathematically concentric with the pill's right semicircular cap.
pub fn send_btn_circle(input_w: i32, input_h: i32, scale: f32) -> (f32, f32, f32) {
    let cap_r = input_h as f32 / 2.0;
    let inset = (6.0 * scale.max(0.8)).round();
    let r = (cap_r - inset).max(6.0);
    (input_w as f32 - cap_r, cap_r, r)
}

/// Pure geometry helper: returns `(copy_rect, close_rect)` inside `reply_hwnd` header.
pub fn reply_header_btn_rects(
    reply_w: i32,
    scale: f32,
) -> ((i32, i32, i32, i32), (i32, i32, i32, i32)) {
    let s = scale.max(0.8);
    let pad = (10.0 * s).round() as i32;
    let top = (6.0 * s).round() as i32;
    let h = (22.0 * s).round() as i32;
    let x_w = (24.0 * s).round() as i32;
    let copy_w = (44.0 * s).round() as i32;
    let gap = (6.0 * s).round() as i32;

    let close_r = reply_w - pad;
    let close_l = close_r - x_w;
    let copy_r = close_l - gap;
    let copy_l = copy_r - copy_w;
    ((copy_l, top, copy_r, top + h), (close_l, top, close_r, top + h))
}

#[inline]
fn blend_pixel(buf: &mut [u8], w: usize, h: usize, px: i32, py: i32, sr: f32, sg: f32, sb: f32, src_a: f32) {
    if px < 0 || py < 0 || px as usize >= w || py as usize >= h || src_a <= 0.003 {
        return;
    }
    let idx = ((py as usize) * w + (px as usize)) * 4;
    let dst_b = buf[idx] as f32 / 255.0;
    let dst_g = buf[idx + 1] as f32 / 255.0;
    let dst_r = buf[idx + 2] as f32 / 255.0;
    let dst_a = buf[idx + 3] as f32 / 255.0;

    let a = src_a.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    buf[idx] = (((sb / 255.0) * a + dst_b * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
    buf[idx + 1] = (((sg / 255.0) * a + dst_g * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
    buf[idx + 2] = (((sr / 255.0) * a + dst_r * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
    buf[idx + 3] = ((a + dst_a * inv) * 255.0).round().clamp(0.0, 255.0) as u8;
}

fn dist_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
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

fn draw_side_button(
    buf: &mut [u8],
    w: usize,
    h: usize,
    cx: f32,
    cy: f32,
    r: f32,
    alpha: f32,
    bg: (f32, f32, f32),
    border: (f32, f32, f32),
    glyph: (f32, f32, f32),
    is_stop_icon: bool,
) {
    if alpha <= 0.02 {
        return;
    }
    let x0 = (cx - r - 2.0).floor().max(0.0) as i32;
    let y0 = (cy - r - 2.0).floor().max(0.0) as i32;
    let x1 = (cx + r + 2.0).ceil().min((w - 1) as f32) as i32;
    let y1 = (cy + r + 2.0).ceil().min((h - 1) as f32) as i32;

    let inner_r = (r - 1.0).max(1.0);
    let sq_half = r * 0.34;
    let sq_round = (r * 0.10).max(0.8);
    let x_half = r * 0.31;
    let x_stroke = (r * 0.10).max(0.9);

    for py in y0..=y1 {
        for px in x0..=x1 {
            let fx = px as f32;
            let fy = py as f32;
            let dist = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            if dist <= r + 1.0 {
                let outer_cov = (r + 0.5 - dist).clamp(0.0, 1.0);
                let fill_cov = (inner_r + 0.5 - dist).clamp(0.0, 1.0);
                let border_cov = (outer_cov - fill_cov).max(0.0);
                let a = (fill_cov * 0.88 + border_cov * 0.92) * alpha;
                if a > 0.003 {
                    let wt = fill_cov + border_cov;
                    let wf = if wt > 1e-4 { fill_cov / wt } else { 1.0 };
                    let wb = 1.0 - wf;
                    let sr = bg.0 * wf + border.0 * wb;
                    let sg = bg.1 * wf + border.1 * wb;
                    let sb = bg.2 * wf + border.2 * wb;
                    blend_pixel(buf, w, h, px, py, sr, sg, sb, a);
                }
            }

            // Glyph on top
            let g_cov = if is_stop_icon {
                let dx = (fx - cx).abs() - (sq_half - sq_round);
                let dy = (fy - cy).abs() - (sq_half - sq_round);
                let sd = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - sq_round;
                (0.6 - sd).clamp(0.0, 1.0)
            } else {
                let d1 = dist_to_segment(fx, fy, cx - x_half, cy - x_half, cx + x_half, cy + x_half);
                let d2 = dist_to_segment(fx, fy, cx - x_half, cy + x_half, cx + x_half, cy - x_half);
                let d = d1.min(d2);
                (x_stroke + 0.55 - d).clamp(0.0, 1.0)
            };
            if g_cov > 0.004 {
                blend_pixel(buf, w, h, px, py, glyph.0, glyph.1, glyph.2, g_cov * alpha);
            }
        }
    }
}

/// Pure software SDF anti-aliased BGRA renderer for the capsule input pill,
/// its smooth border, and the mathematically centered concentric circular `↑` / `■` button.
#[allow(clippy::too_many_arguments)]
pub fn render_input_pill(
    buf: &mut [u8],
    w: u32,
    h: u32,
    scale: f32,
    dark_mode: bool,
    active: bool,
    is_stop: bool,
    has_text: bool,
    btn_hovered: bool,
) {
    let wi = w as usize;
    let hi = h as usize;
    if buf.len() < wi * hi * 4 || wi == 0 || hi == 0 {
        return;
    }
    let s = scale.max(0.8);
    let (bg_r, bg_g, bg_b) = if dark_mode {
        (24.0f32, 30.0f32, 42.0f32)
    } else {
        (248.0f32, 250.0f32, 253.0f32)
    };
    let (bd_r, bd_g, bd_b) = if active {
        if dark_mode { (96.0, 165.0, 250.0) } else { (59.0, 130.0, 246.0) }
    } else if dark_mode {
        (78.0, 92.0, 118.0)
    } else {
        (176.0, 189.0, 210.0)
    };
    let (btn_r_col, btn_g_col, btn_b_col, glyph_r, glyph_g, glyph_b) = if is_stop {
        if btn_hovered {
            (239.0, 83.0, 80.0, 255.0, 255.0, 255.0)
        } else {
            (220.0, 68.0, 68.0, 255.0, 255.0, 255.0)
        }
    } else if has_text || btn_hovered {
        if btn_hovered {
            (96.0, 165.0, 250.0, 255.0, 255.0, 255.0)
        } else {
            (59.0, 130.0, 246.0, 255.0, 255.0, 255.0)
        }
    } else if dark_mode {
        (44.0, 54.0, 72.0, 203.0, 213.0, 225.0)
    } else {
        (226.0, 232.0, 240.0, 51.0, 65.0, 85.0)
    };

    let wf = w as f32;
    let hf = h as f32;
    let cap_r = hf / 2.0;
    let cy = cap_r;
    let seg_x0 = cap_r;
    let seg_x1 = (wf - cap_r).max(seg_x0);
    let border_w = if active { 1.6 * s.min(1.5) } else { 1.1 };
    let border_mid = cap_r - 1.25 - border_w * 0.5;
    let (bcx, bcy, br) = send_btn_circle(w as i32, h as i32, scale);

    // Stop rounded-square glyph geometry (centered at bcx, bcy)
    let sq_half = br * 0.32;
    let sq_round = (br * 0.10).max(0.8);

    // Up-arrow glyph geometry (centered at bcx, bcy)
    let arrow_half_h = br * 0.42;
    let arrow_wing = br * 0.30;
    let arrow_stroke = (1.15 * s).clamp(1.0, 2.2);

    for py in 0..hi {
        let fy = py as f32 + 0.5;
        for px in 0..wi {
            let fx = px as f32 + 0.5;
            let mut r = bg_r;
            let mut g = bg_g;
            let mut b = bg_b;

            // Smooth capsule border stroke using exact capsule SDF
            let qx = fx.clamp(seg_x0, seg_x1);
            let cap_dist = ((fx - qx).powi(2) + (fy - cy).powi(2)).sqrt();
            let ring_dist = (cap_dist - border_mid).abs() - border_w * 0.5;
            let bd_cov = (0.55 - ring_dist).clamp(0.0, 1.0);
            if bd_cov > 0.0 {
                let inv = 1.0 - bd_cov;
                r = bd_r * bd_cov + r * inv;
                g = bd_g * bd_cov + g * inv;
                b = bd_b * bd_cov + b * inv;
            }

            // Concentric circular button with analytical SDF AA
            let bdist = ((fx - bcx).powi(2) + (fy - bcy).powi(2)).sqrt();
            if bdist <= br + 1.5 {
                let btn_cov = (br + 0.5 - bdist).clamp(0.0, 1.0);
                if btn_cov > 0.0 {
                    let inv = 1.0 - btn_cov;
                    r = btn_r_col * btn_cov + r * inv;
                    g = btn_g_col * btn_cov + g * inv;
                    b = btn_b_col * btn_cov + b * inv;
                }

                // Centered vector glyph
                let g_cov = if is_stop {
                    let dx = (fx - bcx).abs() - (sq_half - sq_round);
                    let dy = (fy - bcy).abs() - (sq_half - sq_round);
                    let sd = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - sq_round;
                    (0.55 - sd).clamp(0.0, 1.0)
                } else {
                    let top_y = bcy - arrow_half_h;
                    let bot_y = bcy + arrow_half_h;
                    let d_stem = dist_to_segment(fx, fy, bcx, top_y + 0.4, bcx, bot_y);
                    let d_left = dist_to_segment(fx, fy, bcx - arrow_wing, top_y + arrow_wing, bcx, top_y);
                    let d_right = dist_to_segment(fx, fy, bcx + arrow_wing, top_y + arrow_wing, bcx, top_y);
                    let d = d_stem.min(d_left).min(d_right);
                    (arrow_stroke * 0.6 + 0.55 - d).clamp(0.0, 1.0)
                };
                if g_cov > 0.0 {
                    let inv = 1.0 - g_cov;
                    r = glyph_r * g_cov + r * inv;
                    g = glyph_g * g_cov + g * inv;
                    b = glyph_b * g_cov + b * inv;
                }
            }

            let idx = (py * wi + px) * 4;
            buf[idx] = b.round().clamp(0.0, 255.0) as u8;
            buf[idx + 1] = g.round().clamp(0.0, 255.0) as u8;
            buf[idx + 2] = r.round().clamp(0.0, 255.0) as u8;
            buf[idx + 3] = 255;
        }
    }
}

/// Pure software premultiplied-BGRA renderer for the 64-dot 3D Fibonacci sphere centered in
/// `(stage_w, stage_h)` plus optional hover-only small Close (×) badge at its top-right shoulder.
pub fn render_orb_frame(
    buf: &mut [u8],
    stage_w: u32,
    stage_h: u32,
    orb_size: u32,
    scale: f32,
    sim_t: f32,
    state: OrbState,
    poke_gain: f32,
    dark_mode: bool,
    close_btn: CloseBtnRender,
) {
    let w = stage_w as usize;
    let h = stage_h as usize;
    if buf.len() < w * h * 4 {
        return;
    }
    buf.fill(0);

    let (cx, cy) = orb_center(stage_w, stage_h, orb_size);
    let base_r = orb_size as f32 * 0.40;
    let hit_r2 = (base_r * 1.12).powi(2);

    // Circular hit-test mask inside orb radius only (outer regions stay alpha=0 click-through).
    for py in 0..h {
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

    let dot_scale = (orb_size as f32 / 80.0).max(0.8);
    for (dx, dy, dz) in dots {
        let depth = (dz + 1.0) * 0.5;
        let dot_r = (1.2 + 2.0 * depth) * dot_scale;
        let rim_r = dot_r + 1.15 * dot_scale;
        let alpha_scale = (0.28 + 0.72 * depth.powf(1.2)).clamp(0.0, 1.0);

        let x0 = (dx - rim_r - 1.0).floor().max(0.0) as i32;
        let y0 = (dy - rim_r - 1.0).floor().max(0.0) as i32;
        let x1 = (dx + rim_r + 1.0).ceil().min((w - 1) as f32) as i32;
        let y1 = (dy + rim_r + 1.0).ceil().min((h - 1) as f32) as i32;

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
                blend_pixel(buf, w, h, px, py, sr, sg, sb, src_a);
            }
        }
    }

    if close_btn.alpha > 0.02 {
        let (kx, ky, kr) = orb_close_button(stage_w, stage_h, orb_size, scale);
        let (close_bg, close_border, close_glyph) = if close_btn.hovered {
            ((220.0, 68.0, 68.0), (255.0, 148.0, 148.0), (255.0, 255.0, 255.0))
        } else if dark_mode {
            ((36.0, 44.0, 58.0), (96.0, 112.0, 138.0), (226.0, 232.0, 240.0))
        } else {
            ((245.0, 248.0, 253.0), (176.0, 189.0, 210.0), (51.0, 65.0, 85.0))
        };
        draw_side_button(buf, w, h, kx, ky, kr, close_btn.alpha, close_bg, close_border, close_glyph, false);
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
        BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreatePen,
        CreateRoundRectRgn, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint,
        FillRect, GetDC, GetStockObject, InvalidateRect, LineTo, MoveToEx, ReleaseDC, RoundRect,
        SelectObject, SetBkColor, SetBkMode, SetTextColor, SetWindowRgn, UpdateWindow,
        AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
        CLEARTYPE_QUALITY, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX,
        DT_SINGLELINE, DT_VCENTER, HBRUSH, HDC, HFONT, NULL_BRUSH, PAINTSTRUCT, PS_SOLID, SRCCOPY,
        TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetFocus, RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, UnregisterHotKey, MOD_ALT,
        MOD_NOREPEAT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CallWindowProcW, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyMenu, DispatchMessageW, GetClientRect, GetCursorPos, GetMessageW, GetWindowRect,
        GetWindowTextLengthW, GetWindowTextW, IsWindowVisible, KillTimer, LoadCursorW,
        PostMessageW, PostQuitMessage, RegisterClassW, SendMessageW, SetCursor, SetForegroundWindow,
        SetLayeredWindowAttributes, SetTimer, SetWindowDisplayAffinity, SetWindowLongPtrW,
        SetWindowPos, SetWindowTextW, ShowWindow, TrackPopupMenu, TranslateMessage,
        UpdateLayeredWindow, EN_CHANGE, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY,
        GWLP_WNDPROC, HWND_TOPMOST, IDC_ARROW, IDC_HAND, LWA_ALPHA, MF_CHECKED, MF_SEPARATOR,
        MF_STRING, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE,
        TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
        WM_APP, WM_CHAR, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY,
        WM_ERASEBKGND, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDOWN,
        WM_LBUTTONUP, WM_MOUSEMOVE, WM_NULL, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SETFOCUS,
        WM_SETFONT, WM_TIMER, WNDCLASSW, WS_CHILD, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_POPUP, WS_VISIBLE, WS_VSCROLL,
    };

    const TIMER_ANIM: usize = 1;
    const TIMER_SYNC: usize = 2;
    const TIMER_SMOKE: usize = 3;
    const HOTKEY_TOGGLE: i32 = 1;
    const WM_HUD_EVENT: u32 = WM_APP + 10;

    const ID_EDIT_INPUT: isize = 1001;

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
    const CMD_TOGGLE_THEME: usize = 305;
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
        reply_hwnd: HWND,
        reply_meta_hwnd: HWND,
        reply_edit_hwnd: HWND,
        reply_steps_hwnd: HWND,
        orb_size: u32,
        stage_w: u32,
        stage_h: u32,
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
        close_btn_pressed: bool,
        close_btn_alpha: f32,
        close_hovered: bool,
        input_active: bool,
        send_hovered: bool,
        copy_hovered: bool,
        reply_close_hovered: bool,
        menu_open: bool,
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
        font_ui: HFONT,
        font_small: HFONT,
    }

    thread_local! {
        static HUD_STATE: RefCell<Option<HudState>> = const { RefCell::new(None) };
        static OLD_EDIT_PROC: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    }

    #[derive(Clone, Copy)]
    struct LayoutSnapshot {
        orb_hwnd: HWND,
        input_hwnd: HWND,
        reply_hwnd: HWND,
        orb_x: i32,
        orb_y: i32,
        stage_w: i32,
        stage_h: i32,
        in_x: i32,
        in_y: i32,
        input_w: i32,
        input_h: i32,
        rp_x: i32,
        rp_y: i32,
        reply_w: i32,
        reply_h: i32,
    }

    fn compute_layout(st: &HudState) -> LayoutSnapshot {
        let gap = (6.0 * st.scale).round() as i32;
        let orb_cx = st.orb_x + (st.stage_w as i32) / 2;
        let in_x = (orb_cx - st.input_w / 2).clamp(12, (st.screen_w - st.input_w - 12).max(12));
        let in_y = (st.orb_y + st.stage_h as i32 + gap).clamp(12, (st.screen_h - st.input_h - 12).max(12));
        let rp_x = (orb_cx - st.reply_w / 2).clamp(12, (st.screen_w - st.reply_w - 12).max(12));
        let below_y = in_y + st.input_h + gap;
        let rp_y = if below_y + st.reply_h <= st.screen_h - 16 {
            below_y
        } else {
            (st.orb_y - st.reply_h - gap).max(12)
        };
        LayoutSnapshot {
            orb_hwnd: st.orb_hwnd,
            input_hwnd: st.input_hwnd,
            reply_hwnd: st.reply_hwnd,
            orb_x: st.orb_x,
            orb_y: st.orb_y,
            stage_w: st.stage_w as i32,
            stage_h: st.stage_h as i32,
            in_x,
            in_y,
            input_w: st.input_w,
            input_h: st.input_h,
            rp_x,
            rp_y,
            reply_w: st.reply_w,
            reply_h: st.reply_h,
        }
    }

    unsafe fn apply_layout(s: LayoutSnapshot) {
        SetWindowPos(s.orb_hwnd, HWND_TOPMOST, s.orb_x, s.orb_y, s.stage_w, s.stage_h, SWP_NOACTIVATE);
        SetWindowPos(s.input_hwnd, HWND_TOPMOST, s.in_x, s.in_y, s.input_w, s.input_h, SWP_NOACTIVATE);
        SetWindowPos(s.reply_hwnd, HWND_TOPMOST, s.rp_x, s.rp_y, s.reply_w, s.reply_h, SWP_NOACTIVATE);
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    #[inline]
    fn pt_in_tuple(x: i32, y: i32, r: (i32, i32, i32, i32)) -> bool {
        x >= r.0 && x < r.2 && y >= r.1 && y < r.3
    }

    #[inline]
    fn pt_in_circle(px: f32, py: f32, c: (f32, f32, f32)) -> bool {
        let dx = px - c.0;
        let dy = py - c.1;
        dx * dx + dy * dy <= (c.2 + 2.0).powi(2)
    }

    unsafe fn apply_win11_round(hwnd: HWND, border_color: COLORREF) {
        let pref_round: u32 = 2; // DWMWCP_ROUND
        let _ = DwmSetWindowAttribute(hwnd, 33, &pref_round as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(hwnd, 34, &border_color as *const _ as *const _, 4);
    }

    /// True rounded capsule pill & card clipping on BOTH Windows 10 and Windows 11.
    /// After SetWindowRgn succeeds, the OS owns the HRGN handle (must NOT DeleteObject it).
    unsafe fn apply_window_regions(st: &HudState) {
        let pill_rgn = CreateRoundRectRgn(0, 0, st.input_w + 1, st.input_h + 1, st.input_h, st.input_h);
        if !pill_rgn.is_null() {
            SetWindowRgn(st.input_hwnd, pill_rgn, 1);
        }
        let d = (28.0 * st.scale).round() as i32;
        let card_rgn = CreateRoundRectRgn(0, 0, st.reply_w + 1, st.reply_h + 1, d, d);
        if !card_rgn.is_null() {
            SetWindowRgn(st.reply_hwnd, card_rgn, 1);
        }
    }

    unsafe fn refresh_theme_brushes(st: &mut HudState) {
        if !st.bg_brush.is_null() {
            DeleteObject(st.bg_brush);
        }
        if !st.card_brush.is_null() {
            DeleteObject(st.card_brush);
        }
        let (pill_bg, card_bg, border) = if st.dark_mode {
            (rgb(24, 30, 42), rgb(24, 29, 40), rgb(78, 92, 118))
        } else {
            (rgb(248, 250, 253), rgb(252, 253, 255), rgb(176, 189, 210))
        };
        st.bg_brush = CreateSolidBrush(pill_bg);
        st.card_brush = CreateSolidBrush(card_bg);
        apply_win11_round(st.input_hwnd, border);
        apply_win11_round(st.reply_hwnd, border);
        InvalidateRect(st.input_hwnd, std::ptr::null(), 1);
        InvalidateRect(st.edit_hwnd, std::ptr::null(), 1);
        InvalidateRect(st.reply_hwnd, std::ptr::null(), 1);
        InvalidateRect(st.reply_meta_hwnd, std::ptr::null(), 1);
        InvalidateRect(st.reply_edit_hwnd, std::ptr::null(), 1);
        InvalidateRect(st.reply_steps_hwnd, std::ptr::null(), 1);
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
            Some((
                st.edit_hwnd,
                st.input_hwnd,
                st.state_root.clone(),
                st.orb_hwnd as isize,
                st.history.clone(),
                st.event_queue.clone(),
                seq,
                cancel,
            ))
        });

        if let Some((edit_h, input_h, root, orb_h_raw, hist_arc, q_arc, seq, cancel)) = spawned {
            // Update Win32 controls strictly AFTER releasing HUD_STATE borrow_mut().
            SetWindowTextW(edit_h, wide("").as_ptr());
            InvalidateRect(edit_h, std::ptr::null(), 1);
            InvalidateRect(input_h, std::ptr::null(), 0);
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
        render_orb_frame(
            &mut st.pixel_buf,
            st.stage_w,
            st.stage_h,
            st.orb_size,
            st.scale,
            st.last_sim_t,
            orb_state,
            poke_gain,
            st.dark_mode,
            CloseBtnRender {
                alpha: st.close_btn_alpha,
                hovered: st.close_hovered,
            },
        );

        let screen_dc = GetDC(std::ptr::null_mut());
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: st.stage_w as i32,
                biHeight: -(st.stage_h as i32),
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
            let sz = SIZE { cx: st.stage_w as i32, cy: st.stage_h as i32 };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                st.orb_hwnd,
                screen_dc,
                &pt_dst,
                &sz,
                mem_dc,
                &pt_src,
                COLORREF::default(),
                &blend,
                ULW_ALPHA,
            );
            SelectObject(mem_dc, old);
            DeleteObject(hbm);
        }
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
    }

    unsafe fn paint_edit_placeholder(hwnd: HWND) {
        if GetWindowTextLengthW(hwnd) != 0 {
            return;
        }
        HUD_STATE.with(|cell| {
            let Ok(b) = cell.try_borrow() else { return; };
            let Some(st) = b.as_ref() else { return; };
            let cue = if st.is_working {
                if st.working_text.is_empty() {
                    "正在思考与执行…"
                } else {
                    st.working_text.as_str()
                }
            } else {
                "问点什么…"
            };
            let color = if st.is_working {
                if st.dark_mode { rgb(126, 184, 255) } else { rgb(37, 99, 235) }
            } else if st.dark_mode {
                rgb(148, 163, 184)
            } else {
                rgb(100, 116, 139)
            };
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(hwnd, &mut rc);
            rc.left += 2;
            let hdc = GetDC(hwnd);
            if !hdc.is_null() {
                let old_font = SelectObject(hdc, st.font_ui);
                SetBkMode(hdc, TRANSPARENT as i32);
                SetTextColor(hdc, color);
                let mut text_w = wide(cue);
                // Remove null terminator for DrawTextW length
                let text_len = text_w.len().saturating_sub(1) as i32;
                DrawTextW(
                    hdc,
                    text_w.as_mut_ptr(),
                    text_len,
                    &mut rc,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
                SelectObject(hdc, old_font);
                ReleaseDC(hwnd, hdc);
            }
        });
    }

    unsafe extern "system" fn edit_subclass_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let old_proc = OLD_EDIT_PROC.with(|c| c.get());
        match msg {
            WM_KEYDOWN => {
                if wparam == 0x0D {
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
                    let hide_reply = HUD_STATE.with(|cell| {
                        let mut hide = None;
                        if let Ok(mut b) = cell.try_borrow_mut() {
                            if let Some(st) = b.as_mut() {
                                if st.is_working {
                                    if let Some(c) = &st.cancel_flag {
                                        c.store(true, Ordering::Relaxed);
                                    }
                                } else if st.reply_visible {
                                    st.reply_visible = false;
                                    hide = Some(st.reply_hwnd);
                                }
                            }
                        }
                        hide
                    });
                    if let Some(rp) = hide_reply {
                        ShowWindow(rp, SW_HIDE);
                    }
                    return 0;
                }
            }
            WM_CHAR => {
                // Silence default single-line EDIT beep for Enter / Escape.
                if wparam == 0x0D || wparam == 0x1B {
                    return 0;
                }
            }
            WM_PAINT => {
                let res = if old_proc != 0 {
                    let f: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                        std::mem::transmute(old_proc);
                    CallWindowProcW(Some(f), hwnd, msg, wparam, lparam)
                } else {
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                };
                paint_edit_placeholder(hwnd);
                return res;
            }
            WM_SETFOCUS | WM_KILLFOCUS | WM_KEYUP => {
                let res = if old_proc != 0 {
                    let f: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                        std::mem::transmute(old_proc);
                    CallWindowProcW(Some(f), hwnd, msg, wparam, lparam)
                } else {
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                };
                if GetWindowTextLengthW(hwnd) == 0 {
                    InvalidateRect(hwnd, std::ptr::null(), 1);
                }
                return res;
            }
            _ => {}
        }
        let res = if old_proc != 0 {
            let f: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(old_proc);
            CallWindowProcW(Some(f), hwnd, msg, wparam, lparam)
        } else {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        };
        if msg == WM_CHAR && GetWindowTextLengthW(hwnd) == 0 {
            InvalidateRect(hwnd, std::ptr::null(), 1);
        }
        res
    }

    unsafe extern "system" fn input_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(hwnd, &mut rc);
                let w = (rc.right - rc.left).max(0) as u32;
                let h = (rc.bottom - rc.top).max(0) as u32;
                let params = HUD_STATE.with(|cell| {
                    let b = cell.try_borrow().ok()?;
                    let st = b.as_ref()?;
                    let edit_empty = GetWindowTextLengthW(st.edit_hwnd) == 0;
                    Some((
                        st.scale,
                        st.dark_mode,
                        st.input_active,
                        st.is_working && edit_empty,
                        !edit_empty,
                        st.send_hovered,
                    ))
                });
                if w > 0 && h > 0 {
                    if let Some((scale, dark_mode, active, is_stop, has_text, btn_hovered)) = params {
                        let mut buf = vec![0u8; (w * h * 4) as usize];
                        render_input_pill(&mut buf, w, h, scale, dark_mode, active, is_stop, has_text, btn_hovered);
                        let mem_dc = CreateCompatibleDC(hdc);
                        let bmi = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: w as i32,
                                biHeight: -(h as i32),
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
                        let hbm = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                        if !hbm.is_null() && !bits.is_null() {
                            let old = SelectObject(mem_dc, hbm);
                            std::ptr::copy_nonoverlapping(buf.as_ptr(), bits as *mut u8, buf.len());
                            BitBlt(hdc, 0, 0, w as i32, h as i32, mem_dc, 0, 0, SRCCOPY);
                            SelectObject(mem_dc, old);
                            DeleteObject(hbm);
                        }
                        DeleteDC(mem_dc);
                    }
                }
                EndPaint(hwnd, &ps);
                0
            }
            WM_CTLCOLOREDIT => {
                let hdc = wparam as HDC;
                HUD_STATE.with(|cell| {
                    if let Ok(b) = cell.try_borrow() {
                        if let Some(st) = b.as_ref() {
                            let (fg, bg) = if st.dark_mode {
                                (rgb(242, 246, 255), rgb(24, 30, 42))
                            } else {
                                (rgb(18, 24, 38), rgb(248, 250, 253))
                            };
                            SetTextColor(hdc, fg);
                            SetBkColor(hdc, bg);
                            return st.bg_brush as LRESULT;
                        }
                    }
                    0
                })
            }
            WM_SETCURSOR => {
                let hovered = HUD_STATE.with(|c| {
                    c.try_borrow().ok().and_then(|b| b.as_ref().map(|s| s.send_hovered)).unwrap_or(false)
                });
                let cur = LoadCursorW(std::ptr::null_mut(), if hovered { IDC_HAND } else { IDC_ARROW });
                SetCursor(cur);
                1
            }
            WM_LBUTTONDOWN => {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let action = HUD_STATE.with(|cell| {
                    let b = cell.try_borrow().ok()?;
                    let st = b.as_ref()?;
                    let bc = send_btn_circle(st.input_w, st.input_h, st.scale);
                    if pt_in_circle(x as f32, y as f32, bc) {
                        let len = GetWindowTextLengthW(st.edit_hwnd);
                        let txt = if len > 0 {
                            let mut buf = vec![0u16; (len + 1) as usize];
                            let got = GetWindowTextW(st.edit_hwnd, buf.as_mut_ptr(), buf.len() as i32);
                            String::from_utf16_lossy(&buf[..got.max(0) as usize])
                        } else {
                            String::new()
                        };
                        return Some((true, txt, st.is_working, st.cancel_flag.clone(), st.edit_hwnd));
                    }
                    Some((false, String::new(), false, None, st.edit_hwnd))
                });
                if let Some((is_btn, text, working, cancel, edit_h)) = action {
                    if is_btn {
                        if !text.trim().is_empty() {
                            submit_prompt(text);
                        } else if working {
                            if let Some(c) = cancel {
                                c.store(true, Ordering::Relaxed);
                            }
                        }
                    } else {
                        SetForegroundWindow(hwnd);
                        SetFocus(edit_h);
                    }
                }
                0
            }
            WM_COMMAND => {
                let id = (wparam & 0xFFFF) as isize;
                let code = ((wparam >> 16) & 0xFFFF) as u32;
                if id == ID_EDIT_INPUT && code == EN_CHANGE {
                    let inv = HUD_STATE.with(|cell| {
                        cell.try_borrow().ok().and_then(|b| b.as_ref().map(|s| (s.edit_hwnd, s.input_hwnd)))
                    });
                    if let Some((edit_h, input_h)) = inv {
                        InvalidateRect(edit_h, std::ptr::null(), 1);
                        InvalidateRect(input_h, std::ptr::null(), 0);
                    }
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe extern "system" fn reply_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(hwnd, &mut rc);
                HUD_STATE.with(|cell| {
                    let Ok(b) = cell.try_borrow() else { return; };
                    let Some(st) = b.as_ref() else { return; };
                    FillRect(hdc, &rc, st.card_brush);

                    let d = (28.0 * st.scale).round() as i32;
                    let border_col = if st.dark_mode { rgb(72, 86, 112) } else { rgb(186, 198, 218) };
                    let pen = CreatePen(PS_SOLID as i32, 1, border_col);
                    let null_br = GetStockObject(NULL_BRUSH as i32);
                    let op = SelectObject(hdc, pen);
                    let ob = SelectObject(hdc, null_br);
                    RoundRect(hdc, 0, 0, rc.right, rc.bottom, d, d);
                    SelectObject(hdc, ob);
                    SelectObject(hdc, op);
                    DeleteObject(pen);

                    // Header hairline divider
                    let div_y = (34.0 * st.scale).round() as i32;
                    let div_col = if st.dark_mode { rgb(46, 56, 74) } else { rgb(222, 229, 240) };
                    let div_pen = CreatePen(PS_SOLID as i32, 1, div_col);
                    let odp = SelectObject(hdc, div_pen);
                    MoveToEx(hdc, (10.0 * st.scale).round() as i32, div_y, std::ptr::null_mut());
                    LineTo(hdc, rc.right - (10.0 * st.scale).round() as i32, div_y);
                    SelectObject(hdc, odp);
                    DeleteObject(div_pen);

                    let (copy_r, close_r) = reply_header_btn_rects(st.reply_w, st.scale);
                    let draw_flat_pill = |rect: (i32, i32, i32, i32), label: &str, fill: COLORREF, fg: COLORREF| {
                        let br = CreateSolidBrush(fill);
                        let pn = CreatePen(PS_SOLID as i32, 1, fill);
                        let p0 = SelectObject(hdc, pn);
                        let b0 = SelectObject(hdc, br);
                        RoundRect(hdc, rect.0, rect.1, rect.2, rect.3, 12, 12);
                        SelectObject(hdc, b0);
                        SelectObject(hdc, p0);
                        DeleteObject(br);
                        DeleteObject(pn);

                        let mut tr = RECT { left: rect.0, top: rect.1, right: rect.2, bottom: rect.3 };
                        let of = SelectObject(hdc, st.font_small);
                        SetBkMode(hdc, TRANSPARENT as i32);
                        SetTextColor(hdc, fg);
                        let mut lw = wide(label);
                        let ll = lw.len().saturating_sub(1) as i32;
                        DrawTextW(hdc, lw.as_mut_ptr(), ll, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                        SelectObject(hdc, of);
                    };

                    let (copy_bg, copy_fg) = if st.copy_hovered {
                        (rgb(59, 130, 246), rgb(255, 255, 255))
                    } else if st.dark_mode {
                        (rgb(40, 50, 68), rgb(203, 213, 225))
                    } else {
                        (rgb(232, 238, 246), rgb(51, 65, 85))
                    };
                    let (close_bg, close_fg) = if st.reply_close_hovered {
                        (rgb(220, 68, 68), rgb(255, 255, 255))
                    } else if st.dark_mode {
                        (rgb(40, 50, 68), rgb(203, 213, 225))
                    } else {
                        (rgb(232, 238, 246), rgb(51, 65, 85))
                    };
                    draw_flat_pill(copy_r, "复制", copy_bg, copy_fg);
                    draw_flat_pill(close_r, "×", close_bg, close_fg);
                });
                EndPaint(hwnd, &ps);
                0
            }
            WM_CTLCOLOREDIT => {
                let hdc = wparam as HDC;
                HUD_STATE.with(|cell| {
                    if let Ok(b) = cell.try_borrow() {
                        if let Some(st) = b.as_ref() {
                            let (fg, bg) = if st.dark_mode {
                                (rgb(238, 243, 252), rgb(24, 29, 40))
                            } else {
                                (rgb(18, 24, 38), rgb(252, 253, 255))
                            };
                            SetTextColor(hdc, fg);
                            SetBkColor(hdc, bg);
                            return st.card_brush as LRESULT;
                        }
                    }
                    0
                })
            }
            WM_CTLCOLORSTATIC => {
                let hdc = wparam as HDC;
                HUD_STATE.with(|cell| {
                    if let Ok(b) = cell.try_borrow() {
                        if let Some(st) = b.as_ref() {
                            let (fg, bg) = if st.dark_mode {
                                (rgb(148, 163, 184), rgb(24, 29, 40))
                            } else {
                                (rgb(100, 116, 139), rgb(252, 253, 255))
                            };
                            SetTextColor(hdc, fg);
                            SetBkColor(hdc, bg);
                            return st.card_brush as LRESULT;
                        }
                    }
                    0
                })
            }
            WM_SETCURSOR => {
                let hovered = HUD_STATE.with(|c| {
                    c.try_borrow().ok().and_then(|b| b.as_ref().map(|s| s.copy_hovered || s.reply_close_hovered)).unwrap_or(false)
                });
                let cur = LoadCursorW(std::ptr::null_mut(), if hovered { IDC_HAND } else { IDC_ARROW });
                SetCursor(cur);
                1
            }
            WM_LBUTTONDOWN => {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let (hide_rp, copy_txt) = HUD_STATE.with(|cell| {
                    let mut hide = None;
                    let mut copy = None;
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            let (copy_r, close_r) = reply_header_btn_rects(st.reply_w, st.scale);
                            if pt_in_tuple(x, y, close_r) {
                                st.reply_visible = false;
                                hide = Some(st.reply_hwnd);
                            } else if pt_in_tuple(x, y, copy_r) && !st.last_reply_text.is_empty() {
                                copy = Some(st.last_reply_text.clone());
                            }
                        }
                    }
                    (hide, copy)
                });
                if let Some(rp) = hide_rp {
                    ShowWindow(rp, SW_HIDE);
                } else if let Some(txt) = copy_txt {
                    let _ = stage_draft_to_clipboard(&txt);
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
                struct ReplyUpdate {
                    meta_hwnd: HWND,
                    meta: String,
                    edit_hwnd: HWND,
                    body: String,
                    steps_hwnd: HWND,
                    steps: String,
                    layout: LayoutSnapshot,
                    reply_hwnd: HWND,
                }
                let mut inv_input: Option<(HWND, HWND)> = None;
                let mut reply_upd: Option<ReplyUpdate> = None;
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        for ev in events {
                            match ev {
                                HudUiEvent::Progress { seq, text } => {
                                    if seq == st.request_seq {
                                        st.working_text = text;
                                        inv_input = Some((st.edit_hwnd, st.input_hwnd));
                                    }
                                }
                                HudUiEvent::Finished { seq, reply } => {
                                    if seq != st.request_seq {
                                        continue;
                                    }
                                    st.is_working = false;
                                    st.working_text.clear();
                                    st.cancel_flag = None;
                                    inv_input = Some((st.edit_hwnd, st.input_hwnd));
                                    let meta = if reply.model.is_empty() {
                                        "BobPilot".to_string()
                                    } else if reply.spend_summary.is_empty() {
                                        reply.model.clone()
                                    } else {
                                        format!("{} · {}", reply.model, reply.spend_summary)
                                    };
                                    let body = reply.reply.replace("\r\n", "\n").replace('\n', "\r\n");
                                    st.last_reply_text = reply.reply;
                                    let steps = if reply.steps.is_empty() {
                                        String::new()
                                    } else {
                                        format!("步骤: {}", reply.steps.join(" → "))
                                    };
                                    st.reply_visible = true;
                                    reply_upd = Some(ReplyUpdate {
                                        meta_hwnd: st.reply_meta_hwnd,
                                        meta,
                                        edit_hwnd: st.reply_edit_hwnd,
                                        body,
                                        steps_hwnd: st.reply_steps_hwnd,
                                        steps,
                                        layout: compute_layout(st),
                                        reply_hwnd: st.reply_hwnd,
                                    });
                                }
                            }
                        }
                    }
                });
                if let Some((eh, ih)) = inv_input {
                    InvalidateRect(eh, std::ptr::null(), 1);
                    InvalidateRect(ih, std::ptr::null(), 0);
                }
                if let Some(u) = reply_upd {
                    SetWindowTextW(u.meta_hwnd, wide(&u.meta).as_ptr());
                    SetWindowTextW(u.edit_hwnd, wide(&u.body).as_ptr());
                    SetWindowTextW(u.steps_hwnd, wide(&u.steps).as_ptr());
                    apply_layout(u.layout);
                    ShowWindow(u.reply_hwnd, SW_SHOWNOACTIVATE);
                    InvalidateRect(u.reply_hwnd, std::ptr::null(), 1);
                    UpdateWindow(u.reply_hwnd);
                }
                0
            }
            WM_TIMER => {
                if wparam == TIMER_SMOKE {
                    KillTimer(hwnd, TIMER_SMOKE);
                    PostQuitMessage(0);
                    return 0;
                }
                let mut topmost_handles: Vec<HWND> = Vec::new();
                let mut input_alpha_upd: Option<(HWND, u8)> = None;
                let mut inv_input_hwnd: Option<HWND> = None;
                let mut inv_reply_hwnd: Option<HWND> = None;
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
                            // Critical Z-order fix: never re-assert topmost while context menu is open!
                            if !st.dragging && !st.menu_open {
                                topmost_handles.push(st.orb_hwnd);
                                if st.input_visible {
                                    topmost_handles.push(st.input_hwnd);
                                }
                                if st.reply_visible {
                                    topmost_handles.push(st.reply_hwnd);
                                }
                            }
                        } else if wparam == TIMER_ANIM {
                            let mut cur = POINT { x: 0, y: 0 };
                            GetCursorPos(&mut cur);

                            // Top-right close badge: reveal ONLY while hovering orb (or the badge while fading).
                            let rel_x = (cur.x - st.orb_x) as f32;
                            let rel_y = (cur.y - st.orb_y) as f32;
                            let (ocx, ocy) = orb_center(st.stage_w, st.stage_h, st.orb_size);
                            let base_r = st.orb_size as f32 * 0.40;
                            let dist_orb = ((rel_x - ocx).powi(2) + (rel_y - ocy).powi(2)).sqrt();
                            let close_c = orb_close_button(st.stage_w, st.stage_h, st.orb_size, st.scale);
                            let over_close = pt_in_circle(rel_x, rel_y, close_c);
                            let over_orb = dist_orb <= base_r * 1.18;
                            let in_corridor = st.close_btn_alpha > 0.05
                                && rel_x >= ocx
                                && rel_x <= close_c.0 + close_c.2 + 4.0
                                && rel_y >= close_c.1 - close_c.2 - 4.0
                                && rel_y <= ocy;
                            let target_alpha = if over_orb || (st.close_btn_alpha > 0.05 && (over_close || in_corridor)) {
                                1.0f32
                            } else {
                                0.0f32
                            };
                            if st.close_btn_alpha < target_alpha {
                                st.close_btn_alpha = (st.close_btn_alpha + 0.22).min(target_alpha);
                            } else if st.close_btn_alpha > target_alpha {
                                st.close_btn_alpha = (st.close_btn_alpha - 0.14).max(target_alpha);
                            }
                            st.close_hovered = st.close_btn_alpha > 0.15 && over_close;

                            // Input pill resting vs active opacity & send hover
                            if st.input_visible {
                                let mut in_rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                                GetWindowRect(st.input_hwnd, &mut in_rc);
                                let over_input = cur.x >= in_rc.left
                                    && cur.x < in_rc.right
                                    && cur.y >= in_rc.top
                                    && cur.y < in_rc.bottom;
                                let focused = GetFocus() == st.edit_hwnd;
                                let next_active = over_input || focused || st.is_working;
                                let bc = send_btn_circle(st.input_w, st.input_h, st.scale);
                                let next_send_hover = over_input
                                    && pt_in_circle((cur.x - in_rc.left) as f32, (cur.y - in_rc.top) as f32, bc);
                                let active_changed = next_active != st.input_active;
                                let hover_changed = next_send_hover != st.send_hovered;
                                st.input_active = next_active;
                                st.send_hovered = next_send_hover;
                                if active_changed {
                                    input_alpha_upd = Some((st.input_hwnd, if next_active { 242 } else { 196 }));
                                }
                                if active_changed || hover_changed {
                                    inv_input_hwnd = Some(st.input_hwnd);
                                }
                            }

                            // Reply header flat button hover
                            if st.reply_visible {
                                let mut rp_rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                                GetWindowRect(st.reply_hwnd, &mut rp_rc);
                                let over_rp = cur.x >= rp_rc.left
                                    && cur.x < rp_rc.right
                                    && cur.y >= rp_rc.top
                                    && cur.y < rp_rc.bottom;
                                let (copy_r, close_r) = reply_header_btn_rects(st.reply_w, st.scale);
                                let next_copy = over_rp && pt_in_tuple(cur.x - rp_rc.left, cur.y - rp_rc.top, copy_r);
                                let next_close = over_rp && pt_in_tuple(cur.x - rp_rc.left, cur.y - rp_rc.top, close_r);
                                if next_copy != st.copy_hovered || next_close != st.reply_close_hovered {
                                    st.copy_hovered = next_copy;
                                    st.reply_close_hovered = next_close;
                                    inv_reply_hwnd = Some(st.reply_hwnd);
                                }
                            }

                            paint_orb(st);
                        }
                    }
                });
                for h in topmost_handles {
                    SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
                if let Some((ih, alpha)) = input_alpha_upd {
                    SetLayeredWindowAttributes(ih, 0, alpha, LWA_ALPHA);
                }
                if let Some(ih) = inv_input_hwnd {
                    InvalidateRect(ih, std::ptr::null(), 0);
                }
                if let Some(rh) = inv_reply_hwnd {
                    InvalidateRect(rh, std::ptr::null(), 0);
                }
                0
            }
            WM_SETCURSOR => {
                let hovered = HUD_STATE.with(|c| {
                    c.try_borrow().ok().and_then(|b| b.as_ref().map(|s| s.close_hovered)).unwrap_or(false)
                });
                let cur = LoadCursorW(std::ptr::null_mut(), if hovered { IDC_HAND } else { IDC_ARROW });
                SetCursor(cur);
                1
            }
            WM_HOTKEY => {
                if wparam as i32 == HOTKEY_TOGGLE {
                    enum HotkeyAction {
                        Hide { orb: HWND, input: HWND, reply: HWND },
                        Show {
                            snap: LayoutSnapshot,
                            show_input: bool,
                            input: HWND,
                            edit: HWND,
                            show_reply: bool,
                            reply: HWND,
                        },
                    }
                    let act = HUD_STATE.with(|cell| {
                        let mut b = cell.borrow_mut();
                        let st = b.as_mut()?;
                        let vis = IsWindowVisible(st.orb_hwnd) != 0;
                        if vis {
                            Some(HotkeyAction::Hide {
                                orb: st.orb_hwnd,
                                input: st.input_hwnd,
                                reply: st.reply_hwnd,
                            })
                        } else {
                            Some(HotkeyAction::Show {
                                snap: compute_layout(st),
                                show_input: st.input_visible,
                                input: st.input_hwnd,
                                edit: st.edit_hwnd,
                                show_reply: st.reply_visible,
                                reply: st.reply_hwnd,
                            })
                        }
                    });
                    if let Some(a) = act {
                        match a {
                            HotkeyAction::Hide { orb, input, reply } => {
                                ShowWindow(orb, SW_HIDE);
                                ShowWindow(input, SW_HIDE);
                                ShowWindow(reply, SW_HIDE);
                            }
                            HotkeyAction::Show { snap, show_input, input, edit, show_reply, reply } => {
                                apply_layout(snap);
                                ShowWindow(snap.orb_hwnd, SW_SHOW);
                                if show_input {
                                    ShowWindow(input, SW_SHOW);
                                    SetForegroundWindow(input);
                                    SetFocus(edit);
                                }
                                if show_reply {
                                    ShowWindow(reply, SW_SHOWNOACTIVATE);
                                }
                            }
                        }
                    }
                }
                0
            }
            WM_LBUTTONDOWN => {
                let mut cur = POINT { x: 0, y: 0 };
                GetCursorPos(&mut cur);
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        let rel_x = (cur.x - st.orb_x) as f32;
                        let rel_y = (cur.y - st.orb_y) as f32;
                        let close_c = orb_close_button(st.stage_w, st.stage_h, st.orb_size, st.scale);
                        if st.close_btn_alpha > 0.15 && pt_in_circle(rel_x, rel_y, close_c) {
                            st.close_btn_pressed = true;
                            st.dragging = false;
                            return;
                        }
                        st.close_btn_pressed = false;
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
                let snap = HUD_STATE.with(|cell| {
                    let mut b = cell.borrow_mut();
                    let st = b.as_mut()?;
                    if st.dragging {
                        let dx = cur.x - st.drag_down_pt.x;
                        let dy = cur.y - st.drag_down_pt.y;
                        if dx.abs() + dy.abs() > 4 {
                            st.drag_moved = true;
                        }
                        if st.drag_moved {
                            st.orb_x = (st.drag_win_pt.x + dx).clamp(0, (st.screen_w - st.stage_w as i32).max(0));
                            st.orb_y = (st.drag_win_pt.y + dy).clamp(0, (st.screen_h - st.stage_h as i32).max(0));
                            return Some(compute_layout(st));
                        }
                    }
                    None
                });
                if let Some(s) = snap {
                    apply_layout(s);
                }
                0
            }
            WM_LBUTTONUP => {
                let mut cur = POINT { x: 0, y: 0 };
                GetCursorPos(&mut cur);
                ReleaseCapture();
                enum UpAction {
                    None,
                    Quit,
                    LayoutOnly(LayoutSnapshot),
                    FocusInput { snap: LayoutSnapshot, input_hwnd: HWND, edit_hwnd: HWND },
                }
                let action = HUD_STATE.with(|cell| {
                    let mut b = cell.borrow_mut();
                    let Some(st) = b.as_mut() else { return UpAction::None; };
                    let pressed_close = st.close_btn_pressed;
                    st.close_btn_pressed = false;
                    let rel_x = (cur.x - st.orb_x) as f32;
                    let rel_y = (cur.y - st.orb_y) as f32;
                    let close_c = orb_close_button(st.stage_w, st.stage_h, st.orb_size, st.scale);

                    if pressed_close {
                        if pt_in_circle(rel_x, rel_y, close_c) {
                            return UpAction::Quit;
                        }
                        return UpAction::None;
                    }

                    let was_drag = st.dragging && st.drag_moved;
                    st.dragging = false;
                    st.drag_moved = false;
                    if was_drag {
                        let mut patch = Map::new();
                        patch.insert("x".to_string(), json!(st.orb_x));
                        patch.insert("y".to_string(), json!(st.orb_y));
                        let _ = save_prefs_patch(&st.state_root, &patch);
                        UpAction::LayoutOnly(compute_layout(st))
                    } else {
                        st.input_visible = true;
                        UpAction::FocusInput {
                            snap: compute_layout(st),
                            input_hwnd: st.input_hwnd,
                            edit_hwnd: st.edit_hwnd,
                        }
                    }
                });
                // Perform all windowing/focus calls strictly AFTER releasing HUD_STATE borrow_mut()!
                match action {
                    UpAction::None => {}
                    UpAction::Quit => PostQuitMessage(0),
                    UpAction::LayoutOnly(snap) => apply_layout(snap),
                    UpAction::FocusInput { snap, input_hwnd, edit_hwnd } => {
                        apply_layout(snap);
                        ShowWindow(input_hwnd, SW_SHOW);
                        SetForegroundWindow(input_hwnd);
                        SetFocus(edit_hwnd);
                    }
                }
                0
            }
            WM_RBUTTONUP => {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                let hmenu = CreatePopupMenu();
                let (cm, wm, dark, stopped, stealth, in_vis, root) = HUD_STATE.with(|cell| {
                    let mut b = cell.borrow_mut();
                    let st = b.as_mut().unwrap();
                    st.menu_open = true;
                    (
                        st.control_mode.clone(),
                        st.wechat_mode.clone(),
                        st.dark_mode,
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
                let theme_lbl = if dark { "外观: 切换为浅色" } else { "外观: 切换为深色" };
                AppendMenuW(hmenu, MF_STRING, CMD_TOGGLE_THEME, wide(theme_lbl).as_ptr());
                let kill_lbl = if stopped { "解除急停" } else { "紧急停止" };
                AppendMenuW(hmenu, MF_STRING, CMD_TOGGLE_KILL, wide(kill_lbl).as_ptr());
                AppendMenuW(hmenu, MF_STRING, CMD_OPEN_EDGE, wide("打开正常 Edge 工作窗").as_ptr());
                AppendMenuW(hmenu, flag_if(stealth), CMD_TOGGLE_STEALTH, wide("截屏隐身 (Stealth)").as_ptr());
                AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
                AppendMenuW(hmenu, MF_STRING, CMD_EXIT, wide("退出 BobPilot").as_ptr());

                SetForegroundWindow(hwnd);
                let cmd = TrackPopupMenu(
                    hmenu,
                    TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_RETURNCMD,
                    pt.x,
                    pt.y,
                    0,
                    hwnd,
                    std::ptr::null(),
                ) as usize;
                DestroyMenu(hmenu);
                PostMessageW(hwnd, WM_NULL, 0, 0);
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        st.menu_open = false;
                    }
                });

                let set_pref = |k: &str, v: &str| {
                    let mut patch = Map::new();
                    patch.insert(k.to_string(), json!(v));
                    let _ = save_prefs_patch(&root, &patch);
                };
                match cmd {
                    CMD_TOGGLE_INPUT => {
                        let upd = HUD_STATE.with(|cell| {
                            let mut b = cell.borrow_mut();
                            let st = b.as_mut()?;
                            st.input_visible = !st.input_visible;
                            let hide_rp = if !st.input_visible {
                                st.reply_visible = false;
                                Some(st.reply_hwnd)
                            } else {
                                None
                            };
                            Some((st.input_hwnd, st.input_visible, hide_rp))
                        });
                        if let Some((ih, vis, hide_rp)) = upd {
                            ShowWindow(ih, if vis { SW_SHOW } else { SW_HIDE });
                            if let Some(rp) = hide_rp {
                                ShowWindow(rp, SW_HIDE);
                            }
                        }
                    }
                    CMD_CLEAR_HISTORY => {
                        let hide_rp = HUD_STATE.with(|cell| {
                            let mut b = cell.borrow_mut();
                            let st = b.as_mut()?;
                            if let Ok(mut h) = st.history.lock() {
                                h.clear();
                            }
                            st.reply_visible = false;
                            Some(st.reply_hwnd)
                        });
                        if let Some(rp) = hide_rp {
                            ShowWindow(rp, SW_HIDE);
                        }
                    }
                    CMD_CTRL_OBSERVE => set_pref("control_mode", "observe"),
                    CMD_CTRL_TUTOR => set_pref("control_mode", "tutor"),
                    CMD_CTRL_COPILOT => set_pref("control_mode", "copilot"),
                    CMD_CTRL_AUTO => set_pref("control_mode", "auto"),
                    CMD_WX_READONLY => set_pref("wechat_mode", "readonly"),
                    CMD_WX_DRAFT => set_pref("wechat_mode", "draft_assist"),
                    CMD_WX_CONFIRM => set_pref("wechat_mode", "interactive_confirm"),
                    CMD_TOGGLE_THEME => {
                        let next_theme = if dark { "light" } else { "dark" };
                        set_pref("theme", next_theme);
                        HUD_STATE.with(|cell| {
                            if let Some(st) = cell.borrow_mut().as_mut() {
                                st.dark_mode = !dark;
                                refresh_theme_brushes(st);
                                paint_orb(st);
                            }
                        });
                    }
                    CMD_TOGGLE_KILL => {
                        let ks = KillSwitch::new(&root);
                        if stopped {
                            let _ = ks.reset();
                        } else {
                            let _ = ks.trigger("hud_menu_stop");
                        }
                    }
                    CMD_OPEN_EDGE => {
                        let _ = launch_clean_edge(&root, "https://www.youtube.com/", 9222);
                    }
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
                HUD_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        if !st.bg_brush.is_null() {
                            DeleteObject(st.bg_brush);
                            st.bg_brush = std::ptr::null_mut();
                        }
                        if !st.card_brush.is_null() {
                            DeleteObject(st.card_brush);
                            st.card_brush = std::ptr::null_mut();
                        }
                        if !st.font_ui.is_null() {
                            DeleteObject(st.font_ui);
                            st.font_ui = std::ptr::null_mut();
                        }
                        if !st.font_small.is_null() {
                            DeleteObject(st.font_small);
                            st.font_small = std::ptr::null_mut();
                        }
                    }
                });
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
    let side_pad = (22.0 * scale).round() as u32;
    let top_pad = (8.0 * scale).round() as u32;
    let stage_w = orb_size + side_pad * 2;
    let stage_h = orb_size + top_pad;
    let input_w = (350.0 * scale).round() as i32;
    let mut input_h = (42.0 * scale).round() as i32;
    if input_h % 2 != 0 {
        input_h += 1;
    }
    let reply_w = (350.0 * scale).round() as i32;
    let reply_h = (250.0 * scale).round() as i32;

    let prefs = load_prefs(&state_root);
    let default_x = (metrics.primary_width - stage_w as i32 - 120).max(20);
    let default_y = (metrics.primary_height - stage_h as i32 - 140).max(20);
    let orb_x = prefs.x.unwrap_or(default_x).clamp(16, (metrics.primary_width - stage_w as i32 - 16).max(16));
    let orb_y = prefs.y.unwrap_or(default_y).clamp(16, (metrics.primary_height - stage_h as i32 - 16).max(16));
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
            stage_w as i32,
            stage_h as i32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        if orb_hwnd.is_null() {
            return Err("CreateWindowExW failed for BobPilot Orb".to_string());
        }

        // Create input_hwnd and reply_hwnd WITHOUT WS_VISIBLE and WITHOUT owner HWND so
        // HUD_STATE is populated before first paint and context menus layer cleanly.
        let input_hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls_in.as_ptr(),
            wide("BobPilot Input").as_ptr(),
            WS_POPUP,
            orb_x,
            orb_y + stage_h as i32 + 6,
            input_w,
            input_h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        SetLayeredWindowAttributes(input_hwnd, 0, 196, LWA_ALPHA);

        let reply_hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls_rp.as_ptr(),
            wide("BobPilot Reply").as_ptr(),
            WS_POPUP,
            orb_x,
            orb_y + stage_h as i32 + input_h + 12,
            reply_w,
            reply_h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        SetLayeredWindowAttributes(reply_hwnd, 0, 240, LWA_ALPHA);

        let font_ui = CreateFontW(
            -((15.0 * scale).round() as i32),
            0, 0, 0, 400, 0, 0, 0, 1, 0, 0, CLEARTYPE_QUALITY as u32, 0,
            wide("Microsoft YaHei UI").as_ptr(),
        );
        let font_small = CreateFontW(
            -((12.0 * scale).round() as i32),
            0, 0, 0, 400, 0, 0, 0, 1, 0, 0, CLEARTYPE_QUALITY as u32, 0,
            wide("Microsoft YaHei UI").as_ptr(),
        );

        let (bcx, _, br) = send_btn_circle(input_w, input_h, scale);
        let edit_left = (18.0 * scale).round() as i32;
        let edit_h = (22.0 * scale).round() as i32;
        let edit_w = ((bcx - br) as i32 - edit_left - (10.0 * scale).round() as i32).max(40);

        let edit_hwnd = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            wide("").as_ptr(),
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            edit_left,
            (input_h - edit_h) / 2,
            edit_w,
            edit_h,
            input_hwnd,
            ID_EDIT_INPUT as _,
            hinst,
            std::ptr::null(),
        );
        SendMessageW(edit_hwnd, WM_SETFONT, font_ui as usize, 1);

        // Reply card child controls (buttons are owner-drawn in reply_wnd_proc)
        let r_pad = (12.0 * scale).round() as i32;
        let (copy_r, _) = reply_header_btn_rects(reply_w, scale);
        let hdr_h = (20.0 * scale).round() as i32;
        let ftr_h = (20.0 * scale).round() as i32;
        let div_y = (34.0 * scale).round() as i32;

        let reply_meta_hwnd = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide("BobPilot").as_ptr(),
            WS_CHILD | WS_VISIBLE,
            r_pad,
            (8.0 * scale).round() as i32,
            (copy_r.0 - r_pad - 6).max(40),
            hdr_h,
            reply_hwnd,
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        SendMessageW(reply_meta_hwnd, WM_SETFONT, font_small as usize, 1);

        let reply_edit_hwnd = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            wide("").as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE as u32 | ES_READONLY as u32 | ES_AUTOVSCROLL as u32,
            r_pad,
            div_y + (8.0 * scale).round() as i32,
            reply_w - r_pad * 2,
            reply_h - div_y - ftr_h - (18.0 * scale).round() as i32,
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
            reply_h - ftr_h - (6.0 * scale).round() as i32,
            reply_w - r_pad * 2,
            ftr_h,
            reply_hwnd,
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        SendMessageW(reply_steps_hwnd, WM_SETFONT, font_small as usize, 1);

        let old_edit_proc = SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, edit_subclass_proc as *const () as isize);
        OLD_EDIT_PROC.with(|c| c.set(old_edit_proc));

        let init_state = HudState {
            state_root,
            is_stopped: ks.is_triggered(),
            ks,
            scale,
            screen_w: metrics.primary_width,
            screen_h: metrics.primary_height,
            orb_hwnd,
            input_hwnd,
            edit_hwnd,
            reply_hwnd,
            reply_meta_hwnd,
            reply_edit_hwnd,
            reply_steps_hwnd,
            orb_size,
            stage_w,
            stage_h,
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
            close_btn_pressed: false,
            close_btn_alpha: 0.0,
            close_hovered: false,
            input_active: false,
            send_hovered: false,
            copy_hovered: false,
            reply_close_hovered: false,
            menu_open: false,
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
            pixel_buf: vec![0u8; (stage_w * stage_h * 4) as usize],
            bg_brush: std::ptr::null_mut(),
            card_brush: std::ptr::null_mut(),
            font_ui,
            font_small,
        };

        // Store HUD_STATE BEFORE any painting or ShowWindow so WM_PAINT/WM_ERASEBKGND never see None.
        HUD_STATE.with(|cell| {
            *cell.borrow_mut() = Some(init_state);
        });
        let init_layout = HUD_STATE.with(|cell| {
            let mut b = cell.borrow_mut();
            let st = b.as_mut()?;
            refresh_theme_brushes(st);
            apply_window_regions(st);
            paint_orb(st);
            Some(compute_layout(st))
        });
        // Layout, show & synchronously paint AFTER releasing borrow_mut().
        if let Some(snap) = init_layout {
            apply_layout(snap);
        }
        ShowWindow(input_hwnd, SW_SHOWNOACTIVATE);
        InvalidateRect(input_hwnd, std::ptr::null(), 1);
        UpdateWindow(input_hwnd);
        InvalidateRect(edit_hwnd, std::ptr::null(), 1);
        UpdateWindow(edit_hwnd);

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
        let (stage_w, stage_h, orb_size, scale) = (128u32, 92u32, 84u32, 1.0f32);
        let (cx, cy) = orb_center(stage_w, stage_h, orb_size);
        let mut buf = vec![0u8; (stage_w * stage_h * 4) as usize];
        render_orb_frame(
            &mut buf,
            stage_w,
            stage_h,
            orb_size,
            scale,
            0.5,
            OrbState::Think,
            1.0,
            true,
            CloseBtnRender::default(),
        );
        // Center pixel inside orb always has alpha >= 2 so clicks never fall through.
        let center_a = buf[((cy as usize) * stage_w as usize + cx as usize) * 4 + 3];
        assert!(center_a >= 2);
        // Close badge area stays strictly transparent when hidden.
        let (kx, ky, _) = orb_close_button(stage_w, stage_h, orb_size, scale);
        let close_a = buf[(ky as usize * stage_w as usize + kx as usize) * 4 + 3];
        assert_eq!(close_a, 0);
        // Top-left corner stays strictly transparent.
        assert_eq!(buf[3], 0);
    }

    #[test]
    fn close_button_is_top_right_and_only_renders_on_hover() {
        let (stage_w, stage_h, orb_size, scale) = (192u32, 138u32, 126u32, 1.5f32);
        let (cx, cy) = orb_center(stage_w, stage_h, orb_size);
        let (kx, ky, _) = orb_close_button(stage_w, stage_h, orb_size, scale);
        assert!(kx > cx && ky < cy);
        let mut buf = vec![0u8; (stage_w * stage_h * 4) as usize];
        render_orb_frame(
            &mut buf,
            stage_w,
            stage_h,
            orb_size,
            scale,
            0.5,
            OrbState::Nap,
            1.0,
            true,
            CloseBtnRender {
                alpha: 1.0,
                hovered: true,
            },
        );
        let close_a = buf[(ky as usize * stage_w as usize + kx as usize) * 4 + 3];
        assert!(close_a > 100);
        // Left side has NO stop button even when close badge is visible.
        let left_x = (cx - (kx - cx)).max(0.0) as usize;
        let left_a = buf[(ky as usize * stage_w as usize + left_x) * 4 + 3];
        assert_eq!(left_a, 0);
    }

    #[test]
    fn send_btn_circle_is_concentric_and_render_pill_smooth() {
        let (iw, ih, s) = (525i32, 64i32, 1.5f32);
        let (bcx, bcy, br) = send_btn_circle(iw, ih, s);
        let gap_top = bcy - br;
        let gap_bot = ih as f32 - (bcy + br);
        let gap_right = iw as f32 - (bcx + br);
        assert!((gap_top - gap_bot).abs() < 0.01);
        assert!((gap_top - gap_right).abs() < 0.01);

        let mut buf = vec![0u8; (iw * ih * 4) as usize];
        render_input_pill(&mut buf, iw as u32, ih as u32, s, true, true, true, false, false);
        let idx = ((bcy as usize) * iw as usize + bcx as usize) * 4;
        // Center of stop square glyph is bright white.
        assert!(buf[idx] > 200 && buf[idx + 1] > 200 && buf[idx + 2] > 200);

        render_input_pill(&mut buf, iw as u32, ih as u32, s, true, true, false, true, false);
        // Center of send arrow stem is bright white.
        assert!(buf[idx] > 200 && buf[idx + 1] > 200 && buf[idx + 2] > 200);
    }
}
