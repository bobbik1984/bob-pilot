//! Pure Win32 per-pixel alpha Spinning Fibonacci Orb HUD with top-right hover-only
//! Minimize (−) and close (×) badges + SDF anti-aliased glass single-pill input + rounded reply card
//! (zero WebView2, zero Electron, zero click fall-through, Win10 & Win11 compatible).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrbState {
    Setup,
    Nap,
    Think,
    Authorizing,
    Done,
    Paused,
    Stopped,
}

// Keep hover transitions and active work responsive. Idle motion advances on wall time.
fn animation_period_ms(active: bool, setup: bool) -> u32 {
    if active { 33 } else if setup { 125 } else { 100 }
}

#[test]
fn idle_animation_saves_ticks_without_slowing_interaction() {
    assert_eq!(animation_period_ms(true, true), 33);
    assert_eq!(animation_period_ms(true, false), 33);
    assert_eq!(animation_period_ms(false, false), 100);
    assert_eq!(animation_period_ms(false, true), 125);
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CloseBtnRender {
    pub alpha: f32,
    pub hovered: bool,
    pub minimize_hovered: bool,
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

// Opposite shoulders keep the exit target away from the minimize target.
pub fn orb_minimize_button(w:u32,h:u32,size:u32,scale:f32) -> (f32,f32,f32) {
    let (x,y,r)=orb_close_button(w,h,size,scale);
    (w as f32-x,y,r)
}

#[derive(Clone,Copy,PartialEq,Eq,Debug)]
enum OrbButton { Minimize, Close }

/// Pure geometry helper: returns `(cx, cy, r)` for the circular send/stop button
/// mathematically concentric with the pill's right semicircular cap.
pub fn send_btn_circle(input_w: i32, input_h: i32, scale: f32) -> (f32, f32, f32) {
    let cap_r = input_h as f32 / 2.0;
    let inset = (6.0 * scale.max(0.8)).round();
    let r = (cap_r - inset).max(6.0);
    (input_w as f32 - cap_r, cap_r, r)
}

/// Pure geometry helper: returns `(cx, cy, r)` for the microphone button sitting immediately
/// to the left of `send_btn_circle` with symmetric spacing.
pub fn mic_btn_circle(input_w: i32, input_h: i32, scale: f32) -> (f32, f32, f32) {
    let (scx, scy, sr) = send_btn_circle(input_w, input_h, scale);
    let gap = (6.0 * scale.max(0.8)).round();
    (scx - sr * 2.0 - gap, scy, sr)
}

const INPUT_IDLE_ALPHA: u8 = 202;
const INPUT_ACTIVE_ALPHA: u8 = 242;

fn input_gray(dark: bool) -> u8 {
    if dark {
        20
    } else {
        250
    }
}

/// The native EDIT paints its own opaque background. Its host and the SDF
/// surface must *partition* the capsule, never blend two backgrounds.
fn edit_rect(w: i32, h: i32, scale: f32) -> (i32, i32, i32, i32) {
    let (cx, _, r) = mic_btn_circle(w, h, scale);
    let left = (18.0 * scale).round() as i32;
    let height = (22.0 * scale).round() as i32;
    let right = (cx - r) as i32 - (8.0 * scale).round() as i32;
    (left, (h - height) / 2, (right - left).max(40), height)
}

fn voice_session_current(
    current: Option<&std::sync::Arc<std::sync::atomic::AtomicBool>>,
    event: &std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> bool {
    !event.load(std::sync::atomic::Ordering::Acquire)
        && current.is_some_and(|s| std::sync::Arc::ptr_eq(s, event))
}

#[cfg(windows)]
pub(crate) mod debug_history;
#[cfg(windows)]
mod history_card;
mod login;

fn is_stop_phrase(text: &str) -> bool {
    matches!(
        text.trim()
            .trim_end_matches(['。', '！', '!', '.'])
            .to_ascii_lowercase()
            .as_str(),
        "停止" | "停下" | "取消任务" | "停止任务" | "stop" | "cancel"
    )
}

/// Pure helper: compute remaining quota ratio in `[0.0, 1.0]`.
pub fn quota_remaining_ratio(spend_usd: f64, cap_usd: f64) -> f32 {
    if !cap_usd.is_finite() || cap_usd <= 0.0 {
        return 1.0;
    }
    let spent = spend_usd.max(0.0);
    (((cap_usd - spent) / cap_usd) as f32).clamp(0.0, 1.0)
}

// Reserve the entire floating toolbar even while faded out. Scrolling or
// hovering must never move the text underneath copy, quota or close.
#[cfg(any(windows, test))]
fn reply_padding(scale: f32) -> (i32, i32) {
    let s = scale.max(0.8);
    ((32.0 * s).round() as i32, (14.0 * s).round() as i32)
}

/// Pure geometry helper: returns `(quota_circle, copy_circle, close_circle)` tucked neatly
/// in the top-right corner of the reply board (each tuple is `(cx, cy, r)`).
pub fn reply_micro_controls(
    reply_w: i32,
    scale: f32,
) -> ((f32, f32, f32), (f32, f32, f32), (f32, f32, f32)) {
    let s = scale.max(0.8);
    let r = (9.0 * s).round().max(7.5);
    let cy = (16.0 * s).round();
    let pad_r = (11.0 * s).round();
    let gap = (6.0 * s).round();

    let close_cx = reply_w as f32 - pad_r - r;
    let copy_cx = close_cx - r * 2.0 - gap;
    let quota_cx = copy_cx - r * 2.0 - gap;
    ((quota_cx, cy, r), (copy_cx, cy, r), (close_cx, cy, r))
}

#[derive(Debug, Clone, Copy)]
pub struct ReplyCardRender {
    pub scale: f32,
    pub dark_mode: bool,
    pub chrome_alpha: f32,
    pub quota_remaining: f32,
    pub quota_hovered: bool,
    pub copy_enabled: bool,
    pub copy_hovered: bool,
    pub copied: bool,
    pub close_hovered: bool,
    pub show_scroll_thumb: bool,
    pub scroll_ratio: f32,
    pub thumb_ratio: f32,
}

/// Pure software SDF anti-aliased BGRA renderer for the minimalist floating reply board,
/// smooth rounded border, optional slim scroll thumb, and hover-only top-right micro-controls
/// (quota remaining progress ring, vector copy icon / checkmark, close `×`).
pub fn render_reply_card(buf: &mut [u8], w: u32, h: u32, p: ReplyCardRender) {
    let wi = w as usize;
    let hi = h as usize;
    if buf.len() < wi * hi * 4 || wi == 0 || hi == 0 {
        return;
    }
    let s = p.scale.max(0.8);
    let (bg_r, bg_g, bg_b) = if p.dark_mode {
        (20.0f32, 20.0f32, 20.0f32)
    } else {
        (250.0f32, 250.0f32, 250.0f32)
    };
    let (bd_r, bd_g, bd_b) = if p.dark_mode {
        (58.0f32, 58.0f32, 58.0f32)
    } else {
        (212.0f32, 212.0f32, 212.0f32)
    };

    let wf = w as f32;
    let hf = h as f32;
    let corner_r = (14.0 * s).min(wf / 2.0).min(hf / 2.0);
    let inner_hw = (wf / 2.0 - corner_r).max(0.0);
    let inner_hh = (hf / 2.0 - corner_r).max(0.0);
    let cx = wf / 2.0;
    let cy = hf / 2.0;
    let stroke_w = 1.0f32;
    let border_mid = corner_r - 1.0;

    let (quota_c, copy_c, close_c) = reply_micro_controls(w as i32, p.scale);
    let show_chrome = p.chrome_alpha > 0.02;

    // Backing micro-capsule bounds covering all 3 top-right icons
    let cap_pad = 3.0 * s;
    let cap_left = quota_c.0 - quota_c.2 - cap_pad;
    let cap_right = close_c.0 + close_c.2 + cap_pad;
    let cap_top = close_c.1 - close_c.2 - cap_pad;
    let cap_bot = close_c.1 + close_c.2 + cap_pad;
    let cap_r = (cap_bot - cap_top) / 2.0;
    let cap_cy = (cap_top + cap_bot) / 2.0;
    let cap_seg_l = cap_left + cap_r;
    let cap_seg_r = (cap_right - cap_r).max(cap_seg_l);

    let (cap_bg_r, cap_bg_g, cap_bg_b) = if p.dark_mode {
        (34.0f32, 42.0f32, 58.0f32)
    } else {
        (236.0f32, 241.0f32, 249.0f32)
    };
    let (ring_col_r, ring_col_g, ring_col_b) = if p.quota_remaining < 0.10 {
        (239.0f32, 68.0f32, 68.0f32)
    } else if p.quota_remaining < 0.25 {
        (245.0f32, 158.0f32, 11.0f32)
    } else if p.dark_mode {
        (96.0f32, 165.0f32, 250.0f32)
    } else {
        (37.0f32, 99.0f32, 235.0f32)
    };
    let (track_r, track_g, track_b) = if p.dark_mode {
        (68.0f32, 80.0f32, 102.0f32)
    } else {
        (203.0f32, 213.0f32, 225.0f32)
    };
    let (ico_r, ico_g, ico_b) = if p.dark_mode {
        (203.0f32, 213.0f32, 225.0f32)
    } else {
        (71.0f32, 85.0f32, 105.0f32)
    };

    // Optional slim scroll thumb geometry
    let thumb_w = (3.0 * s).max(2.0);
    let thumb_right = wf - (4.0 * s);
    let thumb_left = thumb_right - thumb_w;
    let track_top = 12.0 * s;
    let track_bot = (hf - 12.0 * s).max(track_top + 10.0);
    let track_h = track_bot - track_top;
    let thumb_h = (track_h * p.thumb_ratio.clamp(0.15, 1.0)).max(16.0);
    let thumb_top = track_top + (track_h - thumb_h) * p.scroll_ratio.clamp(0.0, 1.0);
    let thumb_bot = thumb_top + thumb_h;

    let blend_rgb = |r: &mut f32, g: &mut f32, b: &mut f32, sr: f32, sg: f32, sb: f32, a: f32| {
        let ca = a.clamp(0.0, 1.0);
        let inv = 1.0 - ca;
        *r = sr * ca + *r * inv;
        *g = sg * ca + *g * inv;
        *b = sb * ca + *b * inv;
    };

    for py in 0..hi {
        let fy = py as f32 + 0.5;
        for px in 0..wi {
            let fx = px as f32 + 0.5;
            let mut r = bg_r;
            let mut g = bg_g;
            let mut b = bg_b;

            // Smooth rounded card border SDF + sub-pixel outer alpha AA (zero square-ear artifacts)
            let qx = (fx - cx).abs() - inner_hw;
            let qy = (fy - cy).abs() - inner_hh;
            let sd_corner = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0);
            let outer_cov = (corner_r - 0.5 - sd_corner).clamp(0.0, 1.0);
            if outer_cov <= 0.002 {
                let idx = (py * wi + px) * 4;
                buf[idx] = 0;
                buf[idx + 1] = 0;
                buf[idx + 2] = 0;
                buf[idx + 3] = 0;
                continue;
            }
            let ring_dist = (sd_corner - border_mid).abs() - stroke_w * 0.5;
            let bd_cov = (0.55 - ring_dist).clamp(0.0, 1.0);
            if bd_cov > 0.0 {
                blend_rgb(&mut r, &mut g, &mut b, bd_r, bd_g, bd_b, bd_cov);
            }

            // Slim translucent scroll thumb (only when overflowing)
            if p.show_scroll_thumb && fx >= thumb_left - 1.0 && fx <= thumb_right + 1.0 && fy >= thumb_top - 1.0 && fy <= thumb_bot + 1.0 {
                let tw_r = thumb_w / 2.0;
                let tx = (thumb_left + thumb_right) / 2.0;
                let ty = fy.clamp(thumb_top + tw_r, (thumb_bot - tw_r).max(thumb_top + tw_r));
                let d = ((fx - tx).powi(2) + (fy - ty).powi(2)).sqrt();
                let cov = (tw_r + 0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let (tr, tg, tb, ta) = if p.dark_mode {
                        (148.0, 163.0, 184.0, 0.45)
                    } else {
                        (100.0, 116.0, 139.0, 0.35)
                    };
                    blend_rgb(&mut r, &mut g, &mut b, tr, tg, tb, cov * ta);
                }
            }

            // Hover-only micro-controls in top-right corner
            if show_chrome && fy >= cap_top - 2.0 && fy <= cap_bot + 2.0 && fx >= cap_left - 2.0 && fx <= cap_right + 2.0 {
                let cq = fx.clamp(cap_seg_l, cap_seg_r);
                let cd = ((fx - cq).powi(2) + (fy - cap_cy).powi(2)).sqrt();
                let cap_cov = (cap_r + 0.5 - cd).clamp(0.0, 1.0);
                if cap_cov > 0.0 {
                    blend_rgb(&mut r, &mut g, &mut b, cap_bg_r, cap_bg_g, cap_bg_b, cap_cov * 0.90 * p.chrome_alpha);
                }

                // 1) Quota progress ring (clockwise from 12 o'clock)
                let qd = ((fx - quota_c.0).powi(2) + (fy - quota_c.1).powi(2)).sqrt();
                if qd <= quota_c.2 + 1.0 {
                    if p.quota_hovered {
                        let hc = (quota_c.2 + 0.3 - qd).clamp(0.0, 1.0);
                        blend_rgb(&mut r, &mut g, &mut b, ring_col_r, ring_col_g, ring_col_b, hc * 0.16 * p.chrome_alpha);
                    }
                    let ring_r = quota_c.2 * 0.62;
                    let ring_half_w = (1.15 * s).clamp(1.0, 1.9);
                    let rd = (qd - ring_r).abs() - ring_half_w;
                    let rc = (0.55 - rd).clamp(0.0, 1.0);
                    if rc > 0.0 {
                        // Angle clockwise starting from 12 o'clock (0, -1) in [0, 1)
                        let mut ang = (fx - quota_c.0).atan2(-(fy - quota_c.1));
                        if ang < 0.0 {
                            ang += std::f32::consts::TAU;
                        }
                        let frac = ang / std::f32::consts::TAU;
                        if frac <= p.quota_remaining {
                            blend_rgb(&mut r, &mut g, &mut b, ring_col_r, ring_col_g, ring_col_b, rc * p.chrome_alpha);
                        } else {
                            blend_rgb(&mut r, &mut g, &mut b, track_r, track_g, track_b, rc * p.chrome_alpha);
                        }
                    }
                }

                // 2) Copy micro-icon (two overlapping squares) or green checkmark
                let cyd = ((fx - copy_c.0).powi(2) + (fy - copy_c.1).powi(2)).sqrt();
                if p.copy_enabled && cyd <= copy_c.2 + 1.0 {
                    if p.copy_hovered || p.copied {
                        let hc = (copy_c.2 + 0.3 - cyd).clamp(0.0, 1.0);
                        let (hr, hg, hb) = if p.copied { (34.0, 197.0, 94.0) } else { (59.0, 130.0, 246.0) };
                        blend_rgb(&mut r, &mut g, &mut b, hr, hg, hb, hc * 0.22 * p.chrome_alpha);
                    }
                    let stroke = (0.8 * s).clamp(0.7, 1.3);
                    let (gr, gg, gb) = if p.copied {
                        (34.0, 197.0, 94.0)
                    } else if p.copy_hovered {
                        (255.0, 255.0, 255.0)
                    } else {
                        (ico_r, ico_g, ico_b)
                    };
                    if p.copied {
                        let d1 = dist_to_segment(
                            fx, fy,
                            copy_c.0 - copy_c.2 * 0.38, copy_c.1 + copy_c.2 * 0.02,
                            copy_c.0 - copy_c.2 * 0.08, copy_c.1 + copy_c.2 * 0.34,
                        );
                        let d2 = dist_to_segment(
                            fx, fy,
                            copy_c.0 - copy_c.2 * 0.08, copy_c.1 + copy_c.2 * 0.34,
                            copy_c.0 + copy_c.2 * 0.42, copy_c.1 - copy_c.2 * 0.28,
                        );
                        let cov = (stroke * 0.8 + 0.55 - d1.min(d2)).clamp(0.0, 1.0);
                        if cov > 0.0 {
                            blend_rgb(&mut r, &mut g, &mut b, gr, gg, gb, cov * p.chrome_alpha);
                        }
                    } else {
                        let half = copy_c.2 * 0.32;
                        let off = copy_c.2 * 0.14;
                        let box_sd = |cx0: f32, cy0: f32| -> f32 {
                            let dx = (fx - cx0).abs() - half;
                            let dy = (fy - cy0).abs() - half;
                            (dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0)).abs() - stroke * 0.5
                        };
                        let d_front = box_sd(copy_c.0 - off * 0.7, copy_c.1 + off * 0.7);
                        let d_back = box_sd(copy_c.0 + off * 0.9, copy_c.1 - off * 0.9);
                        let cov = (0.55 - d_front.min(d_back)).clamp(0.0, 1.0);
                        if cov > 0.0 {
                            blend_rgb(&mut r, &mut g, &mut b, gr, gg, gb, cov * p.chrome_alpha);
                        }
                    }
                }

                // 3) Close micro-icon (×)
                let xd = ((fx - close_c.0).powi(2) + (fy - close_c.1).powi(2)).sqrt();
                if xd <= close_c.2 + 1.0 {
                    if p.close_hovered {
                        let hc = (close_c.2 + 0.3 - xd).clamp(0.0, 1.0);
                        blend_rgb(&mut r, &mut g, &mut b, 220.0, 68.0, 68.0, hc * 0.88 * p.chrome_alpha);
                    }
                    let (gr, gg, gb) = if p.close_hovered {
                        (255.0, 255.0, 255.0)
                    } else {
                        (ico_r, ico_g, ico_b)
                    };
                    let xh = close_c.2 * 0.32;
                    let xs = (0.9 * s).clamp(0.8, 1.4);
                    let d1 = dist_to_segment(fx, fy, close_c.0 - xh, close_c.1 - xh, close_c.0 + xh, close_c.1 + xh);
                    let d2 = dist_to_segment(fx, fy, close_c.0 - xh, close_c.1 + xh, close_c.0 + xh, close_c.1 - xh);
                    let cov = (xs * 0.6 + 0.55 - d1.min(d2)).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        blend_rgb(&mut r, &mut g, &mut b, gr, gg, gb, cov * p.chrome_alpha);
                    }
                }
            }

            // Premultiplied BGRA for silky smooth UpdateLayeredWindow(ULW_ALPHA) compositing
            let idx = (py * wi + px) * 4;
            buf[idx] = (b * outer_cov).round().clamp(0.0, 255.0) as u8;
            buf[idx + 1] = (g * outer_cov).round().clamp(0.0, 255.0) as u8;
            buf[idx + 2] = (r * outer_cov).round().clamp(0.0, 255.0) as u8;
            buf[idx + 3] = (outer_cov * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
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
    button: OrbButton,
) {
    if alpha <= 0.02 {
        return;
    }
    let x0 = (cx - r - 2.0).floor().max(0.0) as i32;
    let y0 = (cy - r - 2.0).floor().max(0.0) as i32;
    let x1 = (cx + r + 2.0).ceil().min((w - 1) as f32) as i32;
    let y1 = (cy + r + 2.0).ceil().min((h - 1) as f32) as i32;

    let inner_r = (r - 1.0).max(1.0);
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
            let g_cov = if button == OrbButton::Minimize {
                let d = dist_to_segment(fx, fy, cx - r*0.40, cy, cx + r*0.40, cy);
                (x_stroke + 0.55 - d).clamp(0.0, 1.0)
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
/// its smooth border, the microphone button, and the concentric circular `↑` / `■` button.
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
    mic_hovered: bool,
    is_recording: bool,
    is_transcribing: bool,
) {
    let wi = w as usize;
    let hi = h as usize;
    if buf.len() < wi * hi * 4 || wi == 0 || hi == 0 {
        return;
    }
    let s = scale.max(0.8);
    let (ex, ey, ew, eh) = edit_rect(w as i32, h as i32, scale);
    let gray = f32::from(input_gray(dark_mode));
    let (bg_r, bg_g, bg_b) = (gray, gray, gray);
    let (bd_r, bd_g, bd_b) = if active {
        if dark_mode { (145.0, 145.0, 145.0) } else { (96.0, 96.0, 96.0) }
    } else if dark_mode {
        (58.0, 58.0, 58.0)
    } else {
        (212.0, 212.0, 212.0)
    };
    let (btn_r_col, btn_g_col, btn_b_col, glyph_r, glyph_g, glyph_b) = if is_stop {
        if btn_hovered {
            (239.0, 83.0, 80.0, 255.0, 255.0, 255.0)
        } else {
            (220.0, 68.0, 68.0, 255.0, 255.0, 255.0)
        }
    } else if has_text || btn_hovered {
        if dark_mode {
            if btn_hovered {
                (255.0, 255.0, 255.0, 18.0, 18.0, 18.0)
            } else {
                (242.0, 242.0, 242.0, 18.0, 18.0, 18.0)
            }
        } else if btn_hovered {
            (38.0, 38.0, 38.0, 255.0, 255.0, 255.0)
        } else {
            (20.0, 20.0, 20.0, 255.0, 255.0, 255.0)
        }
    } else if dark_mode {
        (38.0, 38.0, 38.0, 188.0, 188.0, 188.0)
    } else {
        (234.0, 234.0, 234.0, 72.0, 72.0, 72.0)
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
    let (mcx, mcy, mr) = mic_btn_circle(w as i32, h as i32, scale);

    let (mic_bg_r, mic_bg_g, mic_bg_b, mic_bg_a, mic_gl_r, mic_gl_g, mic_gl_b) = if is_recording {
        (220.0f32, 68.0f32, 68.0f32, 1.0f32, 255.0f32, 255.0f32, 255.0f32)
    } else if is_transcribing {
        if dark_mode { (242.0, 242.0, 242.0, 1.0, 18.0, 18.0, 18.0) } else { (20.0, 20.0, 20.0, 1.0, 255.0, 255.0, 255.0) }
    } else if mic_hovered {
        if dark_mode { (46.0, 46.0, 46.0, 1.0, 244.0, 244.0, 244.0) } else { (228.0, 228.0, 228.0, 1.0, 20.0, 20.0, 20.0) }
    } else if dark_mode {
        (38.0, 38.0, 38.0, 0.0, 165.0, 165.0, 165.0)
    } else {
        (234.0, 234.0, 234.0, 0.0, 92.0, 92.0, 92.0)
    };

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
            if (ey..ey + eh).contains(&(py as i32)) && (ex..ex + ew).contains(&(px as i32)) {
                let i = (py * wi + px) * 4;
                buf[i..i + 4].fill(0);
                continue;
            }
            let fx = px as f32 + 0.5;
            let mut r = bg_r;
            let mut g = bg_g;
            let mut b = bg_b;

            // Smooth capsule border stroke using exact capsule SDF + sub-pixel outer alpha AA
            let qx = fx.clamp(seg_x0, seg_x1);
            let cap_dist = ((fx - qx).powi(2) + (fy - cy).powi(2)).sqrt();
            let outer_cov = (cap_r - 0.5 - cap_dist).clamp(0.0, 1.0);
            if outer_cov <= 0.002 {
                let idx = (py * wi + px) * 4;
                buf[idx] = 0;
                buf[idx + 1] = 0;
                buf[idx + 2] = 0;
                buf[idx + 3] = 0;
                continue;
            }
            let ring_dist = (cap_dist - border_mid).abs() - border_w * 0.5;
            let bd_cov = (0.55 - ring_dist).clamp(0.0, 1.0);
            if bd_cov > 0.0 {
                let inv = 1.0 - bd_cov;
                r = bd_r * bd_cov + r * inv;
                g = bd_g * bd_cov + g * inv;
                b = bd_b * bd_cov + b * inv;
            }

            // Microphone circular button & vector SDF mic glyph
            let mdist = ((fx - mcx).powi(2) + (fy - mcy).powi(2)).sqrt();
            if mdist <= mr + 1.5 {
                if mic_bg_a > 0.0 {
                    let mcov = (mr + 0.5 - mdist).clamp(0.0, 1.0) * mic_bg_a;
                    if mcov > 0.0 {
                        let inv = 1.0 - mcov;
                        r = mic_bg_r * mcov + r * inv;
                        g = mic_bg_g * mcov + g * inv;
                        b = mic_bg_b * mcov + b * inv;
                    }
                }
                // Capsule head (vertical rounded pill)
                let cap_hw = mr * 0.17;
                let cap_hh = mr * 0.21;
                let head_cy = mcy - mr * 0.14;
                let hdx = (fx - mcx).abs();
                let hdy = (fy - head_cy).abs() - cap_hh;
                let head_sd = hdx.hypot(hdy.max(0.0)) + hdx.max(hdy).min(0.0) - cap_hw;
                let stroke = (0.95 * s).clamp(0.85, 1.55);
                let head_cov = if is_recording || is_transcribing {
                    (0.55 - head_sd).clamp(0.0, 1.0)
                } else {
                    (stroke * 0.55 + 0.45 - (head_sd).abs()).clamp(0.0, 1.0)
                };
                // U-cradle arc below head
                let arc_r = mr * 0.34;
                let arc_cy = head_cy + mr * 0.08;
                let ad = ((fx - mcx).powi(2) + (fy - arc_cy).powi(2)).sqrt();
                let arc_cov = if fy >= arc_cy - 0.5 {
                    (stroke * 0.55 + 0.45 - (ad - arc_r).abs()).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                // Vertical stand + horizontal base
                let stem_top = arc_cy + arc_r;
                let base_y = mcy + mr * 0.44;
                let d_stem = dist_to_segment(fx, fy, mcx, stem_top, mcx, base_y);
                let d_base = dist_to_segment(fx, fy, mcx - mr * 0.22, base_y, mcx + mr * 0.22, base_y);
                let stand_cov = (stroke * 0.55 + 0.45 - d_stem.min(d_base)).clamp(0.0, 1.0);
                let g_cov = head_cov.max(arc_cov).max(stand_cov);
                if g_cov > 0.0 {
                    let inv = 1.0 - g_cov;
                    r = mic_gl_r * g_cov + r * inv;
                    g = mic_gl_g * g_cov + g * inv;
                    b = mic_gl_b * g_cov + b * inv;
                }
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

            // Premultiplied BGRA for silky smooth UpdateLayeredWindow(ULW_ALPHA) compositing
            let idx = (py * wi + px) * 4;
            buf[idx] = (b * outer_cov).round().clamp(0.0, 255.0) as u8;
            buf[idx + 1] = (g * outer_cov).round().clamp(0.0, 255.0) as u8;
            buf[idx + 2] = (r * outer_cov).round().clamp(0.0, 255.0) as u8;
            buf[idx + 3] = (outer_cov * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Pure software premultiplied-BGRA renderer for the 64-dot 3D Fibonacci sphere centered in
/// `(stage_w, stage_h)` plus hover-only minimize and close controls.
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
        OrbState::Think => 0.68,
        OrbState::Authorizing|OrbState::Done=>0.,
        OrbState::Paused => 0.,
        OrbState::Setup => 0.0,
        OrbState::Nap => 0.34,
        OrbState::Stopped => 0.14,
    };
    let ay = sim_t * speed;
    let setup = state == OrbState::Setup;
    let ax = if setup { 0.38 } else { 0.38 + (sim_t * 0.35).sin() * 0.14 };
    let (sin_y, cos_y) = ay.sin_cos();
    let (sin_x, cos_x) = ax.sin_cos();
    let contract = match state {
        OrbState::Think => 0.87 + 0.07 * (sim_t * 4.2).sin(),
        OrbState::Authorizing => 0.93 + 0.07 * (sim_t * 2.6).sin(),
        _ => 1.0,
    } * if setup { 1.0 } else { poke_gain };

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
        OrbState::Done => (102.,204.,164.),
        OrbState::Paused|OrbState::Authorizing => (251.0f32, 191.0f32, 36.0f32),
        OrbState::Think => (77.0, 163.0, 255.0),
        OrbState::Nap | OrbState::Setup => {
            if dark_mode { (242.0, 246.0, 255.0) } else { (31.0, 37.0, 51.0) }
        }
    };
    let (rr, rg, rb) = if dark_mode {
        (10.0f32, 14.0f32, 22.0f32)
    } else {
        (255.0f32, 255.0f32, 255.0f32)
    };

    let dot_scale = (orb_size as f32 / 80.0).max(0.8);
    // Modulate the entire stationary constellation together, preserving depth and hit area.
    let brightness = if setup {
        0.70 + 0.30 * (sim_t * std::f32::consts::FRAC_PI_2).sin()
    } else { 1.0 };
    if setup {
        dots.retain(|(x, y, _)| (x - cx).hypot(y - cy) >= 9.0 * dot_scale);
        dots.push((cx, cy, 1.0));
    }
    for (dx, dy, dz) in dots {
        let centre = setup && dx == cx && dy == cy;
        let depth = (dz + 1.0) * 0.5;
        let dot_r = if centre { 4.0 } else { 1.2 + 2.0 * depth } * dot_scale;
        let rim_r = dot_r + 1.15 * dot_scale;
        let alpha_scale = brightness * (0.28 + 0.72 * depth.powf(1.2)).clamp(0.0, 1.0);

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
        let neutral = if dark_mode {
            ((36.0, 44.0, 58.0), (96.0, 112.0, 138.0), (226.0, 232.0, 240.0))
        } else {
            ((245.0, 248.0, 253.0), (176.0, 189.0, 210.0), (51.0, 65.0, 85.0))
        };
        let (mx,my,mr) = orb_minimize_button(stage_w,stage_h,orb_size,scale);
        let (bg,border,glyph)=neutral;
        let (fill,ink)=if close_btn.minimize_hovered {(glyph,bg)} else {(bg,glyph)};
        draw_side_button(buf,w,h,mx,my,mr,close_btn.alpha,fill,border,ink,OrbButton::Minimize);
        let (fill,rim,ink)=if close_btn.hovered {
            ((220.0, 68.0, 68.0), (255.0, 148.0, 148.0), (255.0, 255.0, 255.0))
        } else { neutral };
        draw_side_button(buf,w,h,kx,ky,kr,close_btn.alpha,fill,rim,ink,OrbButton::Close);
    }
}


#[derive(Clone, Copy, PartialEq, Debug)]
struct HudDisplay {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    dpi: u32,
}

impl HudDisplay {
    fn scale(self) -> f32 {
        self.dpi.max(96) as f32 / 96.0
    }
    fn clamp(self, x: i32, y: i32, w: i32, h: i32, margin: i32) -> (i32, i32) {
        let left = self.left + margin;
        let top = self.top + margin;
        (
            x.clamp(left, (self.right - w - margin).max(left)),
            y.clamp(top, (self.bottom - h - margin).max(top)),
        )
    }
}

fn dimensions(scale: f32) -> (u32, u32, u32, i32, i32) {
    let orb = (84.0 * scale).round().clamp(72.0, 160.0) as u32;
    let side = (22.0 * scale).round() as u32;
    let top = (8.0 * scale).round() as u32;
    let w = (350.0 * scale).round() as i32;
    let h = ((42.0 * scale).round() as i32 + 1) & !1;
    (orb, orb + 2 * side, orb + top, w, h)
}

#[cfg(windows)]
fn nearest_display(x: i32, y: i32, fallback: HudDisplay) -> HudDisplay {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut data: MONITORINFO = std::mem::zeroed();
        data.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if monitor.is_null() || GetMonitorInfoW(monitor, &mut data) == 0 {
            return fallback;
        }
        let mut dpi = 0;
        let mut dy = 0;
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy) < 0 || dpi == 0 {
            dpi = fallback.dpi;
        }
        let w = data.rcWork;
        HudDisplay {
            left: w.left,
            top: w.top,
            right: w.right,
            bottom: w.bottom,
            dpi,
        }
    }
}

#[test]
fn hud_negative_monitor_coordinates_and_dpi_changes() {
    let left = HudDisplay {
        left: -1920,
        top: -100,
        right: 0,
        bottom: 940,
        dpi: 96,
    };
    let primary = HudDisplay {
        left: 0,
        top: 0,
        right: 2560,
        bottom: 1400,
        dpi: 144,
    };
    for (d, expected) in [(left, (350, 42)), (primary, (525, 64))] {
        let (_, _, _, w, h) = dimensions(d.scale());
        assert_eq!((w, h), expected);
        let (x, y) = d.clamp(-5000, 5000, w, h, 12);
        assert_eq!((x, y), (d.left + 12, d.bottom - h - 12));
        let (ex, ey, ew, eh) = edit_rect(w, h, d.scale());
        assert!(x + ex >= d.left && x + ex + ew <= d.right && y + ey + eh <= d.bottom);
    }
}

/// The input, reply and context menu share a typeface and DPI convention.
/// Negative GDI heights request character height, excluding internal leading.
#[cfg(windows)]
pub(crate) unsafe fn hud_font(px: f32, scale: f32, weight: i32) -> windows_sys::Win32::Graphics::Gdi::HFONT {
    use windows_sys::Win32::Graphics::Gdi::{CreateFontW, CLEARTYPE_QUALITY};
    let face: Vec<u16> = "Microsoft YaHei UI".encode_utf16().chain([0]).collect();
    CreateFontW(
        -((px * scale).round() as i32), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0,
        CLEARTYPE_QUALITY as u32, 0, face.as_ptr(),
    )
}

// LR_SHARED gives the window classes and WM_SETICON process-lifetime handles.
#[cfg(windows)]
pub(crate) fn window_icon() -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
    app_icon(32)
}

#[cfg(windows)]
pub(crate) fn app_icon(px: i32) -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let h = LoadImageW(GetModuleHandleW(std::ptr::null()), 1usize as _, IMAGE_ICON, px, px, LR_SHARED);
        if h.is_null() { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) } else { h }
    }
}

// The stable install and the dist copy can otherwise both own a settings
// window and compete for global hotkeys. Windows releases this handle on exit.
#[cfg(windows)]
fn acquire_hud(root: &std::path::Path) -> std::io::Result<Option<std::fs::File>> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;
    std::fs::create_dir_all(root)?;
    match std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(root.join("hud.lock"))
    {
        Ok(file) => Ok(Some(file)),
        Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => Ok(None),
        Err(e) => Err(e),
    }
}

// Reopening the same profile only signals its HUD. No task, command line or
// credential data crosses processes. An auto-reset event coalesces double clicks.
#[cfg(windows)]
struct ReopenHud(std::os::windows::io::OwnedHandle);

#[cfg(windows)]
impl ReopenHud {
    fn for_profile(root: &std::path::Path) -> Option<Self> {
        use std::hash::{Hash, Hasher};
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::System::Threading::CreateEventW;
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        root.canonicalize().ok()?.hash(&mut hash);
        let name: Vec<u16> = format!(r"Local\BobPilot.Reopen.{:016x}", hash.finish())
            .encode_utf16().chain([0]).collect();
        unsafe {
            let handle = CreateEventW(std::ptr::null(), 0, 0, name.as_ptr());
            (!handle.is_null()).then(|| Self(std::os::windows::io::OwnedHandle::from_raw_handle(handle)))
        }
    }

    fn signal(&self) {
        use std::os::windows::io::AsRawHandle;
        unsafe { windows_sys::Win32::System::Threading::SetEvent(self.0.as_raw_handle()); }
    }

    fn take(&self) -> bool {
        use std::os::windows::io::AsRawHandle;
        unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(self.0.as_raw_handle(), 0)
            == windows_sys::Win32::Foundation::WAIT_OBJECT_0 }
    }
}

#[cfg(all(test, windows))]
#[test]
fn relaunch_wakes_only_the_matching_profile_once() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let first = ReopenHud::for_profile(a.path()).unwrap();
    let other = ReopenHud::for_profile(b.path()).unwrap();
    let second = ReopenHud::for_profile(&a.path().join(".")).unwrap();
    assert!(!first.take());
    second.signal();
    second.signal();
    drop(second);
    assert!(!other.take());
    assert!(first.take());
    assert!(!first.take());
}

#[cfg(all(test, windows))]
#[test]
fn one_hud_per_state_directory_with_clean_reopen() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let lock = acquire_hud(a.path()).unwrap().unwrap();
    assert!(acquire_hud(a.path()).unwrap().is_none());
    assert!(acquire_hud(b.path()).unwrap().is_some());
    drop(lock);
    assert!(acquire_hud(a.path()).unwrap().is_some());
}

#[cfg(windows)]
pub fn run_hud(state_root: std::path::PathBuf, smoke_exit_ms: Option<u64>) -> Result<(), String> {
    let mut reopen = None;
    let _instance = if smoke_exit_ms.is_none() {
        match acquire_hud(&state_root).map_err(|e| format!("HUD instance lock: {e}"))? {
            Some(lock) => {
                reopen = ReopenHud::for_profile(&state_root);
                Some(lock)
            }
            None => {
                if let Some(event) = ReopenHud::for_profile(&state_root) { event.signal(); }
                return Ok(());
            }
        }
    } else {
        None
    };
    use crate::brain::{run_agent_turn_with_handoff, AgentReply, WinHttpTransport};
    use crate::safety::KillSwitch;
    use crate::settings_panel::{
        close_panel, is_panel_open, open_or_toggle_panel, PanelCommand, PanelOpenSnapshot,
        WM_PANEL_CMD,
    };
    use crate::state::{
        ensure_default_agents_md, load_prefs, read_budget_status,
        save_prefs_patch,
    };
    use crate::win32_desktop::{
        ensure_dpi_aware, get_screen_metrics, launch_clean_edge, stage_draft_to_clipboard,
    };
    use serde_json::{json, Map};
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, CreateCompatibleDC, CreateDIBSection, CreatePen,
        CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint,
        GetDC, IntersectClipRect, InvalidateRect, ReleaseDC, RestoreDC, RoundRect,
        SaveDC, SelectObject, SetBkColor, SetBkMode, SetTextColor, UpdateWindow,
        AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
        DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
        DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, HBRUSH, HDC, HFONT, PAINTSTRUCT,
        PS_SOLID, TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetFocus, RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, UnregisterHotKey, MOD_ALT,
        MOD_NOREPEAT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect,
        GetCursorPos, GetMessageW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
        IsWindowVisible, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW,
        SendMessageW, SetCursor, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer,
        GetWindowLongPtrW, GWL_EXSTYLE, IsIconic, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
        TranslateMessage, UpdateLayeredWindow, EN_CHANGE, ES_AUTOHSCROLL, GWLP_WNDPROC,
        HWND_TOPMOST, IDC_ARROW, IDC_HAND, LWA_ALPHA, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, ULW_ALPHA, SW_SHOWMINNOACTIVE, WS_EX_APPWINDOW, WM_APP, WM_SIZE, SIZE_RESTORED,
        WM_CHAR, WM_COMMAND, WM_CTLCOLOREDIT, WM_DESTROY, WM_ERASEBKGND, WM_HOTKEY, WM_KEYDOWN,
        WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
        WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SETFOCUS, WM_SETFONT, WM_TIMER, WNDCLASSW,
        WS_CHILD, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };

    use crate::hitl::LoginChoice;
    const TIMER_ANIM: usize = 1;
    const TIMER_SYNC: usize = 2;
    const TIMER_SMOKE: usize = 3;
    const HOTKEY_TOGGLE: i32 = 1;

    unsafe fn release_shortcuts(hwnd: HWND) {
        for id in 1..=6 { UnregisterHotKey(hwnd, id); }
    }
    unsafe fn set_shortcuts(hwnd: HWND,p:&crate::state::HudPrefs,root:&std::path::Path)->u8 {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_SHIFT,MOD_CONTROL};
        let mut active=0u8;
        let mut conflicts=0;
        if !p.mouse_only {
            let alt=MOD_ALT|MOD_NOREPEAT;
            let mut register=|id:i32,mods,key| {
                if RegisterHotKey(hwnd,id,mods,key)!=0 { active|=1u8<<id; }
                else {conflicts+=1;}
            };
            register(HOTKEY_TOGGLE,alt,0x20);
            register(2,alt|MOD_CONTROL,0x20);
            if let Some(key)=p.ask_key.bytes().next(){
                register(3,alt,key as u32);
                register(4,alt|MOD_SHIFT,key as u32);
                register(6,alt|MOD_CONTROL,key as u32);
            }
            if let Some(key)=p.push_key.bytes().next(){
                if p.push_key!=p.ask_key {register(5,alt|MOD_CONTROL,key as u32);}
                else {conflicts+=1;}
            }
        }
        crate::state::AuditLogger::new(root).record("hud_shortcuts",
            json!({"mouse_only":p.mouse_only,"registered":active.count_ones(),"conflicts":conflicts}));
        active
    }
    const WM_HUD_RESTORE: u32 = WM_APP + 72;
    const WM_HANDOFF: u32 = WM_APP + 63;
    const WM_HUD_EVENT: u32 = WM_APP + 10;

    const ID_EDIT_INPUT: isize = 1001;

    enum HudUiEvent {
        LocalNotice(String),
        HistoryView(String),
        Browse(String),
        PointReady { token: Arc<AtomicBool>, result: Result<crate::guidance::Question, &'static str> },
        Trace { seq: u64, step: debug_history::Step },
        Progress { seq: u64, text: String },
        Finished { seq: u64, reply: AgentReply, exchange: crate::recall::Exchange },
        VoiceLevel { session: Arc<AtomicBool>, level: u8, heard: bool },
        VoiceTranscribing { session: Arc<AtomicBool> },
        VoicePartial { session: Arc<AtomicBool>, text: String },
        VoiceTranscript { session: Arc<AtomicBool>, text: String },
        VoiceError { session: Arc<AtomicBool>, message: String },
    }

    struct RecentReply {
        text: String,
        finished_at: Instant,
        ok: bool,
    }

    struct HudState {
        reopen: Option<ReopenHud>,
        standalone: bool,
        needs_setup: bool,
        config_stamp: Option<std::time::SystemTime>,
        state_root: std::path::PathBuf,
        ks: KillSwitch,
        scale: f32,
        display: HudDisplay,
        orb_hwnd: HWND,
        input_hwnd: HWND,
        edit_host_hwnd: HWND,
        edit_hwnd: HWND,
        reply_hwnd: HWND,
        orb_size: u32,
        stage_w: u32,
        stage_h: u32,
        input_w: i32,
        input_h: i32,
        edit_left: i32,
        edit_top: i32,
        edit_w: i32,
        edit_h: i32,
        reply_w: i32,
        reply_h: i32,
        reply_content_h: i32,
        reply_scroll_y: i32,
        orb_x: i32,
        orb_y: i32,
        dragging: bool,
        drag_moved: bool,
        drag_down_pt: POINT,
        drag_win_pt: POINT,
        pressed_button: Option<OrbButton>,
        close_btn_alpha: f32,
        hovered_button: Option<OrbButton>,
        input_active: bool,
        send_hovered: bool,
        mic_hovered: bool,
        lang: String,
        voice_level: u8,
        voice_heard: bool,
        voice_preview: String,
        voice_press: Option<(Option<u8>,Instant,Arc<AtomicBool>)>,
        voice_point: bool,
        voice_hold_task: bool,
        voice_was_working: bool,
        voice_shortcut: bool,
        deferred_question: Option<String>,
        push_key: Option<u8>,
        mouse_only:bool,
        active_keys:u8,
        point_key: Option<u8>,
        is_recording: bool,
        is_transcribing: bool,
        voice_stop_flag: Option<Arc<AtomicBool>>,
        voice_cancel_flag: Option<Arc<AtomicBool>>,
        reply_chrome_alpha: f32,
        quota_hovered: bool,
        copy_hovered: bool,
        reply_close_hovered: bool,
        copied_until: Option<Instant>,
        reply_shown_at: Option<Instant>,
        reply_auto_hide_secs: u64,
        reply_fade_alpha: f32,
        last_model: String,
        quota_spend_usd: f64,
        quota_cap_usd: f64,
        menu_open: bool,
        poke_at: Option<Instant>,
        last_sim_t: f32,
        last_frame: Instant,
        anim_period_ms: u32,
        dark_mode: bool,
        minimized: bool,
        pin_input: bool,
        input_visible: bool,
        input_idle_since: Option<Instant>,
        input_fade_alpha: f32,
        reply_visible: bool,
        is_working: bool,
        request_seq: u64,
        cancel_flag: Option<Arc<AtomicBool>>,
        steer_queue: Arc<Mutex<VecDeque<String>>>,
        working_text: String,
        last_reply_text: String,
        // Only a task result can be recalled on hover. Menus, notices and history
        // reuse the reply window but never replace this session-only copy.
        last_result: Option<RecentReply>,
        orb_hovered: bool,
        #[cfg(test)]
        test_pointer: Option<POINT>,
        debug_history: debug_history::History,
        history_view: bool,
        card: Option<history_card::Card>,
        font_question: HFONT,
        current_prompt: String,
        selecting: Option<Arc<AtomicBool>>,
        pending_question: Option<crate::guidance::Question>,
        answering: bool,
        session: Arc<crate::hitl::Session>,
        login_press: Option<(u64, LoginChoice, usize)>,
        paused_task_prompt: Option<String>,
        checkpoint: Option<crate::checkpoint::Checkpoint>,
        is_stopped: bool,
        event_queue: Arc<Mutex<VecDeque<HudUiEvent>>>,
        panel_cmd_queue: Arc<Mutex<VecDeque<PanelCommand>>>,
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
        edit_host_hwnd: HWND,
        reply_hwnd: HWND,
        orb_x: i32,
        orb_y: i32,
        stage_w: i32,
        stage_h: i32,
        in_x: i32,
        in_y: i32,
        input_w: i32,
        input_h: i32,
        eh_x: i32,
        eh_y: i32,
        edit_w: i32,
        edit_h: i32,
        rp_x: i32,
        rp_y: i32,
        reply_w: i32,
        reply_h: i32,
    }


    // Re-query the work area at the pointer while dragging, and at the orb
    // when the monitor configuration changes. Never assume a zero origin.
    unsafe fn place_orb(drag: Option<POINT>) {
        let update = HUD_STATE.with(|cell| {
            let mut b = cell.try_borrow_mut().ok()?;
            let st = b.as_mut()?;
            let (px, py, x, y) = if let Some(cur) = drag {
                if !st.dragging {
                    return None;
                }
                let dx = cur.x - st.drag_down_pt.x;
                let dy = cur.y - st.drag_down_pt.y;
                st.drag_moved |= dx.abs() + dy.abs() > 4;
                if !st.drag_moved {
                    return None;
                }
                (cur.x, cur.y, st.drag_win_pt.x + dx, st.drag_win_pt.y + dy)
            } else {
                if st.dragging {
                    return None;
                }
                (
                    st.orb_x + st.stage_w as i32 / 2,
                    st.orb_y + st.stage_h as i32 / 2,
                    st.orb_x,
                    st.orb_y,
                )
            };
            let area = nearest_display(px, py, st.display);
            if drag.is_none() && st.display == area {
                return None;
            }
            let scale = area.scale();
            let mut fonts = None;
            if st.scale != scale {
                let ui = hud_font(15.0, scale, 400);
                let small = hud_font(12.0, scale, 400);
                if ui.is_null() || small.is_null() {
                    if !ui.is_null() {
                        DeleteObject(ui);
                    }
                    if !small.is_null() {
                        DeleteObject(small);
                    }
                    return None;
                }
                fonts = Some((st.font_ui, st.font_small, ui, st.edit_hwnd));
                DeleteObject(st.font_question);
                st.font_question = hud_font(16., scale, 600);
                st.font_ui = ui;
                st.font_small = small;
                st.scale = scale;
                (st.orb_size, st.stage_w, st.stage_h, st.input_w, st.input_h) = dimensions(scale);
                st.pixel_buf
                    .resize((st.stage_w * st.stage_h * 4) as usize, 0);
                (st.edit_left, st.edit_top, st.edit_w, st.edit_h) =
                    edit_rect(st.input_w, st.input_h, scale);
                st.reply_w = st.input_w;
                (st.reply_content_h, st.reply_h) =
                    measure_reply_metrics(st.reply_hwnd, ui, &st.last_reply_text, st.reply_w, scale);
                st.reply_h += login_footer(st);
                measure_card(st);
                st.reply_scroll_y = 0;
            }
            st.display = area;
            (st.orb_x, st.orb_y) = area.clamp(
                x,
                y,
                st.stage_w as i32,
                st.stage_h as i32 + st.input_h + (6.0 * scale).round() as i32,
                0,
            );
            Some((compute_layout(st), fonts))
        });
        if let Some((layout, fonts)) = update {
            apply_layout(layout);
            if let Some((old_ui, old_small, ui, edit)) = fonts {
                SetWindowPos(
                    edit,
                    std::ptr::null_mut(),
                    0,
                    0,
                    layout.edit_w,
                    layout.edit_h,
                    SWP_NOACTIVATE,
                );
                SendMessageW(edit, WM_SETFONT, ui as usize, 1);
                DeleteObject(old_ui);
                DeleteObject(old_small);
                InvalidateRect(layout.reply_hwnd, std::ptr::null(), 1);
                HUD_STATE.with(|cell| {
                    let Ok(mut state) = cell.try_borrow_mut() else {
                        return;
                    };
                    if let Some(st) = state.as_mut() {
                        paint_orb(st);
                        paint_input_pill_layered(st);
                        paint_reply_card_layered(st);
                    }
                });
            }
        }
    }

    fn compute_layout(st: &HudState) -> LayoutSnapshot {
        let gap = (6.0 * st.scale).round() as i32;
        let orb_cx = st.orb_x + (st.stage_w as i32) / 2;
        let (in_x,in_y) = st.display.clamp(orb_cx-st.input_w/2, st.orb_y+st.stage_h as i32+gap, st.input_w,st.input_h,12);
        let below = in_y + st.input_h + gap;
        let reply_y = if below + st.reply_h <= st.display.bottom - 12 {below} else {st.orb_y - st.reply_h - gap};
        let (rp_x,rp_y)=st.display.clamp(orb_cx-st.reply_w/2,reply_y,st.reply_w,st.reply_h,12);
        LayoutSnapshot {
            orb_hwnd: st.orb_hwnd,
            input_hwnd: st.input_hwnd,
            edit_host_hwnd: st.edit_host_hwnd,
            reply_hwnd: st.reply_hwnd,
            orb_x: st.orb_x,
            orb_y: st.orb_y,
            stage_w: st.stage_w as i32,
            stage_h: st.stage_h as i32,
            in_x,
            in_y,
            input_w: st.input_w,
            input_h: st.input_h,
            eh_x: in_x + st.edit_left,
            eh_y: in_y + st.edit_top,
            edit_w: st.edit_w,
            edit_h: st.edit_h,
            rp_x,
            rp_y,
            reply_w: st.reply_w,
            reply_h: st.reply_h,
        }
    }

    unsafe fn apply_layout(s: LayoutSnapshot) {
        if minimized() {return;}
        SetWindowPos(s.orb_hwnd, HWND_TOPMOST, s.orb_x, s.orb_y, s.stage_w, s.stage_h, SWP_NOACTIVATE);
        SetWindowPos(s.input_hwnd, HWND_TOPMOST, s.in_x, s.in_y, s.input_w, s.input_h, SWP_NOACTIVATE);
        SetWindowPos(s.edit_host_hwnd, HWND_TOPMOST, s.eh_x, s.eh_y, s.edit_w, s.edit_h, SWP_NOACTIVATE);
        SetWindowPos(s.reply_hwnd, HWND_TOPMOST, s.rp_x, s.rp_y, s.reply_w, s.reply_h, SWP_NOACTIVATE);
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    #[inline]
    fn pt_in_circle(px: f32, py: f32, c: (f32, f32, f32)) -> bool {
        let dx = px - c.0;
        let dy = py - c.1;
        dx * dx + dy * dy <= (c.2 + 2.0).powi(2)
    }

    // Rounded corners are rendered via SDF premultiplied alpha inside `UpdateLayeredWindow(ULW_ALPHA)`.

    /// Native Win11 GPU-antialiased rounded corners (no 1-bit SetWindowRgn stair-stepping!).
    unsafe fn apply_window_regions(_st: &HudState) {}

    fn orb_button(st:&HudState, x:f32, y:f32) -> Option<OrbButton> {
        if st.close_btn_alpha <= 0.15 { return None; }
        let hit=|geometry| pt_in_circle(x,y,geometry);
        if hit(orb_minimize_button(st.stage_w, st.stage_h, st.orb_size, st.scale)) {
            Some(OrbButton::Minimize)
        } else if hit(orb_close_button(st.stage_w, st.stage_h, st.orb_size, st.scale)) {
            Some(OrbButton::Close)
        } else { None }
    }

    fn minimized() -> bool {
        HUD_STATE.with(|c| c.try_borrow().ok().is_some_and(|b| b.as_ref().is_some_and(|s| s.minimized)))
    }

    // Only the orb becomes a taskbar window. Hide it before changing its shell
    // style. Keep the edit HWND and agent session alive throughout the transition.
    unsafe fn minimize_hud() {
        let Some(s) = HUD_STATE.with(|c| {
            let mut b=c.try_borrow_mut().ok()?;
            let st=b.as_mut()?;
            if st.minimized {return None}
            st.minimized=true;
            st.dragging=false;
            st.pressed_button=None;
            st.hovered_button=None;
            st.close_btn_alpha=0.;
            cancel_voice(st);
            discard_selection(st);
            Some(compute_layout(st))
        }) else {return};
        close_panel();
        crate::guidance::dismiss();
        for h in [s.reply_hwnd,s.edit_host_hwnd,s.input_hwnd,s.orb_hwnd] {
            ShowWindow(h,SW_HIDE);
        }
        let ex=GetWindowLongPtrW(s.orb_hwnd,GWL_EXSTYLE) as u32;
        SetWindowLongPtrW(s.orb_hwnd,GWL_EXSTYLE,((ex & !WS_EX_TOOLWINDOW) | WS_EX_APPWINDOW) as isize);
        ShowWindow(s.orb_hwnd,SW_SHOWMINNOACTIVE);
        let actual=GetWindowLongPtrW(s.orb_hwnd,GWL_EXSTYLE) as u32;
        // Never strand mouse-only users without a visible recovery path.
        if IsIconic(s.orb_hwnd)==0 || IsWindowVisible(s.orb_hwnd)==0
            || actual & (WS_EX_TOOLWINDOW | WS_EX_APPWINDOW) != WS_EX_APPWINDOW {
            restore_hud();
        }
    }

    unsafe fn restore_hud() {
        let Some((s,input,reply,edit))=HUD_STATE.with(|c|{
            let mut b=c.try_borrow_mut().ok()?;
            let st=b.as_mut()?;
            if !st.minimized {return None}
            st.minimized=false;
            st.input_visible |= st.pin_input || st.is_working || st.reply_visible
                || GetWindowTextLengthW(st.edit_hwnd)>0;
            st.input_idle_since=None;
            st.input_fade_alpha=f32::from(INPUT_IDLE_ALPHA);
            if st.reply_visible {
                st.reply_shown_at=Some(Instant::now());
                st.reply_fade_alpha=236.;
            }
            Some((compute_layout(st),st.input_visible,st.reply_visible,st.edit_hwnd))
        }) else {return};
        ShowWindow(s.orb_hwnd,SW_HIDE);
        let ex=GetWindowLongPtrW(s.orb_hwnd,GWL_EXSTYLE) as u32;
        SetWindowLongPtrW(s.orb_hwnd,GWL_EXSTYLE,((ex & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW) as isize);
        ShowWindow(s.orb_hwnd,SW_SHOWNOACTIVATE);
        apply_layout(s);
        HUD_STATE.with(|c| {
            if let Ok(mut b)=c.try_borrow_mut() {
                if let Some(st)=b.as_mut() {
                    paint_orb(st);
                    if input {paint_input_pill_layered(st);}
                }
            }
        });
        if input {
            SetLayeredWindowAttributes(s.edit_host_hwnd,0,INPUT_IDLE_ALPHA,LWA_ALPHA);
            ShowWindow(s.input_hwnd,SW_SHOWNOACTIVATE);
            ShowWindow(s.edit_host_hwnd,SW_SHOWNOACTIVATE);
            InvalidateRect(edit,std::ptr::null(),1);
        }
        if reply {
            paint_reply_card_now();
            ShowWindow(s.reply_hwnd,SW_SHOWNOACTIVATE);
        }
    }

    // A click or hotkey may reopen the capsule halfway through a fade.
    // Commit both surfaces before revealing either window.
    thread_local! {
        static BEFORE_EDIT: RefCell<Option<(isize,crate::win32_desktop::WindowInfo)>> = const {RefCell::new(None)};
    }
    unsafe fn show_focused_input(pill: HWND, host: HWND, edit: HWND) {
        if let Some(w) = crate::win32_desktop::get_window_info(None) {
            if w.pid != std::process::id() {
                BEFORE_EDIT.with(|slot| slot.replace(Some((host as isize,w))));
            }
        }
        HUD_STATE.with(|cell| {
            let Ok(mut state) = cell.try_borrow_mut() else {
                return;
            };
            if let Some(st) = state.as_mut() {
                st.input_visible = true;
                st.input_idle_since = None;
                st.input_active = true;
                st.input_fade_alpha = f32::from(INPUT_ACTIVE_ALPHA);
            }
        });
        SetLayeredWindowAttributes(host, 0, INPUT_ACTIVE_ALPHA, LWA_ALPHA);
        HUD_STATE.with(|cell| {
            if let Some(st) = cell.try_borrow().ok().as_deref().and_then(Option::as_ref) {
                paint_input_pill_layered(st);
            }
        });
        ShowWindow(pill, SW_SHOWNOACTIVATE);
        ShowWindow(host, SW_SHOW);
        SetForegroundWindow(host);
        SetFocus(edit);
    }

    unsafe fn refresh_theme_brushes(st: &mut HudState) {
        if !st.bg_brush.is_null() {
            DeleteObject(st.bg_brush);
        }
        if !st.card_brush.is_null() {
            DeleteObject(st.card_brush);
        }
        let gray = input_gray(st.dark_mode);
        let pill_bg = rgb(gray, gray, gray);
        let (card_bg, _border) = if st.dark_mode {
            (rgb(20, 20, 20), rgb(58, 58, 58))
        } else {
            (rgb(250, 250, 250), rgb(212, 212, 212))
        };
        st.bg_brush = CreateSolidBrush(pill_bg);
        st.card_brush = CreateSolidBrush(card_bg);
        paint_input_pill_layered(st);
        paint_reply_card_layered(st);
        InvalidateRect(st.edit_hwnd, std::ptr::null(), 1);
    }

    /// Paints the input capsule using `UpdateLayeredWindow(ULW_ALPHA)` for silky sub-pixel AA arcs.
    unsafe fn paint_input_pill_layered(st: &HudState) {
        let w = st.input_w.max(1) as u32;
        let h = st.input_h.max(1) as u32;
        let edit_empty = GetWindowTextLengthW(st.edit_hwnd) == 0;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        render_input_pill(
            &mut buf,
            w,
            h,
            st.scale,
            st.dark_mode,
            st.input_active,
            st.is_working && edit_empty,
            !edit_empty,
            st.send_hovered,
            st.mic_hovered,
            st.is_recording,
            st.is_transcribing,
        );
        let snap = compute_layout(st);
        let screen_dc = GetDC(std::ptr::null_mut());
        if screen_dc.is_null() {
            return;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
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
        let hbm = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if !hbm.is_null() && !bits.is_null() {
            let old = SelectObject(mem_dc, hbm);
            std::ptr::copy_nonoverlapping(buf.as_ptr(), bits as *mut u8, buf.len());
            let pt_dst = POINT { x: snap.in_x, y: snap.in_y };
            let sz = SIZE { cx: w as i32, cy: h as i32 };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: st.input_fade_alpha.round().clamp(0.0, 255.0) as u8,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                st.input_hwnd,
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

    /// Paints the reply card via `UpdateLayeredWindow(ULW_ALPHA)` with SDF sub-pixel rounded corners
    /// and restores interior alpha=255 strictly inside the rounded rect after GDI DrawTextW.
    fn login_card(st: &HudState) -> Option<LoginChoice> {
        st.paused_task_prompt.as_ref()?;
        st.session.login()
    }

    // Inspecting history must not activate the login or resume buttons underneath.
    fn visible_login(st: &HudState) -> Option<LoginChoice> {
        if st.history_view { None } else { login_card(st) }
    }

    fn login_footer(st: &HudState) -> i32 {
        if visible_login(st).is_some() { (42.0 * st.scale).round() as i32 } else { 0 }
    }

    fn login_hit(st: &HudState, x: i32, y: i32) -> Option<(u64, LoginChoice, usize)> {
        if st.minimized || !st.reply_visible || st.is_working || st.is_recording || st.is_transcribing {
            return None;
        }
        let choice = visible_login(st)?;
        let index = login::rects(st.reply_w, st.reply_h, st.scale).into_iter()
            .position(|[l,t,r,b]| (l..r).contains(&x) && (t..b).contains(&y))?;
        Some((st.request_seq, choice, index))
    }

    unsafe fn choose_login(choice: LoginChoice) {
        let layout = HUD_STATE.with(|cell| {
            let mut b = cell.try_borrow_mut().ok()?;
            let st = b.as_mut()?;
            if login_card(st).is_none() || st.ks.is_triggered() || st.is_recording || st.is_transcribing
                || !st.session.choose_login(choice) { return None; }
            st.card = None;
            st.history_view = false;
            st.last_reply_text = login::message(choice, st.lang.starts_with("en")).into();
            (st.reply_content_h, st.reply_h) = measure_reply_metrics(
                st.reply_hwnd, st.font_ui, &st.last_reply_text, st.reply_w, st.scale);
            st.reply_h += login_footer(st);
            st.reply_scroll_y = 0;
            st.reply_visible = true;
            st.reply_fade_alpha = 236.;
            st.reply_shown_at = Some(Instant::now());
            Some(compute_layout(st))
        });
        if let Some(s) = layout {
            let reply = s.reply_hwnd;
            apply_layout(s);
            paint_reply_card_now();
            if !minimized() { ShowWindow(reply, SW_SHOWNOACTIVATE); }
            if choice == LoginChoice::Guest { start_turn("resume".into(), true); }
        }
    }

    unsafe fn paint_reply_card_layered(st: &HudState) {
        let w = st.reply_w.max(1) as u32;
        let h = st.reply_h.max(1) as u32;
        let s = st.scale.max(0.8);
        let pad_x = (16.0 * s).round() as i32;
        let (pad_top, pad_bot) = reply_padding(s);
        let pad_bot = pad_bot + login_footer(st) + card_inset(st);
        let view_h = (h as i32 - pad_top - pad_bot).max(16);
        let max_scroll = (st.reply_content_h - view_h).max(0);
        let show_thumb = max_scroll > 2;
        let scroll_ratio = if max_scroll > 0 {
            (st.reply_scroll_y as f32 / max_scroll as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let thumb_ratio = if st.reply_content_h > 0 {
            (view_h as f32 / st.reply_content_h as f32).clamp(0.15, 1.0)
        } else {
            1.0
        };
        let copied = st.copied_until.map(|t| Instant::now() < t).unwrap_or(false);
        let rem = quota_remaining_ratio(st.quota_spend_usd, st.quota_cap_usd);
        let pct = (rem * 100.0).round() as i32;
        let quota_detail = if st.last_model.is_empty() {
            format!("${:.2} / ${:.0} ({pct}%)", st.quota_spend_usd, st.quota_cap_usd)
        } else {
            format!("{} · ${:.2}/${:.0} ({pct}%)", st.last_model, st.quota_spend_usd, st.quota_cap_usd)
        };
        let p = ReplyCardRender {
            scale: st.scale,
            dark_mode: st.dark_mode,
            chrome_alpha: st.reply_chrome_alpha,
            quota_remaining: rem,
            quota_hovered: st.quota_hovered,
            copy_enabled: can_copy(st),
            copy_hovered: st.copy_hovered,
            copied,
            close_hovered: st.reply_close_hovered,
            show_scroll_thumb: show_thumb,
            scroll_ratio,
            thumb_ratio,
        };

        let mut buf = vec![0u8; (w * h * 4) as usize];
        render_reply_card(&mut buf, w, h, p);

        let snap = compute_layout(st);
        let screen_dc = GetDC(std::ptr::null_mut());
        if screen_dc.is_null() {
            return;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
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
        let hbm = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if !hbm.is_null() && !bits.is_null() {
            let old = SelectObject(mem_dc, hbm);
            std::ptr::copy_nonoverlapping(buf.as_ptr(), bits as *mut u8, buf.len());

            if let Some(card) = &st.card {
                card.draw(mem_dc, s, p.dark_mode, st.font_ui, st.font_small, st.font_question,
                    st.reply_scroll_y, &st.last_reply_text);
            } else {
                // Draw pure answer text clipped cleanly to viewport
                let saved = SaveDC(mem_dc);
                IntersectClipRect(mem_dc, pad_x, pad_top, w as i32 - pad_x, h as i32 - pad_bot);
                let old_font = SelectObject(mem_dc, st.font_ui);
                SetBkMode(mem_dc, TRANSPARENT as i32);
                SetTextColor(mem_dc, if p.dark_mode { rgb(238, 243, 252) } else { rgb(18, 24, 38) });
                let normalized = st.last_reply_text.replace("\r\n", "\n").replace('\n', "\r\n");
                let mut tw = wide(&normalized);
                let tl = tw.len().saturating_sub(1) as i32;
                let mut tr = RECT {
                    left: pad_x,
                    top: pad_top - st.reply_scroll_y,
                    right: w as i32 - pad_x - (4.0 * s).round() as i32,
                    bottom: h as i32 - pad_bot + st.reply_scroll_y + 4096,
                };
                DrawTextW(mem_dc, tw.as_mut_ptr(), tl, &mut tr, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
                SelectObject(mem_dc, old_font);
                RestoreDC(mem_dc, saved);

            }

            if let Some(choice) = visible_login(st) {
                let labels = login::labels(choice, st.lang.starts_with("en"));
                let fg = if p.dark_mode { rgb(238,243,252) } else { rgb(18,24,38) };
                let bg = if p.dark_mode { rgb(36,45,62) } else { rgb(236,241,249) };
                for (i, [left,top,right,bottom]) in login::rects(st.reply_w,st.reply_h,s).into_iter().enumerate() {
                    let fill = if i == 0 { fg } else { bg };
                    let brush = CreateSolidBrush(fill);
                    let pen = CreatePen(PS_SOLID as i32, 1, fill);
                    let saved = SaveDC(mem_dc);
                    SelectObject(mem_dc, brush);
                    SelectObject(mem_dc, pen);
                    SelectObject(mem_dc, st.font_ui);
                    RoundRect(mem_dc,left,top,right,bottom,bottom-top,bottom-top);
                    SetBkMode(mem_dc, TRANSPARENT as i32);
                    SetTextColor(mem_dc, if i == 0 { bg } else { fg });
                    let mut rect = RECT {left,top,right,bottom};
                    DrawTextW(mem_dc,wide(labels[i]).as_mut_ptr(),-1,&mut rect,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                    RestoreDC(mem_dc,saved);
                    DeleteObject(pen);
                    DeleteObject(brush);
                }
            }

            // Quota hover detail badge (shown ONLY while hovering the ring icon)
            if p.chrome_alpha > 0.25 && p.quota_hovered {
                let (quota_c, _, _) = reply_micro_controls(w as i32, p.scale);
                let of = SelectObject(mem_dc, st.font_small);
                let mut dw = wide(&quota_detail);
                let dl = dw.len().saturating_sub(1) as i32;
                let mut calc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                DrawTextW(mem_dc, dw.as_mut_ptr(), dl, &mut calc, DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_CALCRECT);
                let bw = (calc.right - calc.left) + (14.0 * s).round() as i32;
                let bh = (20.0 * s).round() as i32;
                let bx_r = (quota_c.0 - quota_c.2 - (7.0 * s)).round() as i32;
                let bx_l = (bx_r - bw).max((8.0 * s).round() as i32);
                let by_t = (quota_c.1 - bh as f32 / 2.0).round() as i32;
                let bg = if p.dark_mode { rgb(36, 45, 62) } else { rgb(236, 241, 249) };
                let bd = if p.dark_mode { rgb(82, 102, 134) } else { rgb(176, 189, 210) };
                let br = CreateSolidBrush(bg);
                let pn = CreatePen(PS_SOLID as i32, 1, bd);
                let op = SelectObject(mem_dc, pn);
                let ob = SelectObject(mem_dc, br);
                RoundRect(mem_dc, bx_l, by_t, bx_r, by_t + bh, 10, 10);
                SelectObject(mem_dc, ob);
                SelectObject(mem_dc, op);
                DeleteObject(br);
                DeleteObject(pn);

                SetBkMode(mem_dc, TRANSPARENT as i32);
                SetTextColor(mem_dc, if p.dark_mode { rgb(226, 232, 240) } else { rgb(30, 41, 59) });
                let mut dr = RECT { left: bx_l, top: by_t, right: bx_r, bottom: by_t + bh };
                DrawTextW(mem_dc, dw.as_mut_ptr(), dl, &mut dr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
                SelectObject(mem_dc, of);
            }

            // Restore alpha=255 strictly inside the rounded card interior (GDI DrawTextW clears alpha to 0)
            // while preserving the SDF anti-aliased rounded corners & transparent exterior untouched.
            let wf = w as f32;
            let hf = h as f32;
            let corner_r = (14.0 * s).min(wf / 2.0).min(hf / 2.0);
            let inner_hw = (wf / 2.0 - corner_r).max(0.0);
            let inner_hh = (hf / 2.0 - corner_r).max(0.0);
            let cx = wf / 2.0;
            let cy = hf / 2.0;
            let pixels = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
            let wi = w as usize;
            let hi = h as usize;
            for py in 0..hi {
                let fy = py as f32 + 0.5;
                let qy = (fy - cy).abs() - inner_hh;
                for px in 0..wi {
                    let fx = px as f32 + 0.5;
                    let qx = (fx - cx).abs() - inner_hw;
                    let sd_corner = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0);
                    if sd_corner <= corner_r - 1.5 {
                        pixels[(py * wi + px) * 4 + 3] = 255;
                    }
                }
            }

            let pt_dst = POINT { x: snap.rp_x, y: snap.rp_y };
            let sz = SIZE { cx: w as i32, cy: h as i32 };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: st.reply_fade_alpha.round().clamp(0.0, 255.0) as u8,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                st.reply_hwnd,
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

    fn can_copy(st: &HudState) -> bool {
        !st.history_view || st.card.as_ref().and_then(|c| c.entry()).is_some_and(|row| {
            st.debug_history.answer(row.seq).is_some_and(|s| !s.is_empty())
        })
    }

    fn card_inset(st: &HudState) -> i32 {
        // Body viewport starts at 34 and ends at 217, in logical pixels.
        if st.card.is_none() { return 0; }
        let (top, bottom) = reply_padding(st.scale);
        st.reply_h - top - bottom - (183. * st.scale).round() as i32
    }

    unsafe fn measure_card(st: &mut HudState) {
        let Some(card) = st.card.as_mut() else { return; };
        st.reply_h = (history_card::HEIGHT as f32 * st.scale).round() as i32;
        if let Some(row) = card.entry() {
            let measure = |font, text: &str| measure_reply_metrics(
                st.reply_hwnd, font, text, st.reply_w, st.scale).0;
            card.question_height = measure(st.font_question, &row.question);
            st.reply_content_h = card.question_height + (10. * st.scale).round() as i32
                + measure(st.font_ui, &st.last_reply_text);
        } else {
            st.reply_content_h = 0;
        }
    }

    fn open_index(st: &mut HudState, query: &str) -> String {
        st.debug_history.refresh(true);
        let card = history_card::Card::new(&st.debug_history,st.lang.starts_with("en"),query,None);
        let text = card.body(&st.debug_history);
        st.card = Some(card);
        st.login_press = None;
        text
    }

    unsafe fn navigate_card(action: history_card::Action) {
        if action == history_card::Action::Search {
            let controls = HUD_STATE.with(|c| {
                let b = c.try_borrow().ok()?;
                let st = b.as_ref()?;
                if st.is_recording || st.is_transcribing || st.pending_question.is_some() {return None;}
                Some((st.input_hwnd, st.edit_host_hwnd, st.edit_hwnd))
            });
            if let Some((pill,host,edit)) = controls {
                show_focused_input(pill,host,edit);
                // Keep any draft as the local search query. Never submit it on click.
                let mut buf = vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
                let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
                let text = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
                if !text.starts_with("/history ") {
                    let query = if text.trim() == "/history" { "" } else { &text };
                    SetWindowTextW(edit, wide(&format!("/history {query}")).as_ptr());
                }
                let end = GetWindowTextLengthW(edit);
                SendMessageW(edit, windows_sys::Win32::UI::Controls::EM_SETSEL, end as usize, end as isize);
            }
            return;
        }
        let hide = HUD_STATE.with(|cell| {
            let mut b = cell.try_borrow_mut().ok()?;
            let st = b.as_mut()?;
            if st.debug_history.refresh(true) || st.debug_history.unavailable() {
                st.card = None;
                st.last_reply_text.clear();
                st.reply_visible = false;
                return Some(st.reply_hwnd);
            }
            let card = st.card.as_mut()?;
            card.navigate(action, &st.debug_history);
            st.last_reply_text = card.body(&st.debug_history);
            st.history_view = true;
            st.reply_scroll_y = 0;
            st.copied_until = None;
            st.reply_shown_at = Some(Instant::now());
            st.reply_auto_hide_secs = 90;
            measure_card(st);
            None
        });
        if let Some(hwnd) = hide { ShowWindow(hwnd,SW_HIDE); } else { paint_reply_card_now(); }
    }

    // Edge-triggered so closing the card never fights the animation timer.
    unsafe fn recall_on_hover(st: &mut HudState, over_orb: bool) -> Option<LayoutSnapshot> {
        let entered = over_orb && !st.orb_hovered;
        st.orb_hovered = over_orb;
        if !entered || st.reply_visible || st.minimized || st.menu_open || st.dragging
            || st.is_working || st.is_recording || st.is_transcribing || st.selecting.is_some()
            || st.pending_question.is_some() || st.paused_task_prompt.is_some() || login_card(st).is_some() {
            return None;
        }
        // Recheck the vault, including a clear from settings. Startup does not
        // reconstruct a login choice, checkpoint, model context or a completion pulse.
        st.debug_history.refresh(true);
        if st.debug_history.last_seq() != st.request_seq || st.debug_history.len() == 0
            || st.debug_history.unavailable() {
            st.last_result = None;
            return None;
        }
        let body = match &st.last_result {
            Some(live) => live.text.as_str(),
            None => st.debug_history.latest_answer()?.1,
        };
        if st.last_reply_text != body || st.history_view {
            st.last_reply_text = body.to_owned();
            st.reply_scroll_y = 0;
        }
        st.card = Some(history_card::Card::new(&st.debug_history,st.lang.starts_with("en"),"",Some(st.request_seq)));
        st.history_view = false;
        st.reply_chrome_alpha = 0.;
        st.reply_fade_alpha = 236.;
        st.reply_auto_hide_secs = 5;
        st.reply_shown_at = Some(Instant::now());
        st.reply_visible = true;
        measure_card(st);
        Some(compute_layout(st))
    }

    unsafe fn paint_reply_card_now() {
        HUD_STATE.with(|cell| {
            if let Ok(b) = cell.try_borrow() {
                if let Some(st) = b.as_ref() {
                    paint_reply_card_layered(st);
                }
            }
        });
    }

    unsafe fn measure_reply_metrics(reply_hwnd: HWND, font_ui: HFONT, text: &str, reply_w: i32, scale: f32) -> (i32, i32) {
        let s = scale.max(0.8);
        let pad_x = (16.0 * s).round() as i32;
        let (pad_top, pad_bot) = reply_padding(s);
        let min_h = (52.0 * s).round() as i32;
        let max_h = (260.0 * s).round() as i32;
        let avail_w = (reply_w - pad_x * 2 - (4.0 * s).round() as i32).max(60);

        let hdc = GetDC(reply_hwnd);
        let mut content_h = (22.0 * s).round() as i32;
        if !hdc.is_null() && !text.trim().is_empty() {
            let old_font = SelectObject(hdc, font_ui);
            let normalized = text.replace("\r\n", "\n").replace('\n', "\r\n");
            let mut tw = wide(&normalized);
            let tl = tw.len().saturating_sub(1) as i32;
            let mut calc = RECT { left: 0, top: 0, right: avail_w, bottom: 0 };
            DrawTextW(hdc, tw.as_mut_ptr(), tl, &mut calc, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT);
            content_h = (calc.bottom - calc.top).max((20.0 * s).round() as i32);
            SelectObject(hdc, old_font);
            ReleaseDC(reply_hwnd, hdc);
        } else if !hdc.is_null() {
            ReleaseDC(reply_hwnd, hdc);
        }
        let card_h = (content_h + pad_top + pad_bot).clamp(min_h, max_h);
        (content_h, card_h)
    }

    unsafe fn apply_reply_region(_reply_hwnd: HWND, _reply_w: i32, _reply_h: i32, _scale: f32) {}

    // Tap the mic for endpointing, hold it or a registered key for manual release.
    unsafe fn start_voice(key: Option<u8>, point: bool) {
        let Some((root,orb,q,pill,host,edit,stop,cancel,hold))=HUD_STATE.with(|c|{
            let mut b=c.try_borrow_mut().ok()?;
            let st=b.as_mut()?;
            if st.is_recording || st.is_transcribing || st.deferred_question.is_some() || st.answering || st.ks.is_triggered()
                || GetWindowTextLengthW(st.edit_hwnd)>0 || (st.selecting.is_some() && !point) {return None;}
            let stop=Arc::new(AtomicBool::new(false));
            let cancel=Arc::new(AtomicBool::new(false));
            let hold=Arc::new(AtomicBool::new(true));
            st.voice_stop_flag=Some(stop.clone());
            st.voice_cancel_flag=Some(cancel.clone());
            st.voice_press=Some((key,Instant::now(),hold.clone()));
            st.voice_preview.clear();
            st.voice_hold_task=false;
            st.voice_point=point||st.pending_question.is_some();
            st.voice_was_working=st.is_working;
            st.voice_shortcut=key.is_some();
            st.voice_heard=false;
            st.voice_level=0;
            st.is_recording=true;
            st.input_visible=true;
            Some((st.state_root.clone(),st.orb_hwnd as isize,st.event_queue.clone(),st.input_hwnd,st.edit_host_hwnd,st.edit_hwnd,stop,cancel,hold))
        }) else{return};
        let pref=load_prefs(&root).voice_route;
        let system=matches!(pref.as_str(),"auto"|"batch") &&
            crate::speech::Route::select(&root,&pref).is_none() &&
            matches!(crate::brain::resolve_voice_backend(&root),crate::brain::VoiceBackend::SystemDictation);
        if system && !point && key.is_none() {
            HUD_STATE.with(|c|{if let Ok(mut b)=c.try_borrow_mut(){if let Some(st)=b.as_mut(){cancel_voice(st)}}});
            show_focused_input(pill,host,edit);
            let host=host as isize;
            std::thread::spawn(move||{
                let lock=crate::safety::DesktopWriterLock::new(&root);
                let Ok(_guard)=lock.try_acquire("hud_dictation") else{return};
                let _=crate::win32_desktop::start_dictation(host,&KillSwitch::new(&root));
            });
            return;
        }
        // Never move keyboard focus on a hold shortcut, particularly during a correction.
        ShowWindow(orb as HWND,SW_SHOWNOACTIVATE);
        ShowWindow(pill,SW_SHOWNOACTIVATE);
        ShowWindow(host,SW_SHOWNOACTIVATE);
        repaint_voice();
        std::thread::spawn(move||{
            let post=move |ev|{
                if let Ok(mut guard)=q.lock(){guard.push_back(ev)}
                PostMessageW(orb as HWND,WM_HUD_EVENT,0,0);
            };
            let preview=post.clone();
            let tag=cancel.clone();
            let response=if system {Err("voice_unconfigured".to_owned())} else {
                crate::speech::listen(&root,&stop,&cancel,&hold,
                    |level,heard|post(HudUiEvent::VoiceLevel{session:cancel.clone(),level,heard}),
                    move|text|preview(HudUiEvent::VoicePartial{session:tag.clone(),text}),
                    ||post(HudUiEvent::VoiceTranscribing{session:cancel.clone()}))
            };
            post(match response{
                Ok(text)=>HudUiEvent::VoiceTranscript{session:cancel,text},
                Err(message)=>HudUiEvent::VoiceError{session:cancel,message},
            });
        });
    }

    fn poll_voice(st:&mut HudState,esc:bool,down:impl Fn(u8)->bool) {
        if !st.is_recording && !st.is_transcribing {return}
        if esc || st.is_stopped {
            if st.voice_point {discard_selection(st)}
            cancel_voice(st);
            return
        }
        if !st.is_recording {return}
        if let Some((key,since,hold))=&st.voice_press {
            if !down(key.unwrap_or(1)) {
                if !crate::speech::release_sends(key.is_some(),since.elapsed().as_millis()){
                    hold.store(false,Ordering::Release);
                } else if let Some(stop)=&st.voice_stop_flag{
                    stop.store(true,Ordering::Release);
                    st.is_recording=false;
                    st.is_transcribing=true;
                }
                st.voice_press=None;
            }
        }
    }

    fn cancel_voice(st: &mut HudState) {
        st.voice_preview.clear();
        st.voice_press=None;
        st.deferred_question=None;
        st.voice_point=false;
        if let Some(vc) = st.voice_cancel_flag.take() {
            vc.store(true, Ordering::Release);
        }
        st.voice_level = 0;
        st.voice_heard = false;
        st.is_recording = false;
        st.is_transcribing = false;
        st.voice_stop_flag = None;
    }

    unsafe fn repaint_voice() {
        HUD_STATE.with(|cell| {
            if let Ok(b) = cell.try_borrow() {
                if let Some(st) = b.as_ref() {
                    InvalidateRect(st.edit_hwnd, std::ptr::null(), 1);
                    paint_input_pill_layered(st);
                }
            }
        });
    }

    fn discard_selection(st: &mut HudState) {
        if let Some(token) = st.selecting.take() { token.store(true, Ordering::Release); }
        st.pending_question = None;
        st.deferred_question=None;
    }

    // Hotkey 3 freezes immediately. Hotkey 4 selects a rectangle. Menu 5 waits for a click.
    unsafe fn begin_ask(kind: usize) {
        let Some((token, queue, orb, ks)) = HUD_STATE.with(|cell| {
            let mut b = cell.try_borrow_mut().ok()?;
            let st = b.as_mut()?;
            if st.is_working || st.paused_task_prompt.is_some() || st.is_recording
                || st.is_transcribing || st.ks.is_triggered() || GetWindowTextLengthW(st.edit_hwnd)>0 {
                return None;
            }
            discard_selection(st);
            st.voice_point=false;
            let token = Arc::new(AtomicBool::new(false));
            st.selecting = Some(token.clone());
            Some((token, st.event_queue.clone(), st.orb_hwnd as isize, st.ks.clone()))
        }) else {
            windows_sys::Win32::UI::WindowsAndMessaging::FlashWindow(
                HUD_STATE.with(|c|c.try_borrow().ok()?.as_ref().map(|s|s.orb_hwnd)).unwrap_or(std::ptr::null_mut()), 1);
            return;
        };
        crate::guidance::dismiss();
        let instant = matches!(kind,3|6).then(|| crate::guidance::pointer()
            .and_then(|p| crate::guidance::freeze(p, None, &ks.input_gate())));
        if kind==6 && matches!(&instant,Some(Ok(_))) {
            if let Some(key)=HUD_STATE.with(|c|c.try_borrow().ok()?.as_ref()?.point_key) {
                start_voice(Some(key),true);
            }
        }
        std::thread::spawn(move || {
            let result = instant.unwrap_or_else(|| {
                crate::guidance::pick(matches!(kind,4|7), &token, &ks).and_then(|(p,r)| {
                    if token.load(Ordering::Acquire) || ks.is_triggered() { return Err("cancelled"); }
                    crate::guidance::freeze(p, r, &ks.input_gate())
                })
            }).and_then(|f| if kind==7 {crate::guidance::motion(f,&ks,&token)}else{crate::guidance::prepare(f, &ks.input_gate())});
            if token.load(Ordering::Acquire) {return;}
            if let Ok(mut q) = queue.lock() {
                q.push_back(HudUiEvent::PointReady { token, result });
            }
            PostMessageW(orb as HWND, WM_HUD_EVENT, 0, 0);
        });
    }

    fn hide_login_card(st: &mut HudState) {
        if login_card(st).is_some() {
            st.reply_visible = false;
            st.reply_shown_at = None;
            st.login_press = None;
            unsafe { ShowWindow(st.reply_hwnd, SW_HIDE); }
        }
    }

    fn stop_task(st: &mut HudState) {
        st.last_result = None;
        st.debug_history.interrupt(st.request_seq, true);
        crate::standby::stop();
        hide_login_card(st);
        crate::guidance::dismiss();
        discard_selection(st);
        st.answering = false;
        st.session.stop();
        st.request_seq = st.request_seq.wrapping_add(1);
        if let Some(flag) = st.cancel_flag.take() {
            flag.store(true, Ordering::Release);
        }
        if let Ok(mut q) = st.steer_queue.lock() {
            q.clear()
        }
        st.paused_task_prompt = None;
        st.current_prompt.clear();
        st.checkpoint = None;
        st.working_text.clear();
        st.is_working = false;
        cancel_voice(st);
    }

    fn pause_task(st: &mut HudState) {
        crate::guidance::dismiss();
        if st.answering || st.pending_question.is_some() || st.selecting.is_some() {
            stop_task(st);
            return;
        }
        if !st.is_working {
            return;
        }
        if let Some(c) = st.cancel_flag.take() {
            c.store(true, Ordering::Release);
        }
        st.debug_history.interrupt(st.request_seq, false);
        st.request_seq = st.request_seq.wrapping_add(1);
        st.paused_task_prompt = Some(st.current_prompt.clone());
        st.checkpoint = None;
        st.is_working = false;
        st.working_text.clear();
        if let Ok(mut q) = st.steer_queue.lock() {
            q.clear()
        }
        let (task, root) = (st.session.clone(), st.state_root.clone());
        if task.freeze(false) {
            let orb = st.orb_hwnd as isize;
            let seq = st.request_seq;
            std::thread::spawn(move || {
                task.capture(&crate::safety::ActionGate::from_state_root(&root));
                if task.mode() == crate::hitl::Mode::Waiting {
                    sentinel(task, root, seq, orb)
                }
            });
        }
    }

    fn sentinel(task: Arc<crate::hitl::Session>, root: std::path::PathBuf, seq: u64, orb: isize) {
        use crate::hitl::{Notice, Sentinel};
        let watch_id = task.begin_watch();
        let mut watcher = Sentinel::default();
        let mut last = Notice::Quiet;
        let ks = KillSwitch::new(&root);
        while task.watching(watch_id)
            && !ks.is_triggered()
            && !crate::input_guard::INPUT.closing()
        {
            std::thread::sleep(Duration::from_millis(350));
            if !task.watching(watch_id) {break;}
            let ready = task.ready(&crate::safety::ActionGate::from_state_root(&root));
            let (now, idle) = crate::win32_desktop::idle_clock();
            let notice = watcher.tick(ready, idle, now, task.login().is_none() && load_prefs(&root).auto_resume);
            if notice != last {
                unsafe {
                    PostMessageW(orb as HWND, WM_HANDOFF, seq as usize, notice as isize);
                }
                last = notice;
            }
            if notice == Notice::Resume {
                break;
            }
        }
    }

    fn is_history_query(text: &str) -> bool {
        text == "/history" || text.starts_with("/history ")
    }

    unsafe fn submit_prompt(prompt: String) {
        if prompt.trim()=="/review" {
            let setup=HUD_STATE.with(|cell|{
                let b=cell.try_borrow().ok()?;
                let st=b.as_ref()?;
                (!st.is_working).then(||(st.state_root.clone(),st.lang.starts_with("en")))
            });
            if let Some((root,en))=setup {crate::effects::review(&root,en);}
            return;
        }
        if is_history_query(prompt.trim()) || prompt.trim().starts_with("/recover")
            || prompt.trim().starts_with("/track") {
            start_turn(prompt, false);
            return;
        }
        let cmd = prompt
            .trim()
            .trim_end_matches(['。', '！', '!', '.'])
            .to_lowercase();
        let mut resume = false;
        let mut handled = false;
        let mut choice = None;
        HUD_STATE.with(|cell| {
            let Ok(mut b) = cell.try_borrow_mut() else {
                return;
            };
            let Some(st) = b.as_mut() else { return };
            if is_stop_phrase(&cmd) {
                stop_task(st);
                handled = true;
            } else if !st.is_working && st.pending_question.is_none() && crate::guidance::local_command(&cmd) {
                handled = true;
            } else if matches!(cmd.as_str(), "暂停" | "等一下" | "稍等" | "pause") {
                pause_task(st);
                handled = true;
            } else if login_card(st).is_some() {
                choice = login::command(&cmd);
                resume = crate::speech::intent(&cmd) == crate::speech::Intent::Resume;
                handled = !resume;
            } else if st.paused_task_prompt.is_some() {
                resume = true;
            }
            if handled {
                InvalidateRect(st.edit_hwnd, std::ptr::null(), 1);
            }
        });
        if handled {
            if let Some(edit) =
                HUD_STATE.with(|cell| cell.try_borrow().ok()?.as_ref().map(|s| s.edit_hwnd))
            {
                SetWindowTextW(edit, wide("").as_ptr());
            }
            if let Some(c) = choice { choose_login(c); }
            repaint_voice();
            return;
        }
        start_turn(if resume && crate::speech::intent(&cmd)==crate::speech::Intent::Resume { "resume".into() } else { prompt }, resume);
    }

    unsafe fn start_turn(prompt: String, resume: bool) {
        let mut trimmed = prompt.trim().to_string();
        // Only a fresh, explicit local command can adopt a previous task.
        // The user supplies the current goal. No past prompt is loaded.
        let mut durable = None;
        if !resume {
            if let Some((id, goal)) = crate::continuity::hud_request(&trimmed) {
                durable = Some(id.to_owned());
                trimmed = goal.to_owned();
            }
        }
        let allow = matches!(
            trimmed.as_str(),
            "覆盖人工修改并继续" | "resume and overwrite human edits"
        );
        if trimmed.is_empty() {
            return;
        }
        enum SubmitMode {
            Steered { edit_hwnd: HWND, input_hwnd: HWND },
            Spawn {
                reply_hwnd: HWND,
                edit_hwnd: HWND,
                input_hwnd: HWND,
                root: std::path::PathBuf,
                orb_h_raw: isize,
                session: Arc<crate::hitl::Session>,
                question: Option<crate::guidance::Question>,
                checkpoint: Option<crate::checkpoint::Checkpoint>,
                exchange: crate::recall::Exchange,
                q_arc: Arc<Mutex<VecDeque<HudUiEvent>>>,
                steer_arc: Arc<Mutex<VecDeque<String>>>,
                seq: u64,
                cancel: Arc<AtomicBool>,
            },
        }
        let mode = HUD_STATE.with(|cell| {
            let mut b = cell.try_borrow_mut().ok()?;
            let st = b.as_mut()?;
            if st.selecting.is_some() || st.answering || (resume && (st.pending_question.is_some() || st.is_recording || st.is_transcribing)) { return None; }
            if !resume && (trimmed.starts_with("/recover") || trimmed.starts_with("/track")
                    || durable.is_some() && (st.is_working || st.paused_task_prompt.is_some() || st.pending_question.is_some())) {
                let body=crate::continuity::hud_list(&st.state_root,st.lang.starts_with("en"));
                if let Ok(mut q)=st.event_queue.lock(){q.push_back(HudUiEvent::HistoryView(body));}
                PostMessageW(st.orb_hwnd,WM_HUD_EVENT,0,0);
                return Some(SubmitMode::Steered{edit_hwnd:st.edit_hwnd,input_hwnd:st.input_hwnd});
            }
            // A local lookup never steers a running task or consumes a paused checkpoint.
            if is_history_query(&trimmed) {
                let query = trimmed.trim_start_matches("/history").trim().to_owned();
                if let Ok(mut q)=st.event_queue.lock(){q.push_back(HudUiEvent::Browse(query));}
                PostMessageW(st.orb_hwnd,WM_HUD_EVENT,0,0);
                return Some(SubmitMode::Steered{edit_hwnd:st.edit_hwnd,input_hwnd:st.input_hwnd});
            }
            // A typed correction or explicit resume supersedes an earlier voice request.
            cancel_voice(st);
            // Live mid-task steering: if a task is already running, feed the user's hint
            // directly into the active turn without cancelling or losing context.
            if st.is_working && st.cancel_flag.is_some() {
                if let Ok(mut sq) = st.steer_queue.lock() {
                    st.debug_history.steer(st.request_seq, &trimmed);
                    sq.push_back(trimmed.clone());
                }
                st.working_text = crate::brain::progress::Activity::Adjusting.label(&st.lang).into();
                return Some(SubmitMode::Steered {
                    edit_hwnd: st.edit_hwnd,
                    input_hwnd: st.input_hwnd,
                });
            }
            if let Some(old_c) = &st.cancel_flag {
                old_c.store(true, Ordering::Relaxed);
            }
            if let Ok(mut sq) = st.steer_queue.lock() {
                sq.clear();
            }
            if resume {
                if st.ks.is_triggered() || st.session.mode() == crate::hitl::Mode::Stopped {
                    return None;
                }
                hide_login_card(st);
                if let Some(orig) = st.paused_task_prompt.take() {
                    if !allow && !matches!(trimmed.as_str(), "继续" | "resume" | "continue") {
                        st.checkpoint = None;
                        trimmed = format!("{orig}\n{trimmed}");
                    } else {
                        trimmed = orig
                    }
                }
            } else {
                crate::guidance::dismiss();
            }
            // A typed replacement or manual resume invalidates in-flight audio.
            if st.is_recording||st.is_transcribing {cancel_voice(st);}
            let next=st.request_seq.max(st.debug_history.last_seq()).wrapping_add(1);
            let en=st.lang.starts_with("en");
            let request=st.debug_history.prepare(next,&trimmed,resume||st.pending_question.is_some(),en);
            let exchange=match request {
                Ok(v)=>v,
                Err(body)=>{
                    if let Ok(mut q)=st.event_queue.lock(){q.push_back(HudUiEvent::HistoryView(body));}
                    PostMessageW(st.orb_hwnd,WM_HUD_EVENT,0,0);
                    return Some(SubmitMode::Steered{edit_hwnd:st.edit_hwnd,input_hwnd:st.input_hwnd});
                }
            };
            if !resume {
                st.session.stop();
                st.session=Default::default();
            }
            st.last_result = None;
            st.reply_visible = false;
            st.reply_shown_at = None;
            st.last_reply_text.clear();
            st.card = None;
            st.history_view = false;
            st.request_seq=next;
            let seq = st.request_seq;
            let cancel = Arc::new(AtomicBool::new(false));
            st.cancel_flag = Some(cancel.clone());
            st.is_working = true;
            st.answering = st.pending_question.is_some();
            st.current_prompt = if st.answering { String::new() } else { trimmed.clone() };
            st.paused_task_prompt = None;
            st.working_text = crate::brain::progress::Activity::Thinking.label(&st.lang).into();
            Some(SubmitMode::Spawn {
                reply_hwnd: st.reply_hwnd,
                edit_hwnd: st.edit_hwnd,
                input_hwnd: st.input_hwnd,
                root: st.state_root.clone(),
                orb_h_raw: st.orb_hwnd as isize,
                session: st.session.clone(),
                question: st.pending_question.take(),
                checkpoint: st.checkpoint.take().filter(|_| resume),
                exchange,
                q_arc: st.event_queue.clone(),
                steer_arc: st.steer_queue.clone(),
                seq,
                cancel,
            })
        });

        match mode {
            Some(SubmitMode::Steered { edit_hwnd, input_hwnd }) => {
                // Update Win32 controls strictly AFTER releasing HUD_STATE borrow_mut().
                SetWindowTextW(edit_hwnd, wide("").as_ptr());
                InvalidateRect(edit_hwnd, std::ptr::null(), 1);
                InvalidateRect(input_hwnd, std::ptr::null(), 0);
            }
            Some(SubmitMode::Spawn {
                reply_hwnd,
                edit_hwnd,
                input_hwnd,
                root,
                orb_h_raw,
                session,
                checkpoint,
                question,
                mut exchange,
                q_arc,
                steer_arc,
                seq,
                cancel,
            }) => {
                // Update Win32 controls strictly AFTER releasing HUD_STATE borrow_mut().
                ShowWindow(reply_hwnd, SW_HIDE);
                SetWindowTextW(edit_hwnd, wide("").as_ptr());
                InvalidateRect(edit_hwnd, std::ptr::null(), 1);
                InvalidateRect(input_hwnd, std::ptr::null(), 0);
                let origin = BEFORE_EDIT.with(|slot| slot.take());
                std::thread::spawn(move || {
                    crate::win32_desktop::navigation::bind_hud_origin(origin);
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
                    crate::hitl::install(session.clone());
                    let mut local_hist = Vec::new();
                    let gate = crate::safety::ActionGate::from_state_root(&root);
                    if cancel.load(Ordering::Acquire) { return; }
                    let guest = session.login() == Some(LoginChoice::Guest);
                    let check = if resume {
                        let read = checkpoint.is_none() && question.is_none()
                            && crate::recall::Exchange::message_read(&trimmed, true);
                        session.resume_hud(&gate, allow, read)
                    } else if let Some(id) = durable.as_deref() {
                        if crate::safety::KillSwitch::new(&root).is_triggered(){
                            Err("emergency_stopped")
                        }else{
                            session.1.start(&root,false,(!id.is_empty()).then_some(id))
                        }
                    } else {
                        Ok(serde_json::Value::Null)
                    };
                    if cancel.load(Ordering::Acquire) { return; }
                    let mut reply = match check {
                        Err(reason) if durable.is_some() => crate::brain::AgentReply {
                            ok:false,status:reason.into(),paused_for_user:false,checkpoint:None,
                            reply:crate::continuity::hud_error(load_prefs(&root).lang.starts_with("en")),
                            model:String::new(),steps:vec![],spend_summary:String::new()
                        },
                        Err(reason) => {
                            let mut r = crate::brain::pause_notice(
                                reason, session.mode() == crate::hitl::Mode::Waiting,
                                load_prefs(&root).lang.starts_with("en"),
                            );
                            r.checkpoint = checkpoint;
                            r
                        }
                        Ok(diff) => {
                            if let Some(q) = question {
                                crate::brain::delegate::point(&root, q, &trimmed, &cancel, &transport)
                            } else if let Some(cp) = checkpoint {
                                crate::brain::resume_batch(&root, cp, &cancel, &mut local_hist)
                            } else {
                                run_agent_turn_with_handoff(
                                    &root,
                                    &trimmed,
                                    (resume || durable.as_ref().is_some_and(|id|!id.is_empty())).then_some((&diff, guest)),
                                    &mut local_hist,
                                    &cancel,
                                    &steer_arc,
                                    &transport,
                                    &progress_cb,
                                    &|name, status| {
                                        let step = debug_history::Step::new(name, status);
                                        if let Ok(mut q) = q_arc.lock() {
                                            q.push_back(HudUiEvent::Trace { seq, step });
                                        }
                                        PostMessageW(orb_h_raw as HWND, WM_HUD_EVENT, 0, 0);
                                    },
                                    &mut exchange,
                                )
                            }
                        }
                    };
                    if cancel.load(Ordering::Acquire) {
                        return;
                    }
                    if reply.status == "emergency_stopped" || reply.status == "cancelled" {
                        session.stop()
                    }
                    if reply.paused_for_user {
                        session.pause(&gate, reply.status == "WAITING_FOR_HUMAN");
                        // Raw clicks and key queues are not resumable. Keep only addressed sheet work.
                        if reply
                            .checkpoint
                            .as_ref()
                            .is_some_and(|cp| cp.tool != "sheet_fill_cells")
                        {
                            reply.checkpoint = None;
                        }
                    }
                    if reply.ok && !reply.paused_for_user {
                        let _=session.1.close();
                    }
                    let watch = session.mode() == crate::hitl::Mode::Waiting;
                    if let Ok(mut q) = q_arc.lock() {
                        q.push_back(HudUiEvent::Finished { seq, reply, exchange });
                    }
                    unsafe {
                        PostMessageW(orb_h_raw as HWND, WM_HUD_EVENT, 0, 0);
                    }
                    if watch {
                        sentinel(session, root, seq, orb_h_raw)
                    }
                });
            }
            None => {}
        }
    }

    fn config_stamp(root: &std::path::Path) -> Option<std::time::SystemTime> {
        root.join("brain_config.json").metadata().ok()?.modified().ok()
    }

    fn setup_idle(st: &HudState) -> bool {
        st.needs_setup && !st.is_stopped && !st.is_working && st.paused_task_prompt.is_none()
            && st.pending_question.is_none() && st.selecting.is_none() && !st.answering
            && !st.is_recording && !st.is_transcribing
    }

    unsafe fn paint_orb(st: &mut HudState) {
        let now = Instant::now();
        let dt = (now - st.last_frame).as_secs_f32().min(0.25);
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
        } else if st.is_working && crate::consent::awaiting_choice(){
            OrbState::Authorizing
        } else if st.is_working && crate::win32_desktop::cooperate::waiting() {
            OrbState::Setup
        } else if st.is_working {
            OrbState::Think
        } else if st.paused_task_prompt.is_some() {
            OrbState::Paused
        } else if st.reply_visible && !st.history_view && st.last_result.as_ref()
            .is_some_and(|r| r.ok && r.finished_at.elapsed().as_millis() < 650) {
            OrbState::Done
        } else if setup_idle(st) {
            OrbState::Setup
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
                hovered: st.hovered_button == Some(OrbButton::Close),
                minimize_hovered: st.hovered_button == Some(OrbButton::Minimize),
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
            let voice_hint;
            let progress=if st.close_btn_alpha>0.15&&(st.is_working||st.paused_task_prompt.is_some()){st.session.cue(&st.lang)}else{String::new()};
            let cue = if st.is_recording || st.is_transcribing {
                let level = ["·", "▂", "▂▄", "▂▄▆", "▂▄▆█"][st.voice_level.min(4) as usize];
                let hint = crate::voice::cue(&st.lang, st.is_transcribing, st.voice_heard);
                let hint = if st.voice_press.is_some() && st.is_recording {
                    if st.lang.starts_with("en") {"Release to send · Esc cancels"} else {"松开发送 · Esc 取消"}
                } else { hint };
                voice_hint = if !st.voice_preview.is_empty(){
                    let start=st.voice_preview.chars().count().saturating_sub(22);
                    format!("{level} {}",st.voice_preview.chars().skip(start).collect::<String>())
                } else if st.is_recording { format!("{level} {hint}") } else { hint.into() };
                voice_hint.as_str()
            } else if st.pending_question.is_some() || st.selecting.is_some() || st.answering {
                let en = st.lang.starts_with("en");
                if st.answering { if en { "Answering…" } else { "正在解答局部问题…" } }
                else if st.selecting.is_some() { if en { "Checking region…" } else { "正在检查选区…" } }
                else if st.pending_question.as_ref().is_some_and(|q|q.expired()) { if en { "Expired · Esc to clear" } else { "选区过期 · Esc 清除" } }
                else if en { "Ask about crop · Esc cancels" } else { "局部提问 · Esc 取消" }
            } else if st.is_working && crate::win32_desktop::cooperate::waiting() {
                if st.lang.starts_with("en") {"Waiting for a free moment…"} else {"等你停手后自动继续…"}
            } else if !progress.is_empty() {
                progress.as_str()
            } else if st.is_working {
                if st.working_text.is_empty() {
                    crate::brain::progress::Activity::Thinking.label(&st.lang)
                } else {
                    st.working_text.as_str()
                }
            } else if st.paused_task_prompt.is_some() {
                if !st.working_text.is_empty() {
                    st.working_text.as_str()
                } else if st.lang.starts_with("en") {
                    "Paused · Click to resume"
                } else {
                    "任务已暂停 · 点击橙色小球继续"
                }
            } else if setup_idle(st) {
                if st.lang.starts_with("en") { "Click to set up AI" } else { "点我配置 AI" }
            } else {
                "问点什么…"
            };
            let color = if st.is_recording {
                rgb(239, 68, 68)
            } else if st.is_transcribing || st.is_working {
                if st.dark_mode { rgb(126, 184, 255) } else { rgb(37, 99, 235) }
            } else if st.paused_task_prompt.is_some() {
                if st.dark_mode { rgb(251, 191, 36) } else { rgb(180, 83, 9) }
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
            WM_LBUTTONDOWN if GetWindowTextLengthW(hwnd) == 0 => {
                let setup = HUD_STATE.with(|cell| {
                    let state = cell.try_borrow().ok()?;
                    let st = state.as_ref()?;
                    setup_idle(st).then(|| (st.state_root.clone(), st.orb_hwnd as isize))
                });
                if setup.is_some_and(|(root, owner)| crate::console::welcome_if_needed(&root, owner)) {
                    return 0;
                }
            }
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
                    let mut clear_question = false;
                    let hide_reply = HUD_STATE.with(|cell| {
                        let mut hide = None;
                        if let Ok(mut b) = cell.try_borrow_mut() {
                            if let Some(st) = b.as_mut() {
                                if st.is_recording || st.is_transcribing {
                                    if st.voice_point {discard_selection(st);clear_question=true;}
                                    cancel_voice(st);
                                    InvalidateRect(st.edit_hwnd, std::ptr::null(), 1);
                                } else if st.pending_question.is_some() || st.selecting.is_some() {
                                    discard_selection(st);
                                    clear_question = true;
                                    st.reply_visible = false;
                                    hide = Some(st.reply_hwnd);
                                } else if st.is_working || st.paused_task_prompt.is_some() {
                                    stop_task(st);
                                } else if st.reply_visible {
                                    st.reply_visible = false;
                                    hide = Some(st.reply_hwnd);
                                }
                            }
                        }
                        hide
                    });
                    if clear_question { SetWindowTextW(hwnd, wide("").as_ptr()); }
                    crate::guidance::dismiss();
                    repaint_voice();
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

    unsafe extern "system" fn edit_host_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            windows_sys::Win32::UI::WindowsAndMessaging::WM_ACTIVATE if wparam & 0xffff == 0 => {
                BEFORE_EDIT.with(|slot| slot.take());
                DefWindowProcW(hwnd,msg,wparam,lparam)
            }
            WM_ERASEBKGND => 1,
            WM_CTLCOLOREDIT => {
                let hdc = wparam as HDC;
                HUD_STATE.with(|cell| {
                    if let Ok(b) = cell.try_borrow() {
                        if let Some(st) = b.as_ref() {
                            let gray = input_gray(st.dark_mode);
                            let fg = if st.dark_mode { rgb(244, 244, 244) } else { rgb(18, 18, 18) };
                            SetTextColor(hdc, fg);
                            SetBkColor(hdc, rgb(gray, gray, gray));
                            return st.bg_brush as LRESULT;
                        }
                    }
                    0
                })
            }
            WM_COMMAND => {
                let id = (wparam & 0xFFFF) as isize;
                let code = ((wparam >> 16) & 0xFFFF) as u32;
                if id == ID_EDIT_INPUT && code == EN_CHANGE {
                    HUD_STATE.with(|cell| {
                        if let Ok(b) = cell.try_borrow() {
                            if let Some(st) = b.as_ref() {
                                InvalidateRect(st.edit_hwnd, std::ptr::null(), 1);
                                paint_input_pill_layered(st);
                            }
                        }
                    });
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe extern "system" fn input_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            // Record the pre-click app before the edit host explicitly takes focus.
            windows_sys::Win32::UI::WindowsAndMessaging::WM_MOUSEACTIVATE =>
                windows_sys::Win32::UI::WindowsAndMessaging::MA_NOACTIVATE as LRESULT,
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let _ = BeginPaint(hwnd, &mut ps);
                EndPaint(hwnd, &mut ps);
                0
            }
            WM_SETCURSOR => {
                let hovered = HUD_STATE.with(|c| {
                    c.try_borrow().ok().and_then(|b| b.as_ref().map(|s| s.send_hovered || s.mic_hovered)).unwrap_or(false)
                });
                let cur = LoadCursorW(std::ptr::null_mut(), if hovered { IDC_HAND } else { IDC_ARROW });
                SetCursor(cur);
                1
            }
            WM_LBUTTONDOWN => {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                enum InputClick {
                    FocusEdit(HWND),
                    Submit(String),
                    CancelWork(Arc<AtomicBool>),
                    StopVoice(Arc<AtomicBool>),
                    CancelVoice,
                    StartVoice,
                    None,
                }
                let act = HUD_STATE.with(|cell| {
                    let mut b = cell.try_borrow_mut().ok()?;
                    let st = b.as_mut()?;
                    let bc = send_btn_circle(st.input_w, st.input_h, st.scale);
                    let mc = mic_btn_circle(st.input_w, st.input_h, st.scale);
                    if pt_in_circle(x as f32, y as f32, mc) {
                        if st.selecting.is_some() || st.answering { return Some(InputClick::None); }
                        use crate::voice::MicAction;
                        match crate::voice::mic_action(st.is_recording, st.voice_heard, st.is_transcribing) {
                            MicAction::Cancel => {
                                cancel_voice(st);
                                return Some(InputClick::CancelVoice);
                            }
                            MicAction::Finish => {
                                let sf = st.voice_stop_flag.clone()?;
                                st.is_recording = false;
                                st.is_transcribing = true;
                                return Some(InputClick::StopVoice(sf));
                            }
                            MicAction::Start => {}
                        }
                        return Some(InputClick::StartVoice);
                    }
                    if pt_in_circle(x as f32, y as f32, bc) {
                        let len = GetWindowTextLengthW(st.edit_hwnd);
                        let txt = if len > 0 {
                            let mut buf = vec![0u16; (len + 1) as usize];
                            let got = GetWindowTextW(st.edit_hwnd, buf.as_mut_ptr(), buf.len() as i32);
                            String::from_utf16_lossy(&buf[..got.max(0) as usize])
                        } else {
                            String::new()
                        };
                        if !txt.trim().is_empty() {
                            return Some(InputClick::Submit(txt));
                        } else if st.is_working {
                            if let Some(c) = &st.cancel_flag {
                                return Some(InputClick::CancelWork(c.clone()));
                            }
                        }
                        return Some(InputClick::None);
                    }
                    Some(InputClick::FocusEdit(st.edit_hwnd))
                });
                if let Some(a) = act {
                    match a {
                        InputClick::None => {}
                        InputClick::FocusEdit(edit_h) => {
                            let host = windows_sys::Win32::UI::WindowsAndMessaging::GetParent(edit_h);
                            show_focused_input(hwnd, host, edit_h);
                        }
                        InputClick::Submit(txt) => submit_prompt(txt),
                        InputClick::CancelWork(c) => {
                            c.store(true, Ordering::Release);
                            submit_prompt("stop".into());
                        }
                        InputClick::CancelVoice => repaint_voice(),
                        InputClick::StopVoice(sf) => {
                            sf.store(true, Ordering::Release);
                            repaint_voice();
                        }
                        InputClick::StartVoice => start_voice(None,false),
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
            windows_sys::Win32::UI::WindowsAndMessaging::WM_CAPTURECHANGED => {
                HUD_STATE.with(|c| {
                    if let Ok(mut b) = c.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.login_press = None;
                            if let Some(card) = st.card.as_mut() {card.press=None;}
                        }
                    }
                });
                0
            }
            WM_LBUTTONUP => {
                let x = lparam as i16 as i32;
                let y = (lparam >> 16) as i16 as i32;
                let pressed = HUD_STATE.with(|cell| {
                    let mut b = cell.try_borrow_mut().ok()?;
                    let st = b.as_mut()?;
                    let press = st.login_press.take()?;
                    Some((press, login_hit(st, x, y)))
                });
                let nav = HUD_STATE.with(|cell| {
                    let mut b = cell.try_borrow_mut().ok()?;
                    let st = b.as_mut()?;
                    let card = st.card.as_mut()?;
                    Some((card.press.take()?,card.hit(x,y,st.scale)))
                });
                if let Some((down, up)) = nav {
                    ReleaseCapture();
                    if Some(down)==up { navigate_card(down); }
                } else if let Some((press, now)) = pressed {
                    ReleaseCapture();
                    if now == Some(press) {
                        if let Some(c) = login::action(press.1,press.2) {
                            choose_login(c);
                        } else {
                            start_turn("resume".into(), true);
                        }
                    }
                }
                0
            }
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                BeginPaint(hwnd, &mut ps);
                EndPaint(hwnd, &ps);
                0
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam >> 16) & 0xFFFF) as i16 as i32;
                let step = -delta * 36 / 120;
                let do_inv = HUD_STATE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            let s = st.scale.max(0.8);
                            let (top, bottom) = reply_padding(s);
                            let view_h = (st.reply_h - login_footer(st) - card_inset(st) - top - bottom).max(16);
                            let max_scroll = (st.reply_content_h - view_h).max(0);
                            let next = (st.reply_scroll_y + step).clamp(0, max_scroll);
                            if next != st.reply_scroll_y {
                                st.reply_scroll_y = next;
                                st.reply_shown_at = Some(Instant::now());
                                return true;
                            }
                        }
                    }
                    false
                });
                if do_inv {
                    paint_reply_card_now();
                }
                0
            }
            WM_SETCURSOR => {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
                let hovered = HUD_STATE.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|b| b.as_ref().map(|s| s.copy_hovered || s.reply_close_hovered || s.quota_hovered
                            || s.card.as_ref().is_some_and(|c| c.hit(pt.x,pt.y,s.scale).is_some())
                            || login_hit(s, pt.x, pt.y).is_some()))
                        .unwrap_or(false)
                });
                let cur = LoadCursorW(std::ptr::null_mut(), if hovered { IDC_HAND } else { IDC_ARROW });
                SetCursor(cur);
                1
            }
            WM_LBUTTONDOWN => {
                let x = (lparam & 0xFFFF) as i16 as f32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as f32;
                let pressed = HUD_STATE.with(|cell| {
                    let mut b = cell.try_borrow_mut().ok()?;
                    let st = b.as_mut()?;
                    if let Some(card) = st.card.as_mut() {
                        card.press=card.hit(x as i32,y as i32,st.scale);
                        return card.press;
                    }
                    None
                });
                let login = HUD_STATE.with(|cell| {
                    let mut b = cell.try_borrow_mut().ok()?;
                    let st = b.as_mut()?;
                    st.login_press=login_hit(st,x as i32,y as i32);
                    st.login_press
                });
                if login.is_some() || pressed.is_some() {
                    SetCapture(hwnd);
                    return 0;
                }
                let (hide_rp, copy_txt) = HUD_STATE.with(|cell| {
                    let mut hide = None;
                    let mut copy = None;
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            if st.reply_chrome_alpha > 0.15 {
                                let (_, copy_c, close_c) = reply_micro_controls(st.reply_w, st.scale);
                                if pt_in_circle(x, y, close_c) {
                                    st.reply_visible = false;
                                    st.reply_shown_at = None;
                                    hide = Some(st.reply_hwnd);
                                } else if can_copy(st) && pt_in_circle(x, y, copy_c) && !st.last_reply_text.is_empty() {
                                    st.copied_until = Some(Instant::now() + Duration::from_millis(1200));
                                    st.reply_shown_at = Some(Instant::now());
                                    copy = Some(st.last_reply_text.clone());
                                }
                            }
                        }
                    }
                    (hide, copy)
                });
                if let Some(rp) = hide_rp {
                    ShowWindow(rp, SW_HIDE);
                } else if let Some(txt) = copy_txt {
                    let _ = stage_draft_to_clipboard(&txt);
                    paint_reply_card_now();
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe fn request_shutdown() {
        crate::guidance::dismiss();
        crate::input_guard::INPUT.close();
        HUD_STATE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(st) = b.as_mut() {
                    discard_selection(st);
                    st.session.shutdown();
                    if let Some(flag) = &st.cancel_flag {
                        flag.store(true, Ordering::SeqCst);
                    }
                    cancel_voice(st);
                }
            }
        });
        PostQuitMessage(0);
    }

    unsafe extern "system" fn orb_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            windows_sys::Win32::UI::WindowsAndMessaging::WM_COPYDATA => crate::standby::im::receive(lparam),
            // Record the pre-click app before the edit host explicitly takes focus.
            windows_sys::Win32::UI::WindowsAndMessaging::WM_MOUSEACTIVATE =>
                windows_sys::Win32::UI::WindowsAndMessaging::MA_NOACTIVATE as LRESULT,
            WM_SIZE if wparam == SIZE_RESTORED as usize && minimized() => {
                // Defer until Windows has completed its own restore placement.
                PostMessageW(hwnd,WM_HUD_RESTORE,0,0);
                0
            }
            WM_HUD_RESTORE => {
                if IsIconic(hwnd)==0 {restore_hud();}
                0
            }
            WM_HANDOFF => {
                use crate::hitl::{Mode, Notice};
                let mut resume = false;
                HUD_STATE.with(|cell| {
                    let Ok(mut b) = cell.try_borrow_mut() else {
                        return;
                    };
                    let Some(st) = b.as_mut() else { return };
                    if st.request_seq != wparam as u64
                        || st.session.mode() != Mode::Waiting
                        || st.is_working
                        || st.ks.is_triggered()
                    {
                        return;
                    }
                    let en = st.lang.starts_with("en");
                    st.working_text = if lparam == Notice::Countdown as isize {
                        if en {
                            "Resuming in 2s · Move to cancel"
                        } else {
                            "2 秒后继续 · 移动鼠标取消"
                        }
                    } else if lparam == Notice::Quiet as isize {
                        ""
                    } else {
                        resume = st.session.login().is_none() && !st.minimized && lparam == Notice::Resume as isize
                            && crate::win32_desktop::idle_clock().1 >= 3500;
                        if en {
                            "Ready · Click or say “continue”"
                        } else {
                            "页面已就绪 · 点小球或说“继续”"
                        }
                    }
                    .into();
                    InvalidateRect(st.edit_hwnd, std::ptr::null(), 1);
                });
                if resume {
                    start_turn("继续".into(), true)
                }
                return 0;
            }
            WM_HUD_EVENT => {
                let events: Vec<HudUiEvent> = HUD_STATE.with(|cell| {
                    let Ok(state) = cell.try_borrow() else {
                        PostMessageW(hwnd, WM_HUD_EVENT, 0, 0);
                        return Vec::new();
                    };
                    state
                        .as_ref()
                        .and_then(|st| {
                            st.event_queue
                                .lock()
                                .ok()
                                .map(|mut q| q.drain(..).collect())
                        })
                        .unwrap_or_default()
                });
                struct ReplyFinished {
                    reply_hwnd: HWND,
                    font_ui: HFONT,
                    body: String,
                    reply_w: i32,
                    scale: f32,
                    state_root: std::path::PathBuf,
                }
                let mut inv_input: Option<(HWND, HWND)> = None;
                let mut finished: Option<ReplyFinished> = None;
                let mut voice_draft = None;
                let mut point_focus = None;
                let mut voice_submit: Option<String> = None;
                HUD_STATE.with(|cell| {
                    let Ok(mut state) = cell.try_borrow_mut() else {
                        return;
                    };
                    if let Some(st) = state.as_mut() {
                        for ev in events {
                            match ev {
                                event @ (HudUiEvent::LocalNotice(_) | HudUiEvent::HistoryView(_) | HudUiEvent::Browse(_)) => {
                                    let (body,history)=match event {
                                        HudUiEvent::Browse(query)=>(open_index(st, &query),true),
                                        HudUiEvent::HistoryView(v)=>{st.card=None;(v,true)},
                                        HudUiEvent::LocalNotice(v)=>(v,false),
                                        _=>unreachable!()
                                    };
                                    if !history && (st.is_working || st.pending_question.is_some() || st.paused_task_prompt.is_some()) { continue; }
                                    if !history {st.card=None;}
                                    st.history_view = history;
                                    st.last_reply_text =body.clone();
                                    st.reply_scroll_y=0;
                                    st.reply_chrome_alpha=0.0;
                                    st.reply_fade_alpha=236.0;
                                    st.reply_auto_hide_secs=if history{90}else{8};
                                    st.reply_shown_at=Some(Instant::now());
                                    st.reply_visible=true;
                                    finished=Some(ReplyFinished{reply_hwnd:st.reply_hwnd,font_ui:st.font_ui,body,reply_w:st.reply_w,scale:st.scale,state_root:st.state_root.clone()});
                                }
                                HudUiEvent::PointReady { token, result } => {
                                    if !st.selecting.as_ref().is_some_and(|t|Arc::ptr_eq(t,&token)) {continue;}
                                    st.selecting = None;
                                    inv_input = Some((st.edit_hwnd,st.input_hwnd));
                                    if st.ks.is_triggered() || st.is_working {cancel_voice(st); continue;}
                                    if result.is_err() && st.voice_point {cancel_voice(st);}
                                    let en = st.lang.starts_with("en");
                                    let body = match result {
                                        Ok(q) => {
                                            let message = if en { "Only this crop will be sent on submit. Esc cancels." }
                                                else { "提交问题时仅发送这张局部图。Esc 取消。" };
                                            let body = format!("{}\n{}",q.note,message);
                                            st.pending_question = Some(q);
                                            st.input_visible = true;
                                            if st.voice_point {
                                                voice_submit=st.deferred_question.take();
                                            } else {
                                                point_focus = Some((st.input_hwnd,st.edit_host_hwnd,st.edit_hwnd));
                                            }
                                            body
                                        }
                                        Err("cancelled") => continue,
                                        Err(reason) => {
                                            let message = if en { "No image sent. Select a smaller, unobstructed, non-sensitive region." }
                                                else { "未发送图片。请避开敏感信息与遮挡，重新选择小范围。" };
                                            format!("{message} ({reason})")
                                        }
                                    };
                                    st.card = None;
                                    st.history_view = false;
                                    st.last_reply_text = body.clone();
                                    st.reply_scroll_y = 0;
                                    st.reply_chrome_alpha = 0.0;
                                    st.reply_fade_alpha = 236.0;
                                    st.reply_auto_hide_secs = if st.pending_question.is_some(){90}else{8};
                                    st.reply_shown_at = Some(Instant::now());
                                    st.reply_visible = true;
                                    finished = Some(ReplyFinished {reply_hwnd:st.reply_hwnd,font_ui:st.font_ui,
                                        body,reply_w:st.reply_w,scale:st.scale,state_root:st.state_root.clone()});
                                }
                                HudUiEvent::VoiceLevel { session, level, heard } => {
                                    if st.is_recording && voice_session_current(st.voice_cancel_flag.as_ref(), &session) {
                                        // A deliberate correction shortcut protects the running task
                                        // at local speech onset, without waiting for a WAN round trip.
                                        if heard && st.is_working && !st.voice_point && crate::speech::freeze_preview(st.voice_shortcut,"") {
                                            pause_task(st);
                                            st.voice_hold_task=true;
                                        }
                                        st.voice_level = level;
                                        st.voice_heard = heard;
                                        inv_input = Some((st.edit_hwnd, st.input_hwnd));
                                    }
                                }
                                HudUiEvent::VoiceTranscribing { session } => {
                                    if !voice_session_current(st.voice_cancel_flag.as_ref(), &session) { continue; }
                                    st.is_recording = false;
                                    st.is_transcribing = true;
                                    st.voice_stop_flag = None;
                                    inv_input = Some((st.edit_hwnd, st.input_hwnd));
                                }
                                HudUiEvent::VoicePartial { session, text } => {
                                    if !voice_session_current(st.voice_cancel_flag.as_ref(),&session) {continue;}
                                    if st.is_working && !st.answering && !st.voice_point &&
                                        crate::speech::freeze_preview(false,&text) {
                                        pause_task(st);
                                        st.voice_hold_task=true;
                                    }
                                    st.voice_preview=crate::state::sanitize_text(&text);
                                    inv_input=Some((st.edit_hwnd,st.input_hwnd));
                                }
                                HudUiEvent::VoiceTranscript { session, text } => {
                                    if !voice_session_current(st.voice_cancel_flag.as_ref(), &session) { continue; }
                                    st.is_recording = false;
                                    st.is_transcribing = false;
                                    st.voice_stop_flag = None;
                                    st.voice_cancel_flag = None;
                                    inv_input = Some((st.edit_hwnd, st.input_hwnd));
                                    st.voice_press=None;
                                    st.voice_preview.clear();
                                    use crate::speech::{final_intent,Intent};
                                    let command=final_intent(&text,st.voice_hold_task || st.voice_was_working || st.is_working || st.paused_task_prompt.is_some());
                                    if st.ks.is_triggered() || text.trim().is_empty() {continue}
                                    if st.voice_point {
                                        // A missed or cancelled crop must never become a general task.
                                        if st.pending_question.is_some(){voice_submit=Some(text)}
                                        else if st.selecting.is_some(){st.deferred_question=Some(text)}
                                    } else if !st.is_working && crate::guidance::local_command(&text) {
                                        // Only the local guide button can authorize one click.
                                    } else if login_card(st).is_some() && !st.voice_hold_task && command == Intent::Other {
                                        // Never append dictated credentials to the suspended goal.
                                        let cmd = text.trim().trim_end_matches(['。','！','!','.']).to_lowercase();
                                        if login::command(&cmd).is_some() { voice_submit=Some(cmd); }
                                    } else if crate::speech::ambiguous(&text) {
                                        if st.is_working {pause_task(st)}
                                        voice_draft=Some((st.edit_hwnd,text));
                                    } else {
                                        use crate::speech::{decide,Decision};
                                        match decide(command,st.voice_hold_task,st.paused_task_prompt.is_some(),st.voice_was_working,st.is_working) {
                                            Decision::Stop=>stop_task(st),
                                            Decision::Hold=>{
                                                if st.is_working {pause_task(st)}
                                                if let Some(orig)=st.paused_task_prompt.as_mut(){
                                                    st.working_text=if st.lang.starts_with("en") {"Paused · Confirm to resume"} else {"已暂停 · 确认后继续"}.into();
                                                    if command!=Intent::Resume && !matches!(text.trim_matches(['。','！','!',' ']),"暂停"|"等一下"|"稍等"|"停一下"|"pause"){
                                                        st.checkpoint=None;
                                                        orig.push_str("\n");orig.push_str(&text);
                                                    }
                                                }
                                            }
                                            Decision::Resume=>voice_submit=Some("resume".into()),
                                            Decision::Submit=>voice_submit=Some(text),
                                            Decision::Discard=>{}
                                        }
                                    }
                                }
                                HudUiEvent::VoiceError { session, message } => {
                                    if !voice_session_current(st.voice_cancel_flag.as_ref(), &session) { continue; }
                                    st.is_recording = false;
                                    st.is_transcribing = false;
                                    st.voice_stop_flag = None;
                                    st.voice_cancel_flag = None;
                                    inv_input = Some((st.edit_hwnd, st.input_hwnd));
                                    st.voice_press=None;
                                    st.voice_preview.clear();
                                    if st.voice_point {discard_selection(st);}
                                    if message != "cancelled" {
                                        let message = crate::voice::user_error(&st.lang, &message);
                                        st.card = None;
                                        st.history_view = false;
                                        st.last_reply_text = message.clone();
                                        st.reply_scroll_y = 0;
                                        st.reply_chrome_alpha = 0.0;
                                        st.reply_fade_alpha = 236.0;
                                        st.reply_auto_hide_secs = 5;
                                        st.reply_shown_at = Some(Instant::now());
                                        st.reply_visible = true;
                                        finished = Some(ReplyFinished {
                                            reply_hwnd: st.reply_hwnd,
                                            font_ui: st.font_ui,
                                            body: message,
                                            reply_w: st.reply_w,
                                            scale: st.scale,
                                            state_root: st.state_root.clone(),
                                        });
                                    }
                                }
                                HudUiEvent::Trace { seq, step } => st.debug_history.step(seq, step),
                                HudUiEvent::Progress { seq, text } => {
                                    if seq == st.request_seq && st.working_text != text {
                                        // Skip repaints for repeated observations of the same phase.
                                        st.working_text = text;
                                        inv_input = Some((st.edit_hwnd, st.input_hwnd));
                                    }
                                }
                                HudUiEvent::Finished { seq, mut reply, exchange } => {
                                    if seq != st.request_seq {
                                        continue;
                                    }
                                    if reply.ok || (!exchange.sources.is_empty() && matches!(reply.status.as_str(),
                                        "review_limit_reached" | "max_turns_reached" | "task_timeout" | "verification_required" | "incomplete_after_tool_error")) {
                                        st.debug_history.attach(seq,exchange);
                                    }
                                    st.answering = false;
                                    st.is_working = false;
                                    st.working_text.clear();
                                    st.cancel_flag = None;
                                    let is_paused = reply.paused_for_user || reply.status == "paused_user_busy";
                                    st.checkpoint = reply.checkpoint.take();
                                    if is_paused {
                                        st.paused_task_prompt = Some(st.current_prompt.clone()).filter(|s| !s.is_empty());
                                    } else {
                                        st.paused_task_prompt = None;
                                    }
                                    inv_input = Some((st.edit_hwnd, st.input_hwnd));
                                    if let Some(choice) = login_card(st) {
                                        reply.reply = login::message(choice, st.lang.starts_with("en")).into();
                                    }
                                    st.debug_history.finish(seq, &reply);
                                    reply.reply = st.debug_history.card_reply(seq, &reply);
                                    st.last_result = (!is_paused && !reply.reply.trim().is_empty()
                                        && st.debug_history.last_seq() == seq)
                                        .then(|| RecentReply {
                                            text: reply.reply.clone(), finished_at: Instant::now(), ok: reply.ok,
                                        });
                                    st.last_model = reply.model.clone();
                                    st.card = st.last_result.as_ref().map(|_| history_card::Card::new(
                                        &st.debug_history, st.lang.starts_with("en"), "", Some(seq)));
                                    st.history_view = false;
                                    st.last_reply_text = reply.reply.clone();
                                    st.reply_scroll_y = 0;
                                    st.reply_chrome_alpha = 0.0;
                                    st.reply_fade_alpha = 236.0;
                                    st.reply_auto_hide_secs = if reply.ok { 10 } else { 12 };
                                    st.reply_shown_at = Some(Instant::now());
                                    st.reply_visible = true;
                                    finished = Some(ReplyFinished {
                                        reply_hwnd: st.reply_hwnd,
                                        font_ui: st.font_ui,
                                        body: reply.reply,
                                        reply_w: st.reply_w,
                                        scale: st.scale,
                                        state_root: st.state_root.clone(),
                                    });
                                }
                            }
                        }
                    }
                });
                if inv_input.is_some() { repaint_voice(); }
                if let Some(f) = finished {
                    let b_stat = read_budget_status(&f.state_root);
                    let spend = b_stat.get("monthly_spend_usd").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let cap = b_stat.get("monthly_hard_stop_usd").and_then(|v| v.as_f64()).unwrap_or(95.0);
                    let (content_h, card_h) = measure_reply_metrics(f.reply_hwnd, f.font_ui, &f.body, f.reply_w, f.scale);
                    let snap = HUD_STATE.with(|cell| {
                        let mut b = cell.try_borrow_mut().ok()?;
                        let st = b.as_mut()?;
                        st.quota_spend_usd = spend;
                        st.quota_cap_usd = cap;
                        st.reply_content_h = content_h;
                        st.reply_h = card_h + login_footer(st);
                        measure_card(st);
                        Some(compute_layout(st))
                    });
                    if let Some(s) = snap {
                        apply_reply_region(f.reply_hwnd, f.reply_w, card_h, f.scale);
                        apply_layout(s);
                    }
                    paint_reply_card_now();
                    if !minimized() {ShowWindow(f.reply_hwnd, SW_SHOWNOACTIVATE);}
                }
                if let Some((edit,text))=voice_draft {
                    if GetWindowTextLengthW(edit)==0 {SetWindowTextW(edit,wide(&text).as_ptr());}
                }
                if let Some((pill,host,edit)) = point_focus.filter(|_| !minimized()) {
                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    show_focused_input(pill,host,edit);
                }
                if let Some(vtxt) = voice_submit {
                    submit_prompt(vtxt);
                }
                0
            }
            WM_TIMER => {
                if wparam == TIMER_SMOKE {
                    KillTimer(hwnd, TIMER_SMOKE);
                    request_shutdown();
                    return 0;
                }
                if minimized() && wparam == TIMER_ANIM {return 0;}
                if wparam == TIMER_SYNC {
                    let requested = HUD_STATE.with(|c| {
                        c.try_borrow().ok().and_then(|b| b.as_ref()?.reopen.as_ref().map(ReopenHud::take))
                            .unwrap_or(false)
                    });
                    if requested && minimized() { restore_hud(); }
                    if !minimized() { place_orb(None); }
                }
                let mut topmost_handles: Vec<HWND> = Vec::new();
                let mut recalled = None;
                let mut show_input_pair: Option<(HWND, HWND)> = None;
                let mut hide_input_pair: Option<(HWND, HWND)> = None;
                let mut input_alpha_val: Option<u8> = None;
                let mut reply_alpha_upd: Option<(HWND, u8)> = None;
                let mut hide_reply_hwnd: Option<HWND> = None;
                let mut repaint_pill = false;
                let mut inv_reply_hwnd: Option<HWND> = None;
                HUD_STATE.with(|cell| {
                    let Ok(mut state) = cell.try_borrow_mut() else { return; };
                    if let Some(st) = state.as_mut() {
                        if st.is_recording || st.is_transcribing {
                            let down=|key:u8|windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(key as i32)<0;
                            let was=(st.is_recording,st.is_transcribing,st.voice_press.is_some());
                            poll_voice(st,down(0x1b),down);
                            if was!=(st.is_recording,st.is_transcribing,st.voice_press.is_some()) {
                                repaint_pill=true;
                                InvalidateRect(st.edit_hwnd,std::ptr::null(),1);
                            }
                        }
                        if wparam == TIMER_SYNC {
                            let refreshed = st.debug_history.refresh(false);
                            if st.last_result.as_ref().is_some_and(|r| {
                                st.debug_history.last_seq() != st.request_seq || st.debug_history.len() == 0
                                    || r.finished_at.elapsed() >= Duration::from_secs(86400)
                            }) {
                                st.last_result = None;
                            }
                            if refreshed && (st.history_view || st.card.is_some() || st.debug_history.len()==0) {
                                st.card = None;
                                st.history_view=false;
                                st.last_reply_text.clear();
                                st.reply_visible=false;
                                hide_reply_hwnd=Some(st.reply_hwnd);
                            }
                            crate::standby::im::expire();
                            st.is_stopped = st.ks.is_triggered();
                            if st.is_stopped {crate::standby::stop();}
                            else if !st.is_working && !st.minimized && !st.reply_visible && st.pending_question.is_none() && st.paused_task_prompt.is_none(){
                                if let Some(msg)=crate::standby::pop(){
                                    if let Ok(mut q)=st.event_queue.lock(){q.push_back(HudUiEvent::LocalNotice(msg));}
                                    PostMessageW(st.orb_hwnd,WM_HUD_EVENT,0,0);
                                }
                            }
                            if st.standalone {
                                let stamp = config_stamp(&st.state_root);
                                if stamp != st.config_stamp {
                                    st.config_stamp = stamp;
                                    st.needs_setup = crate::console::needs_setup(&st.state_root);
                                    InvalidateRect(st.edit_hwnd, std::ptr::null(), 1);
                                }
                            }
                            if let Some(q)=st.pending_question.as_mut() {
                                if (q.expired() || st.is_stopped) && !q.png.is_empty() {
                                    q.png = Vec::new();
                                    InvalidateRect(st.edit_hwnd,std::ptr::null(),1);
                                }
                            }
                            let esc=st.paused_task_prompt.is_some() && windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x1b)<0;
                            if esc || st.is_stopped && (st.is_working || st.paused_task_prompt.is_some()){stop_task(st)}
                            st.menu_open = is_panel_open();
                            let p = load_prefs(&st.state_root);
                            let push=p.push_key.bytes().next();
                            let point=p.ask_key.bytes().next();
                            if (st.mouse_only,st.push_key,st.point_key)!=(p.mouse_only,push,point) {
                                release_shortcuts(st.orb_hwnd);
                                st.active_keys=set_shortcuts(st.orb_hwnd,&p,&st.state_root);
                                st.mouse_only=p.mouse_only;
                                st.push_key=push;
                                st.point_key=point;
                            }
                            st.pin_input=p.pin_input;
                            let b_stat = read_budget_status(&st.state_root);
                            st.quota_spend_usd = b_stat.get("monthly_spend_usd").and_then(|v| v.as_f64()).unwrap_or(st.quota_spend_usd);
                            st.quota_cap_usd = b_stat.get("monthly_hard_stop_usd").and_then(|v| v.as_f64()).unwrap_or(st.quota_cap_usd);
                            st.lang.clone_from(&p.lang);
                            let next_dark = p.theme != "light";
                            if next_dark != st.dark_mode {
                                st.dark_mode = next_dark;
                                refresh_theme_brushes(st);
                            }
                            // Critical Z-order fix: never re-assert topmost while context menu is open!
                            if !st.minimized && !st.dragging && !st.menu_open {
                                topmost_handles.push(st.orb_hwnd);
                                if st.input_visible {
                                    topmost_handles.push(st.input_hwnd);
                                    topmost_handles.push(st.edit_host_hwnd);
                                }
                                if st.reply_visible {
                                    topmost_handles.push(st.reply_hwnd);
                                }
                            }
                        } else if wparam == TIMER_ANIM {
                            st.menu_open = is_panel_open();
                            let mut cur = POINT { x: 0, y: 0 };
                            GetCursorPos(&mut cur);

                            #[cfg(test)]
                            if let Some(point) = st.test_pointer { cur = point; }
                            // Reveal both shoulder buttons together, including the path from the orb.
                            let rel_x = (cur.x - st.orb_x) as f32;
                            let rel_y = (cur.y - st.orb_y) as f32;
                            let (ocx, ocy) = orb_center(st.stage_w, st.stage_h, st.orb_size);
                            let base_r = st.orb_size as f32 * 0.40;
                            let dist_orb = ((rel_x - ocx).powi(2) + (rel_y - ocy).powi(2)).sqrt();
                            let close_c = orb_close_button(st.stage_w, st.stage_h, st.orb_size, st.scale);
                            let min_c = orb_minimize_button(st.stage_w, st.stage_h, st.orb_size, st.scale);
                            let over_button = pt_in_circle(rel_x,rel_y,close_c) || pt_in_circle(rel_x,rel_y,min_c);
                            let over_orb = dist_orb <= base_r * 1.18;
                            recalled = recall_on_hover(st, over_orb && !over_button);
                            let in_corridor = st.close_btn_alpha > 0.05
                                && rel_x >= min_c.0 - min_c.2 - 4.0
                                && rel_x <= close_c.0 + close_c.2 + 4.0
                                && rel_y >= close_c.1 - close_c.2 - 4.0
                                && rel_y <= ocy;
                            let target_alpha = if over_orb || (st.close_btn_alpha > 0.05 && (over_button || in_corridor)) {
                                1.0f32
                            } else {
                                0.0f32
                            };
                            if st.close_btn_alpha < target_alpha {
                                st.close_btn_alpha = (st.close_btn_alpha + 0.22).min(target_alpha);
                            } else if st.close_btn_alpha > target_alpha {
                                st.close_btn_alpha = (st.close_btn_alpha - 0.14).max(target_alpha);
                            }
                            st.hovered_button = orb_button(st,rel_x,rel_y);

                            // Input pill: hidden by default; non-focus-stealing hover reveal + corridor + 1.2s auto-hide
                            let focused = GetFocus() == st.edit_hwnd;
                            let has_text = GetWindowTextLengthW(st.edit_hwnd) > 0;
                            let mut in_rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                            GetWindowRect(st.input_hwnd, &mut in_rc);
                            let over_input = st.input_visible
                                && cur.x >= in_rc.left
                                && cur.x < in_rc.right
                                && cur.y >= in_rc.top
                                && cur.y < in_rc.bottom;
                            let gap_corridor = st.input_visible
                                && cur.x >= in_rc.left
                                && cur.x < in_rc.right
                                && cur.y >= st.orb_y
                                && cur.y <= in_rc.bottom;

                            if !st.menu_open && !st.input_visible && (over_orb || st.pin_input || st.is_working || st.paused_task_prompt.is_some()) {
                                st.input_visible = true;
                                st.input_idle_since = None;
                                st.input_fade_alpha = 220.0;
                                show_input_pair = Some((st.input_hwnd, st.edit_host_hwnd));
                                input_alpha_val = Some(220);
                                repaint_pill = true;
                            }

                            if st.input_visible {
                                let keep_input = st.pin_input || st.paused_task_prompt.is_some() || st.pending_question.is_some()
                                    || over_orb
                                    || over_button
                                    || gap_corridor
                                    || over_input
                                    || focused
                                    || has_text
                                    || st.is_working
                                    || st.is_recording
                                    || st.is_transcribing
                                    || st.reply_visible
                                    || st.menu_open;
                                let next_active = over_input || focused || st.is_working || st.is_recording || st.is_transcribing;
                                let bc = send_btn_circle(st.input_w, st.input_h, st.scale);
                                let mc = mic_btn_circle(st.input_w, st.input_h, st.scale);
                                let next_send_hover = over_input
                                    && pt_in_circle((cur.x - in_rc.left) as f32, (cur.y - in_rc.top) as f32, bc);
                                let next_mic_hover = over_input
                                    && pt_in_circle((cur.x - in_rc.left) as f32, (cur.y - in_rc.top) as f32, mc);
                                let active_changed = next_active != st.input_active;
                                let hover_changed = next_send_hover != st.send_hovered || next_mic_hover != st.mic_hovered;
                                st.input_active = next_active;
                                st.send_hovered = next_send_hover;
                                if next_mic_hover && !st.mic_hovered && !st.is_recording && !st.is_transcribing
                                    && !st.answering && GetWindowTextLengthW(st.edit_hwnd)==0 {
                                    crate::speech::prewarm(st.state_root.clone());
                                }
                                st.mic_hovered = next_mic_hover;

                                if keep_input {
                                    st.input_idle_since = None;
                                    let target_a = f32::from(if next_active { INPUT_ACTIVE_ALPHA } else { INPUT_IDLE_ALPHA });
                                    if (st.input_fade_alpha - target_a).abs() > 1.0 || active_changed {
                                        st.input_fade_alpha = target_a;
                                        input_alpha_val = Some(target_a.round() as u8);
                                        repaint_pill = true;
                                    }
                                } else {
                                    let since = *st.input_idle_since.get_or_insert_with(Instant::now);
                                    if since.elapsed() >= Duration::from_millis(1200) {
                                        st.input_fade_alpha = (st.input_fade_alpha - 18.0).max(0.0);
                                        if st.input_fade_alpha <= 1.0 {
                                            st.input_visible = false;
                                            st.input_idle_since = None;
                                            st.input_active = false;
                                            st.send_hovered = false;
                                            hide_input_pair = Some((st.input_hwnd, st.edit_host_hwnd));
                                        } else {
                                            input_alpha_val = Some(st.input_fade_alpha.round() as u8);
                                            repaint_pill = true;
                                        }
                                    }
                                }
                                if active_changed || hover_changed {
                                    repaint_pill = true;
                                }
                            }

                            // Reply card: keep visible along the path from the orb to the input.
                            if st.reply_visible {
                                let mut rp_rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                                GetWindowRect(st.reply_hwnd, &mut rp_rc);
                                let over_rp = cur.x >= rp_rc.left
                                    && cur.x < rp_rc.right
                                    && cur.y >= rp_rc.top
                                    && cur.y < rp_rc.bottom;
                                let (quota_c, copy_c, close_c) = reply_micro_controls(st.reply_w, st.scale);
                                let lx = (cur.x - rp_rc.left) as f32;
                                let ly = (cur.y - rp_rc.top) as f32;
                                let prev_alpha = st.reply_chrome_alpha;
                                let target_chrome = if over_rp { 1.0f32 } else { 0.0f32 };
                                if st.reply_chrome_alpha < target_chrome {
                                    st.reply_chrome_alpha = (st.reply_chrome_alpha + 0.22).min(1.0);
                                } else if st.reply_chrome_alpha > target_chrome {
                                    st.reply_chrome_alpha = (st.reply_chrome_alpha - 0.16).max(0.0);
                                }
                                let next_quota = over_rp && st.reply_chrome_alpha > 0.15 && pt_in_circle(lx, ly, quota_c);
                                let next_copy = can_copy(st) && over_rp && st.reply_chrome_alpha > 0.15 && pt_in_circle(lx, ly, copy_c);
                                let next_close = over_rp && st.reply_chrome_alpha > 0.15 && pt_in_circle(lx, ly, close_c);
                                let mut need_rep_inv = (st.reply_chrome_alpha - prev_alpha).abs() > 0.005
                                    || next_quota != st.quota_hovered
                                    || next_copy != st.copy_hovered
                                    || next_close != st.reply_close_hovered;
                                if let Some(card)=st.card.as_mut() {
                                    let next=if over_rp { card.hit(lx as i32,ly as i32,st.scale) } else {None};
                                    need_rep_inv |= card.hover!=next;
                                    card.hover=next;
                                }
                                st.quota_hovered = next_quota;
                                st.copy_hovered = next_copy;
                                st.reply_close_hovered = next_close;

                                if let Some(cu) = st.copied_until {
                                    if Instant::now() >= cu {
                                        st.copied_until = None;
                                        need_rep_inv = true;
                                    }
                                }
                                if need_rep_inv {
                                    inv_reply_hwnd = Some(st.reply_hwnd);
                                }

                                // 5-second idle auto-fade
                                let keep_alive = over_orb || gap_corridor || over_rp || over_input || focused || st.is_working || st.menu_open || login_card(st).is_some();
                                if keep_alive {
                                    st.reply_shown_at = Some(Instant::now());
                                    if st.reply_fade_alpha < 236.0 {
                                        st.reply_fade_alpha = 236.0;
                                        reply_alpha_upd = Some((st.reply_hwnd, 236));
                                    }
                                } else if let Some(shown_at) = st.reply_shown_at {
                                    if shown_at.elapsed() >= Duration::from_secs(st.reply_auto_hide_secs) {
                                        st.reply_fade_alpha = (st.reply_fade_alpha - 13.0).max(0.0);
                                        if st.reply_fade_alpha <= 0.5 {
                                            st.reply_visible = false;
                                            st.reply_shown_at = None;
                                            st.reply_chrome_alpha = 0.0;
                                            hide_reply_hwnd = Some(st.reply_hwnd);
                                        } else {
                                            reply_alpha_upd = Some((st.reply_hwnd, st.reply_fade_alpha.round() as u8));
                                        }
                                    }
                                }
                            }

                            let active = st.is_working || st.dragging || st.poke_at.is_some()
                                || st.paused_task_prompt.is_some() || st.close_btn_alpha > 0.0
                                || st.reply_visible || over_input || focused
                                || (st.input_visible && !st.pin_input && !has_text);
                            let period = animation_period_ms(active, setup_idle(st));
                            if st.anim_period_ms != period && SetTimer(hwnd, TIMER_ANIM, period, None) != 0 {
                                st.anim_period_ms = period;
                            }
                            paint_orb(st);
                        }
                    }
                });
                for h in topmost_handles {
                    SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
                if let Some(alpha) = input_alpha_val {
                    HUD_STATE.with(|cell| {
                        if let Ok(b) = cell.try_borrow() {
                            if let Some(st) = b.as_ref() {
                                SetLayeredWindowAttributes(st.edit_host_hwnd, 0, alpha, LWA_ALPHA);
                            }
                        }
                    });
                }
                if repaint_pill {
                    HUD_STATE.with(|cell| {
                        if let Ok(b) = cell.try_borrow() {
                            if let Some(st) = b.as_ref() {
                                paint_input_pill_layered(st);
                            }
                        }
                    });
                }
                if let Some((ih, eh)) = show_input_pair {
                    ShowWindow(ih, SW_SHOWNOACTIVATE);
                    ShowWindow(eh, SW_SHOWNOACTIVATE);
                }
                if let Some((ih, eh)) = hide_input_pair {
                    ShowWindow(eh, SW_HIDE);
                    ShowWindow(ih, SW_HIDE);
                }
                if let Some(layout) = recalled {
                    let rp = layout.reply_hwnd;
                    apply_layout(layout);
                    paint_reply_card_now();
                    if !minimized() { ShowWindow(rp, SW_SHOWNOACTIVATE); }
                } else if reply_alpha_upd.is_some() || inv_reply_hwnd.is_some() {
                    paint_reply_card_now();
                }
                if let Some(rh) = hide_reply_hwnd {
                    ShowWindow(rh, SW_HIDE);
                }
                0
            }
            WM_SETCURSOR => {
                let hovered = HUD_STATE.with(|c| {
                    c.try_borrow().ok().and_then(|b| b.as_ref().map(|s| s.hovered_button.is_some())).unwrap_or(false)
                });
                let cur = LoadCursorW(std::ptr::null_mut(), if hovered { IDC_HAND } else { IDC_ARROW });
                SetCursor(cur);
                1
            }
            WM_HOTKEY => {
                if !(1..=6).contains(&wparam) || !HUD_STATE.with(|cell|cell.try_borrow().is_ok_and(|b|b.as_ref().is_some_and(|s|s.active_keys & (1u8<<wparam)!=0))) {return 0;}
                if wparam as i32 == HOTKEY_TOGGLE {
                    if minimized() {restore_hud()} else {minimize_hud()}
                    return 0;
                }
                if minimized() {return 0;}
                if wparam==5 {
                    if let Some(key)=HUD_STATE.with(|c|c.try_borrow().ok()?.as_ref()?.push_key){start_voice(Some(key),false);}
                    return 0;
                }
                if wparam==6 {begin_ask(6);return 0;}
                if matches!(wparam,3|4) {
                    begin_ask(wparam);
                    return 0;
                }
                if wparam == 2 {
                    if HUD_STATE.with(|c| {
                        c.try_borrow().is_ok_and(|b| {
                            b.as_ref().is_some_and(|s| s.paused_task_prompt.is_some())
                        })
                    }) {
                        start_turn("继续".into(), true);
                    }
                    return 0;
                }
                0
            }
            WM_LBUTTONDOWN => {
                let mut cur = POINT { x: 0, y: 0 };
                GetCursorPos(&mut cur);
                HUD_STATE.with(|cell| {
                    let Ok(mut state) = cell.try_borrow_mut() else {
                        return;
                    };
                    if let Some(st) = state.as_mut() {
                        if st.minimized {return;}
                        st.pressed_button = orb_button(st,lparam as i16 as f32,(lparam>>16) as i16 as f32);
                        if st.pressed_button.is_some() {
                            st.dragging = false;
                            return;
                        }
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
                place_orb(Some(cur));
                0
            }
            WM_LBUTTONUP => {
                ReleaseCapture();
                enum UpAction {
                    None,
                    Minimize,
                    Quit,
                    LayoutOnly(LayoutSnapshot),
                    Open(Option<std::path::PathBuf>),
                    ResumePaused(String),
                }
                let action = HUD_STATE.with(|cell| {
                    let Ok(mut b) = cell.try_borrow_mut() else {
                        return UpAction::None;
                    };
                    let Some(st) = b.as_mut() else {
                        return UpAction::None;
                    };
                    let x=lparam as i16 as f32;
                    let y=(lparam>>16) as i16 as f32;
                    if let Some(pressed) = st.pressed_button.take() {
                        if orb_button(st,x,y)!=Some(pressed) {return UpAction::None}
                        return match pressed {
                            OrbButton::Minimize=>UpAction::Minimize,
                            OrbButton::Close=>UpAction::Quit,
                        }
                    }
                    if !st.dragging {return UpAction::None}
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
                        let idle = !st.is_working && !st.is_stopped;
                        if idle && st.paused_task_prompt.is_some() {
                            return UpAction::ResumePaused("继续".into());
                        }
                        let check = idle && st.standalone && !st.is_recording && !st.is_transcribing;
                        UpAction::Open(check.then(|| st.state_root.clone()))
                    }
                });
                // Perform all windowing/focus calls strictly AFTER releasing HUD_STATE borrow_mut()!
                match action {
                    UpAction::None => {}
                    UpAction::Minimize => minimize_hud(),
                    UpAction::Quit => request_shutdown(),
                    UpAction::LayoutOnly(snap) => apply_layout(snap),
                    UpAction::Open(root) => {
                        if root.is_some_and(|p| crate::console::welcome_if_needed(&p, hwnd as isize)) {
                            return 0;
                        }
                        let focus = HUD_STATE.with(|c| {
                            let mut b = c.try_borrow_mut().ok()?;
                            let st = b.as_mut()?;
                            st.input_visible = true;
                            Some((compute_layout(st), st.input_hwnd, st.edit_hwnd))
                        });
                        if let Some((snap, input, edit)) = focus {
                            apply_layout(snap);
                            show_focused_input(input, snap.edit_host_hwnd, edit);
                        }
                    }
                    UpAction::ResumePaused(resume_prompt) => {
                        start_turn(resume_prompt, true);
                    }
                }
                0
            }
            WM_RBUTTONUP => {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                let payload = HUD_STATE.with(|cell| {
                    let b = cell.try_borrow().ok()?;
                    let st = b.as_ref()?;
                    let current = load_prefs(&st.state_root);
                    Some((
                        PanelOpenSnapshot {
                            state_root: st.state_root.clone(),
                            orb_hwnd_raw: st.orb_hwnd as isize,
                            anchor_x: pt.x,
                            anchor_y: pt.y,
                            work_area: (st.display.left,st.display.top,st.display.right,st.display.bottom),
                            scale: st.scale,
                            dark_mode: st.dark_mode,
                            control_mode: current.control_mode,
                            pin_input: st.pin_input,
                            is_stopped: st.is_stopped,
                            paused_task_present: st.paused_task_prompt.is_some() || st.is_working,
                            working: st.is_working,
                            english: st.lang.starts_with("en"),
                        },
                        st.panel_cmd_queue.clone(),
                    ))
                });
                if let Some((snap, q)) = payload {
                    open_or_toggle_panel(snap, q);
                    HUD_STATE.with(|cell| {
                        if let Ok(mut b) = cell.try_borrow_mut() {
                            if let Some(st) = b.as_mut() {
                                st.menu_open = is_panel_open();
                            }
                        }
                    });
                }
                0
            }
            m if m == WM_PANEL_CMD => {
                let (cmds, root) = HUD_STATE.with(|cell| {
                    cell.try_borrow()
                        .ok()
                        .and_then(|b| {
                            let st = b.as_ref()?;
                            let list = st
                                .panel_cmd_queue
                                .lock()
                                .ok()
                                .map(|mut q| q.drain(..).collect::<Vec<_>>())
                                .unwrap_or_default();
                            Some((list, st.state_root.clone()))
                        })
                        .unwrap_or_default()
                });
                let set_pref = |k: &str, v: &str| {
                    let mut patch = Map::new();
                    patch.insert(k.to_string(), json!(v));
                    let _ = save_prefs_patch(&root, &patch);
                };
                for cmd in cmds {
                    match cmd {
                        PanelCommand::ResumePaused => {
                            let running = HUD_STATE.with(|c| {
                                c.try_borrow().ok().and_then(|b| {
                                    b.as_ref()
                                        .filter(|st| {
                                            st.is_working || st.paused_task_prompt.is_some()
                                        })
                                        .map(|st| st.is_working)
                                })
                            });
                            if running == Some(true) {
                                submit_prompt("暂停".into());
                            } else if running == Some(false) {
                                submit_prompt("继续".into());
                            }
                        }
                        PanelCommand::AskPoint => begin_ask(5),
                        PanelCommand::AskMotion => begin_ask(7),
                        PanelCommand::Standby => {
                            let en=load_prefs(&root).lang.starts_with("en");
                            let number=HUD_STATE.with(|c|{
                                let b=c.try_borrow().ok()?;
                                let st=b.as_ref()?;
                                let mut buf=[0u16;16];
                                let n=GetWindowTextW(st.edit_hwnd,buf.as_mut_ptr(),16);
                                String::from_utf16_lossy(&buf[..n.max(0)as usize]).trim().parse::<i32>().ok()
                            });
                            crate::standby::menu(hwnd,en,crate::safety::KillSwitch::new(&root),number,&root);
                        }
                        PanelCommand::AskRegion => begin_ask(4),
                        PanelCommand::SetControlMode(m) => {
                            crate::guidance::dismiss();
                            set_pref("control_mode", &m);
                        }
                        PanelCommand::OpenAdvancedConsole => {
                            let rt = root.clone();
                            let owner = hwnd as isize;
                            std::thread::spawn(move || {
                                let _ = crate::console::open_console_for_owner(&rt, owner);
                            });
                        }
                        PanelCommand::TogglePinInput => {
                            let show_ih = HUD_STATE.with(|cell| {
                                let mut b = cell.try_borrow_mut().ok()?;
                                let st = b.as_mut()?;
                                let next_pin = !st.pin_input;
                                st.pin_input = next_pin;
                                let mut patch = Map::new();
                                patch.insert("pin_input".to_string(), json!(next_pin));
                                let _ = save_prefs_patch(&root, &patch);
                                if next_pin {
                                    st.input_visible = true;
                                    st.input_idle_since = None;
                                    st.input_fade_alpha = f32::from(INPUT_IDLE_ALPHA);
                                    Some(st.input_hwnd)
                                } else {
                                    None
                                }
                            });
                            if let Some(ih) = show_ih.filter(|_| !minimized()) {
                                HUD_STATE.with(|cell| {
                                    if let Ok(b) = cell.try_borrow() {
                                        if let Some(st) = b.as_ref() {
                                            SetLayeredWindowAttributes(st.edit_host_hwnd, 0, INPUT_IDLE_ALPHA, LWA_ALPHA);
                                            paint_input_pill_layered(st);
                                            ShowWindow(ih, SW_SHOWNOACTIVATE);
                                            ShowWindow(st.edit_host_hwnd, SW_SHOWNOACTIVATE);
                                        }
                                    }
                                });
                            }
                        }
                        PanelCommand::Minimize => minimize_hud(),
                        PanelCommand::ToggleTheme => {
                            let next_dark = HUD_STATE.with(|cell| {
                                let mut b = cell.try_borrow_mut().ok()?;
                                let st = b.as_mut()?;
                                let nd = !st.dark_mode;
                                st.dark_mode = nd;
                                refresh_theme_brushes(st);
                                paint_orb(st);
                                Some(nd)
                            });
                            if let Some(nd) = next_dark {
                                set_pref("theme", if nd { "dark" } else { "light" });
                            }
                        }
                        PanelCommand::ChatHistory | PanelCommand::CopyAgentConnect | PanelCommand::OpenWorkEdge => {
                            let history = matches!(cmd, PanelCommand::ChatHistory);
                            let body = if history {
                                let Some(text) = HUD_STATE.with(|cell| {
                                    let mut b = cell.try_borrow_mut().ok()?;
                                    let st = b.as_mut()?;
                                    Some(open_index(st, ""))
                                }) else { continue; };
                                text
                            } else if matches!(cmd, PanelCommand::OpenWorkEdge) {
                                let res = launch_clean_edge(&root, "about:blank", crate::cdp::DEFAULT_CDP_PORT);
                                if res["ok"] == true {
                                    continue;
                                }
                                res["message"].as_str().unwrap_or("Edge").to_owned()
                            } else {
                                let exe = std::env::current_exe().unwrap_or_else(|_| "bob-pilot.exe".into());
                                let prompt = crate::mcp::build_agent_handoff_prompt(&root, &exe);
                                let _ = stage_draft_to_clipboard(&prompt);
                                "已复制 AI 接入指令到剪贴板：直接粘贴给 Antigravity / Codex / Claude / DSH，对方会自动读取规范并完成 MCP 接入。".to_string()
                            };
                            let info = HUD_STATE.with(|cell| {
                                let mut b = cell.try_borrow_mut().ok()?;
                                let st = b.as_mut()?;
                                if !history {st.card=None;}
                                st.history_view = history;
                                st.login_press = None;
                                st.last_reply_text = body.clone();
                                st.reply_scroll_y = 0;
                                st.reply_chrome_alpha = 0.0;
                                st.reply_fade_alpha = 236.0;
                                st.reply_auto_hide_secs = if history { 90 } else { 5 };
                                st.reply_shown_at = Some(Instant::now());
                                st.reply_visible = true;
                                Some((st.reply_hwnd, st.font_ui, st.reply_w, st.scale))
                            });
                            if let Some((rp_hwnd, font_ui, reply_w, scale)) = info {
                                let (content_h, card_h) = measure_reply_metrics(rp_hwnd, font_ui, &body, reply_w, scale);
                                let snap = HUD_STATE.with(|cell| {
                                    let mut b = cell.try_borrow_mut().ok()?;
                                    let st = b.as_mut()?;
                                    st.reply_content_h = content_h;
                                    st.reply_h = card_h + login_footer(st);
                                    measure_card(st);
                                    Some(compute_layout(st))
                                });
                                if let Some(s) = snap {
                                    apply_reply_region(rp_hwnd, reply_w, card_h, scale);
                                    apply_layout(s);
                                }
                                paint_reply_card_now();
                                if !minimized() {ShowWindow(rp_hwnd, SW_SHOWNOACTIVATE);}
                            }
                        }
                        PanelCommand::ClearHistory => {
                            let hide_rp = HUD_STATE.with(|cell| {
                                let mut b = cell.try_borrow_mut().ok()?;
                                let st = b.as_mut()?;
                                if crate::state::clear_recent_chat(&root).is_err() {
                                    if let Ok(mut q)=st.event_queue.lock() {
                                        q.push_back(HudUiEvent::LocalNotice(if st.lang.starts_with("en") {"Could not clear history."}else{"清空失败，请稍后重试。"}.into()));
                                    }
                                    PostMessageW(st.orb_hwnd,WM_HUD_EVENT,0,0);
                                    return None;
                                }
                                st.debug_history=debug_history::History::open(&root);
                                st.last_result = None;
                                st.card = None;
                                st.history_view = false;
                                st.last_reply_text.clear();
                                st.paused_task_prompt = None;
                                st.reply_visible = false;
                                Some(st.reply_hwnd)
                            });
                            if let Some(rp) = hide_rp {
                                ShowWindow(rp, SW_HIDE);
                            }
                        }
                        PanelCommand::ToggleKillSwitch => {
                            let ks = KillSwitch::new(&root);
                            if ks.is_triggered() {
                                let _ = ks.reset();
                            } else {
                                let _ = ks.trigger("hud_panel_stop");
                                submit_prompt("stop".into());
                            }
                        }
                        PanelCommand::Quit => request_shutdown(),
                    }
                }
                0
            }
            WM_DESTROY => {
                crate::standby::stop();
                close_panel();
                release_shortcuts(hwnd);
                HUD_STATE.with(|cell| {
                    let Ok(mut state) = cell.try_borrow_mut() else {
                        return;
                    };
                    if let Some(st) = state.as_mut() {
                        if !st.bg_brush.is_null() {
                            DeleteObject(st.bg_brush);
                            st.bg_brush = std::ptr::null_mut();
                        }
                        if !st.card_brush.is_null() {
                            DeleteObject(st.card_brush);
                            st.card_brush = std::ptr::null_mut();
                        }
                        if !st.font_question.is_null() {
                            DeleteObject(st.font_question);
                            st.font_question = std::ptr::null_mut();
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
                request_shutdown();
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    ensure_dpi_aware();
    let metrics = get_screen_metrics();
    let prefs = load_prefs(&state_root);
    let primary = HudDisplay {left:0,top:0,right:metrics.primary_width,bottom:metrics.primary_height,
        dpi:(metrics.scale.max(1.0)*96.0).round() as u32};
    let display = nearest_display(prefs.x.unwrap_or(0),prefs.y.unwrap_or(0),primary);
    let scale = display.scale();
    let (orb_size,stage_w,stage_h,input_w,input_h) = dimensions(scale);
    let reply_w = input_w;
    let reply_h = (250.0 * scale).round() as i32;
    let (orb_x,orb_y) = display.clamp(
        prefs.x.unwrap_or(metrics.primary_width-stage_w as i32-120),
        prefs.y.unwrap_or(metrics.primary_height-stage_h as i32-140),
        stage_w as i32,stage_h as i32+input_h+(6.0*scale).round() as i32,0);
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
            hIcon: window_icon(),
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
            hIcon: window_icon(),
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
            hIcon: window_icon(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls_rp.as_ptr(),
        });

        let orb_hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls_orb.as_ptr(),
            wide("BobPilot").as_ptr(),
            WS_POPUP | windows_sys::Win32::UI::WindowsAndMessaging::WS_MINIMIZEBOX,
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
        let cls_eh = wide("BobPilotEditHostRs");
        RegisterClassW(&WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(edit_host_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: window_icon(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls_eh.as_ptr(),
        });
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

        let font_ui = hud_font(15.0, scale, 400);
        let font_small = hud_font(12.0, scale, 400);

        let (edit_left, edit_top, edit_w, edit_h) = edit_rect(input_w, input_h, scale);
        let edit_host_hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls_eh.as_ptr(),
            wide("BobPilot Edit Host").as_ptr(),
            WS_POPUP,
            orb_x + edit_left,
            orb_y + stage_h as i32 + 6 + edit_top,
            edit_w,
            edit_h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        SetLayeredWindowAttributes(edit_host_hwnd, 0, INPUT_IDLE_ALPHA, LWA_ALPHA);

        let edit_hwnd = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            wide("").as_ptr(),
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            0,
            0,
            edit_w,
            edit_h,
            edit_host_hwnd,
            ID_EDIT_INPUT as _,
            hinst,
            std::ptr::null(),
        );
        SendMessageW(edit_hwnd, WM_SETFONT, font_ui as usize, 1);

        let old_edit_proc = SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, edit_subclass_proc as *const () as isize);
        OLD_EDIT_PROC.with(|c| c.set(old_edit_proc));

        let _ = ensure_default_agents_md(&state_root);
        let init_history = debug_history::History::open(&state_root);
        let pin_input = prefs.pin_input;
        let init_budget = read_budget_status(&state_root);
        let init_spend = init_budget.get("monthly_spend_usd").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let init_cap = init_budget.get("monthly_hard_stop_usd").and_then(|v| v.as_f64()).unwrap_or(95.0);

        let load_root=state_root.clone();
        let standalone = smoke_exit_ms.is_none();
        let first_open = standalone && crate::model_catalog::ensure_starter(&state_root).unwrap_or(true);
        let init_state = HudState {
            config_stamp: config_stamp(&state_root),
            needs_setup: standalone && crate::console::needs_setup(&state_root),
            reopen,
            standalone,
            state_root,
            is_stopped: ks.is_triggered(),
            ks,
            scale,
            display,
            orb_hwnd,
            input_hwnd,
            edit_host_hwnd,
            edit_hwnd,
            reply_hwnd,
            orb_size,
            stage_w,
            stage_h,
            input_w,
            input_h,
            edit_left,
            edit_top,
            edit_w,
            edit_h,
            reply_w,
            reply_h: (64.0 * scale).round() as i32,
            reply_content_h: 0,
            reply_scroll_y: 0,
            orb_x,
            orb_y,
            dragging: false,
            drag_moved: false,
            drag_down_pt: POINT { x: 0, y: 0 },
            drag_win_pt: POINT { x: orb_x, y: orb_y },
            pressed_button: None,
            close_btn_alpha: 0.0,
            hovered_button: None,
            input_active: false,
            send_hovered: false,
            mic_hovered: false,
            lang: prefs.lang.clone(),
            voice_level: 0,
            voice_heard: false,
            voice_preview: String::new(),
            voice_press: None, voice_point: false, voice_hold_task: false,voice_was_working:false,
            voice_shortcut:false, deferred_question: None,
            push_key: prefs.push_key.bytes().next(),
            mouse_only:prefs.mouse_only,
            active_keys:0,
            point_key: prefs.ask_key.bytes().next(),
            is_recording: false,
            is_transcribing: false,
            voice_stop_flag: None,
            voice_cancel_flag: None,
            reply_chrome_alpha: 0.0,
            quota_hovered: false,
            copy_hovered: false,
            reply_close_hovered: false,
            copied_until: None,
            reply_shown_at: None,
            reply_auto_hide_secs: 5,
            reply_fade_alpha: 236.0,
            last_model: String::new(),
            quota_spend_usd: init_spend,
            quota_cap_usd: init_cap,
            menu_open: false,
            poke_at: None,
            last_sim_t: 0.0,
            last_frame: Instant::now(),
            anim_period_ms: 33,
            dark_mode,
            minimized: false,
            pin_input,
            input_visible: pin_input,
            input_idle_since: None,
            input_fade_alpha: f32::from(INPUT_IDLE_ALPHA),
            reply_visible: false,
            is_working: false,
            request_seq: init_history.last_seq(),
            cancel_flag: None,
            steer_queue: Arc::new(Mutex::new(VecDeque::new())),
            working_text: String::new(),
            last_reply_text: String::new(),
            last_result: None,
            orb_hovered: false,
            #[cfg(test)]
            test_pointer: None,
            debug_history: init_history,
            history_view: false,
            card: None,
            font_question: hud_font(16., scale, 600),
            current_prompt: String::new(),
            selecting: None, pending_question: None, answering: false,
            session: Default::default(),
            login_press: None,
            paused_task_prompt: None,
            checkpoint: None,
            event_queue: Arc::new(Mutex::new(VecDeque::new())),
            panel_cmd_queue: Arc::new(Mutex::new(VecDeque::new())),
            pixel_buf: vec![0u8; (stage_w * stage_h * 4) as usize],
            bg_brush: std::ptr::null_mut(),
            card_brush: std::ptr::null_mut(),
            font_ui,
            font_small,
        };

        // Store HUD_STATE BEFORE any painting or ShowWindow so WM_PAINT/WM_ERASEBKGND never see None.
        HUD_STATE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                *b = Some(init_state);
            }
        });
        let init_layout = HUD_STATE.with(|cell| {
            let mut b = cell.try_borrow_mut().ok()?;
            let st = b.as_mut()?;
            refresh_theme_brushes(st);
            apply_window_regions(st);
            paint_orb(st);
            Some(compute_layout(st))
        });
        // The EDIT fills a transparent hole in the capsule. Capture the whole
        // pair by default. Window exclusion is a local, explicit user choice.
        if let Some(snap) = init_layout {
            apply_layout(snap);
        }
        ShowWindow(orb_hwnd, SW_SHOWNOACTIVATE);
        if pin_input {
            ShowWindow(input_hwnd, SW_SHOWNOACTIVATE);
            ShowWindow(edit_host_hwnd, SW_SHOWNOACTIVATE);
            InvalidateRect(edit_hwnd, std::ptr::null(), 1);
            UpdateWindow(edit_hwnd);
        }

        let active_keys = set_shortcuts(orb_hwnd, &prefs, &load_root);
        HUD_STATE.with(|cell| {
            if let Ok(mut state)=cell.try_borrow_mut() {
                if let Some(st)=state.as_mut(){st.active_keys=active_keys;}
            }
        });
        SetTimer(orb_hwnd, TIMER_ANIM, 33, None);
        SetTimer(orb_hwnd, TIMER_SYNC, 400, None);
        #[cfg(test)]
        if std::env::var_os("BP_TEST_HISTORY").is_some() && smoke_exit_ms.is_some() {
            let command = |cmd| {
                HUD_STATE.with(|c| c.borrow().as_ref().unwrap().panel_cmd_queue.lock().unwrap().push_back(cmd));
                SendMessageW(orb_hwnd, WM_PANEL_CMD, 0, 0);
            };
            HUD_STATE.with(|c| {
                let mut b = c.borrow_mut();
                let st = b.as_mut().unwrap();
                let mut reply = crate::brain::handoff_reply(false);
                reply.reply.push_str(" (anchor_unavailable)");
                let seq = st.request_seq;
                st.debug_history.begin(seq, "fixture-query", false);
                let mut q = st.event_queue.lock().unwrap();
                for _ in 0..12 {
                    q.push_back(HudUiEvent::Trace {seq, step: debug_history::Step::new("desktop_list_windows", "ok")});
                }
                q.push_back(HudUiEvent::Finished {seq, reply, exchange: Default::default()});
            });
            SendMessageW(orb_hwnd, WM_HUD_EVENT, 0, 0);
            command(PanelCommand::ChatHistory);
            assert_ne!(IsWindowVisible(reply_hwnd), 0);
            HUD_STATE.with(|c| {
                let mut b = c.borrow_mut();
                let st = b.as_mut().unwrap();
                assert!(st.history_view && st.last_result.is_none());
                assert!(st.card.as_ref().unwrap().is_index());
                assert!(st.last_reply_text.is_empty());
                assert!(!st.last_reply_text.contains("anchor_unavailable"));
                assert!(!st.last_reply_text.contains("desktop_list_windows"));
                let persisted = debug_history::History::open(&st.state_root);
                let log = persisted.diagnostics();
                assert!(log.contains("anchor_unavailable") && log.contains("desktop_list_windows · ok"));
                assert!(!log.contains("fixture-query"));
                st.request_seq += 1;
                let seq = st.request_seq;
                st.debug_history.begin(seq, "请帮我检查本周三个项目的进展", false);
                let mut reply = crate::brain::handoff_reply(false);
                reply.ok = true;
                reply.paused_for_user = false;
                reply.status = "ok".into();
                reply.reply = format!("合成回答\n\n计划中的三个项目有两个已经完成。\n\n1. 整理会议纪要\n2. 确认明天的安排\n3. 复核表格中的结果\n{}", "fixture-answer\n".repeat(45));
                st.event_queue.lock().unwrap().push_back(HudUiEvent::Finished {seq, reply, exchange: Default::default()});
            });
            SendMessageW(orb_hwnd, WM_HUD_EVENT, 0, 0);
            let tick = |hover: bool, expire: bool| {
                HUD_STATE.with(|c| {
                    let mut b = c.borrow_mut();
                    let st = b.as_mut().unwrap();
                    let (x,y) = orb_center(st.stage_w,st.stage_h,st.orb_size);
                    st.test_pointer = Some(if hover {
                        POINT {x:st.orb_x+x as i32,y:st.orb_y+y as i32}
                    } else { POINT {x:st.orb_x-4096,y:st.orb_y-4096} });
                    if expire {
                        st.reply_shown_at = Some(Instant::now()-Duration::from_secs(120));
                        st.reply_fade_alpha = 1.;
                    }
                });
                SendMessageW(orb_hwnd, WM_TIMER, TIMER_ANIM, 0);
            };
            tick(false,true);
            assert_eq!(IsWindowVisible(reply_hwnd),0);
            let before = windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
            tick(true,false);
            assert_ne!(IsWindowVisible(input_hwnd),0);
            assert_ne!(IsWindowVisible(reply_hwnd),0);
            assert_eq!(before, windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow());
            tick(true,true);
            assert_ne!(IsWindowVisible(reply_hwnd),0);
            SendMessageW(reply_hwnd, WM_MOUSEWHEEL, ((-120i16 as u16) as usize)<<16, 0);
            HUD_STATE.with(|c| assert!(c.borrow().as_ref().unwrap().reply_scroll_y > 0));
            SendMessageW(edit_hwnd, WM_KEYDOWN, 0x1B, 0);
            tick(true,false);
            assert_eq!(IsWindowVisible(reply_hwnd),0);
            command(PanelCommand::ChatHistory);
            tick(false,true);
            tick(true,false);
            HUD_STATE.with(|c| {
                let b=c.borrow();
                let st=b.as_ref().unwrap();
                assert!(st.reply_visible && !st.history_view);
                assert_eq!(st.last_reply_text, format!("合成回答\n\n计划中的三个项目有两个已经完成。\n\n1. 整理会议纪要\n2. 确认明天的安排\n3. 复核表格中的结果\n{}", "fixture-answer\n".repeat(45)));
            });
            let click = |x:i32,y:i32| {
                let point = ((y as f32 * scale).round() as isize)<<16 | (x as f32 * scale).round() as isize;
                SendMessageW(reply_hwnd,WM_LBUTTONDOWN,1,point);
                SendMessageW(reply_hwnd,WM_LBUTTONUP,0,point);
            };
            click(54,238);
            HUD_STATE.with(|c| {
                let b=c.borrow();
                let st=b.as_ref().unwrap();
                assert_eq!(st.card.as_ref().unwrap().entry().unwrap().question,"fixture-query");
                assert_eq!(st.reply_scroll_y,0);
                assert!(!st.last_reply_text.contains("desktop_list_windows"));
            });
            click(302,238);
            click(175,238);
            HUD_STATE.with(|c| assert!(c.borrow().as_ref().unwrap().card.as_ref().unwrap().is_index()));
            click(122,55);
            HUD_STATE.with(|c| assert!(c.borrow().as_ref().unwrap().last_reply_text.contains("fixture-answer")));
            HUD_STATE.with(|c| {
                let mut b=c.borrow_mut();
                let st=b.as_mut().unwrap();
                st.debug_history=debug_history::History::open(&st.state_root);
                st.last_result=None;
                st.card=None;
                st.last_reply_text.clear();
                st.reply_visible=false;
            });
            tick(false,false);
            tick(true,false);
            HUD_STATE.with(|c| {
                let b=c.borrow();
                let st=b.as_ref().unwrap();
                assert!(st.last_result.is_none() && st.reply_visible && st.last_reply_text.contains("fixture-answer"));
            });
            // Drive the same event queue as a real mixed read. The header owns
            // the warning, including after reopening the encrypted history.
            HUD_STATE.with(|c| {
                let mut b = c.borrow_mut();
                let st = b.as_mut().unwrap();
                st.request_seq += 1;
                let seq = st.request_seq;
                st.debug_history.begin(seq, "fixture-read", false);
                let mut reply = crate::brain::handoff_reply(false);
                reply.ok = false;
                reply.paused_for_user = false;
                reply.status = "incomplete_after_tool_error".into();
                reply.reply = "Check result\n• desktop_inspect_html: uia_error\n\nModel response (unverified)\nVisible page".into();
                let mut q = st.event_queue.lock().unwrap();
                for (name, status) in [("desktop_inspect_html", "uia_error"), ("desktop_capture_window", "ok")] {
                    reply.steps.push(name.into());
                    q.push_back(HudUiEvent::Trace {seq, step: debug_history::Step::new(name, status)});
                }
                q.push_back(HudUiEvent::Finished {seq, reply, exchange: Default::default()});
            });
            SendMessageW(orb_hwnd, WM_HUD_EVENT, 0, 0);
            HUD_STATE.with(|c| {
                let b = c.borrow();
                let st = b.as_ref().unwrap();
                assert_eq!(st.last_reply_text, "Visible page");
                assert!(!st.last_result.as_ref().unwrap().ok);
                let card = st.card.as_ref().unwrap();
                assert!(matches!(card.entry().unwrap().state, "部分内容待核实" | "Partly unverified"));
                let saved = debug_history::History::open(&st.state_root);
                assert_eq!(card.body(&saved), st.last_reply_text);
                assert!(saved.diagnostics().contains("uia_error"));
            });
            command(PanelCommand::ClearHistory);
            tick(false,false);
            tick(true,false);
            assert_eq!(IsWindowVisible(reply_hwnd), 0);
            command(PanelCommand::ChatHistory);
            HUD_STATE.with(|c| assert!(!c.borrow().as_ref().unwrap().last_reply_text.contains("fixture-query")));
        }
        #[cfg(test)]
        if let Ok(points) = std::env::var("BP_TEST_DISPLAYS") {
            use windows_sys::Win32::UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::WindowFromPoint};
            let windows = [orb_hwnd, input_hwnd, edit_host_hwnd, reply_hwnd];
            for pair in points.split(';') {
                let (x,y)=pair.split_once(',').unwrap();
                let pt=POINT{x:x.parse().unwrap(), y:y.parse().unwrap()};
                HUD_STATE.with(|c|{
                    let mut b=c.try_borrow_mut().unwrap();
                    let s=b.as_mut().unwrap();
                    s.last_reply_text="Fixture: 2025. Display and clipping check.".into();
                    s.reply_visible=true;
                    s.dragging=true;
                    s.drag_down_pt=POINT{x:0,y:0};
                    s.drag_win_pt=POINT{x:0,y:0};
                    (s.reply_content_h,s.reply_h)=measure_reply_metrics(s.reply_hwnd,s.font_ui,&s.last_reply_text,s.reply_w,s.scale);
                });
                place_orb(Some(pt));
                let area=HUD_STATE.with(|c|{
                    let mut b=c.try_borrow_mut().unwrap();
                    let s=b.as_mut().unwrap();
                    s.dragging=false;
                    s.display
                });
                paint_reply_card_now();
                ShowWindow(reply_hwnd,SW_SHOWNOACTIVATE);
                assert!(pt.x>=area.left && pt.x<area.right && pt.y>=area.top && pt.y<area.bottom);
                let mut r=std::mem::zeroed();
                for h in windows {
                    assert_ne!(GetWindowRect(h,&mut r),0);
                    assert_eq!(GetDpiForWindow(h),area.dpi);
                    assert!(r.left>=area.left && r.top>=area.top && r.right<=area.right && r.bottom<=area.bottom);
                    let mut affinity=0;
                    if windows_sys::Win32::UI::WindowsAndMessaging::GetWindowDisplayAffinity(h,&mut affinity)!=0 {
                        assert_eq!(affinity,0);
                    }
                }
                let at=|x,y|WindowFromPoint(POINT{x,y})==reply_hwnd;
                assert!(at((r.left+r.right)/2,(r.top+r.bottom)/2));
                assert!(!at(r.left,r.top) && !at(r.right-1,r.top) && !at(r.left,r.bottom-1) && !at(r.right-1,r.bottom-1));
                println!("dpi={} reply={}x{} corners clear",area.dpi,r.right-r.left,r.bottom-r.top);
                use windows_sys::Win32::UI::WindowsAndMessaging::{PeekMessageW,PM_REMOVE,WM_SYSCOMMAND,SC_RESTORE};
                SetWindowTextW(edit_hwnd,wide("Demo 2025").as_ptr());
                let (pos,quit)=HUD_STATE.with(|c| {
                    let mut b=c.try_borrow_mut().unwrap();
                    let s=b.as_mut().unwrap();
                    s.close_btn_alpha=1.;
                    paint_orb(s);
                    let pack=|(x,y,_):(f32,f32,f32)| x.round() as isize | ((y.round() as isize)<<16);
                    (pack(orb_minimize_button(s.stage_w,s.stage_h,s.orb_size,s.scale)),
                     pack(orb_close_button(s.stage_w,s.stage_h,s.orb_size,s.scale)))
                });
                // Only our test HWND receives client messages. No global mouse or keyboard events.
                SendMessageW(orb_hwnd,WM_LBUTTONDOWN,1,pos);
                SendMessageW(orb_hwnd,WM_LBUTTONUP,0,quit);
                assert!(!minimized() && IsIconic(orb_hwnd)==0);
                SendMessageW(orb_hwnd,WM_LBUTTONDOWN,1,pos);
                SendMessageW(orb_hwnd,WM_LBUTTONUP,0,pos);
                assert!(minimized() && IsIconic(orb_hwnd)!=0);
                assert_ne!(GetWindowLongPtrW(orb_hwnd,GWL_EXSTYLE) as u32 & WS_EX_APPWINDOW,0);
                SendMessageW(orb_hwnd,WM_TIMER,TIMER_SYNC,0);
                SendMessageW(orb_hwnd,WM_TIMER,TIMER_ANIM,0);
                assert!(windows[1..].iter().all(|&h|IsWindowVisible(h)==0));
                SendMessageW(orb_hwnd,WM_SYSCOMMAND,SC_RESTORE as usize,0);
                let mut evt=std::mem::zeroed();
                while PeekMessageW(&mut evt,orb_hwnd,WM_HUD_RESTORE,WM_HUD_RESTORE,PM_REMOVE)!=0 {
                    DispatchMessageW(&evt);
                }
                assert!(!minimized() && IsIconic(orb_hwnd)==0);
                assert!(windows.iter().all(|&h|IsWindowVisible(h)!=0));
                assert_ne!(GetWindowLongPtrW(orb_hwnd,GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW,0);
                assert_eq!(GetWindowTextLengthW(edit_hwnd),9);
                let mut after=std::mem::zeroed();
                assert_ne!(GetWindowRect(reply_hwnd,&mut after),0);
                assert_eq!((after.left,after.top,after.right,after.bottom),(r.left,r.top,r.right,r.bottom));
                // Also exercise the hotkey restore path without sending a global shortcut.
                minimize_hud();
                assert!(IsIconic(orb_hwnd)!=0);
                restore_hud();
                assert!(!minimized() && IsIconic(orb_hwnd)==0);
                assert_eq!(GetWindowTextLengthW(edit_hwnd),9);
                println!("taskbar minimize, restore, draft, reply and geometry OK");
                // Compare only transient pixels within the synthetic foreground edit control.
                // No desktop images, captions, or paths are emitted or saved.
                let sample=|text:&str| {
                    SetWindowTextW(edit_hwnd,wide(text).as_ptr());
                    InvalidateRect(edit_hwnd,std::ptr::null(),1);
                    UpdateWindow(edit_hwnd);
                    windows_sys::Win32::Graphics::Dwm::DwmFlush();
                    std::thread::sleep(Duration::from_millis(60));
                    let mut b=std::mem::zeroed();
                    assert_ne!(GetWindowRect(edit_hwnd,&mut b),0);
                    assert_eq!(WindowFromPoint(POINT{x:b.left+10,y:(b.top+b.bottom)/2}),edit_hwnd);
                    crate::win32_desktop::capture_rect_rgb(b.left,b.top,(b.right-b.left).min(118),b.bottom-b.top).unwrap().2
                };
                let first=sample("Demo 2025");
                let second=sample("IIII IIII");
                let restored=sample("Demo 2025");
                let changed=|frame:&[u8]| first.iter().zip(frame).filter(|(a,b)|a.abs_diff(**b)>70).count();
                println!("in-memory capture text delta={} repeat delta={}",changed(&second),changed(&restored));
                assert!(changed(&second)>100 && changed(&restored)<changed(&second)/3);
            }
            // The invalid fixture target must keep an early voice resume local.
            let task = HUD_STATE.with(|c| {
                let mut b = c.try_borrow_mut().unwrap();
                let s = b.as_mut().unwrap();
                s.session.watch(crate::hitl::Surface::Native(-2,0), &crate::hitl::Frame {
                    blocked:true, login:true, sensitive:true, ..Default::default()
                });
                s.current_prompt = "fixture".into();
                s.event_queue.lock().unwrap().push_back(HudUiEvent::Finished {
                    seq:s.request_seq, reply:crate::brain::handoff_reply(true), exchange:Default::default()
                });
                s.session.clone()
            });
            SendMessageW(orb_hwnd, WM_HUD_EVENT,0,0);
            let key = |i:usize| HUD_STATE.with(|c| {
                let b = c.try_borrow().unwrap();
                let s = b.as_ref().unwrap();
                let [l,t,r,b] = login::rects(s.reply_w,s.reply_h,s.scale)[i];
                let (x,y) = ((l+r)/2,(t+b)/2);
                let mut rect = std::mem::zeroed();
                assert_ne!(GetWindowRect(s.reply_hwnd,&mut rect),0);
                assert_eq!(WindowFromPoint(POINT{x:rect.left+x,y:rect.top+y}),s.reply_hwnd);
                (x | (y<<16)) as isize
            });
            let (l,r) = (key(0),key(1));
            SendMessageW(reply_hwnd,WM_LBUTTONDOWN,0,l);
            SendMessageW(reply_hwnd,WM_LBUTTONUP,0,r);
            assert_eq!(task.login(),Some(LoginChoice::Prompt));
            SendMessageW(reply_hwnd,WM_LBUTTONDOWN,0,l);
            SendMessageW(reply_hwnd,WM_LBUTTONUP,0,l);
            assert_eq!(task.login(),Some(LoginChoice::SignIn));
            let seq = HUD_STATE.with(|c| {
                let mut b = c.try_borrow_mut().unwrap();
                let s = b.as_mut().unwrap();
                let session = Arc::new(AtomicBool::new(false));
                s.voice_cancel_flag = Some(session.clone());
                s.event_queue.lock().unwrap().push_back(HudUiEvent::VoiceTranscript {
                    session, text:"继续。".into()
                });
                s.request_seq
            });
            SendMessageW(orb_hwnd,WM_HUD_EVENT,0,0);
            assert_eq!(HUD_STATE.with(|c| c.borrow().as_ref().unwrap().request_seq),seq+1);
            let wait_for_pause = || {
                for _ in 0..100 {
                    std::thread::sleep(Duration::from_millis(10));
                    SendMessageW(orb_hwnd,WM_HUD_EVENT,0,0);
                    if HUD_STATE.with(|c| c.borrow().as_ref().unwrap().paused_task_prompt.is_some()) { return; }
                }
                panic!("fixture did not pause");
            };
            wait_for_pause();
            let r = key(1);
            SendMessageW(reply_hwnd,WM_LBUTTONDOWN,0,r);
            SendMessageW(reply_hwnd,WM_LBUTTONUP,0,r);
            wait_for_pause();
            assert_eq!(task.login(),Some(LoginChoice::Guest));
            submit_prompt("stop".into());
            assert_eq!(task.mode(),crate::hitl::Mode::Stopped);
            assert_eq!(IsWindowVisible(reply_hwnd),0);
            println!("login buttons, final transcript resume, blocked guest and stop OK");
        }
        if let Some(ms) = smoke_exit_ms {
            SetTimer(orb_hwnd, TIMER_SMOKE, ms.max(150) as u32, None);
        } else if first_open {
            crate::console::welcome_if_needed(&load_root, orb_hwnd as isize);
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        request_shutdown();
        crate::input_guard::INPUT.drain(std::time::Duration::from_millis(500));
    }
    Ok(())
}

#[cfg(all(windows,test))]
#[test]
#[ignore="isolated visible history fixture"]
fn hud_session_history() {
    assert!(std::env::var_os("BP_TEST_HISTORY").is_some());
    let tmp = tempfile::tempdir().unwrap();
    crate::state::save_prefs_patch(tmp.path(),serde_json::json!({"mouse_only":true,"pin_input":false}).as_object().unwrap()).unwrap();
    run_hud(tmp.path().to_path_buf(),Some(400)).unwrap();
}

#[cfg(all(windows,test))]
#[test]
#[ignore="visible fixture on actual displays"]
fn hud_real_displays() {
    assert!(std::env::var("BP_TEST_DISPLAYS").is_ok());
    let tmp=tempfile::tempdir().unwrap();
    crate::state::save_prefs_patch(tmp.path(),serde_json::json!({"mouse_only":true,"pin_input":true}).as_object().unwrap()).unwrap();
    run_hud(tmp.path().to_path_buf(),Some(400)).unwrap();
}

#[cfg(not(windows))]
pub fn run_hud(_state_root: std::path::PathBuf, _smoke_exit_ms: Option<u64>) -> Result<(), String> {
    Err("Native Win32 HUD is Windows-only".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_card_corners_are_transparent_and_interior_opaque() {
        for dpi in [96u32,120,144,168,192,240,288] {
            for dark_mode in [false,true] {
                let (w, h) = (320 * dpi / 96, 120 * dpi / 96);
                let mut buf = vec![0u8; (w * h * 4) as usize];
                render_reply_card(
                    &mut buf,
                    w,
                    h,
                    ReplyCardRender {
                        scale: dpi as f32 / 96.,
                        dark_mode,
                        chrome_alpha: 0.0,
                        quota_remaining: 0.8,
                        quota_hovered: false,
                        copy_enabled: true,
                        copy_hovered: false,
                        copied: false,
                        close_hovered: false,
                        show_scroll_thumb: false,
                        scroll_ratio: 0.0,
                        thumb_ratio: 1.0,
                    },
                );
                for (x, y) in [(0u32, 0u32), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
                    let a = buf[((y * w + x) * 4 + 3) as usize];
                    assert_eq!(a, 0, "corner ({x},{y}) should be transparent");
                }
                let center_a = buf[((h / 2 * w + w / 2) * 4 + 3) as usize];
                assert_eq!(center_a, 255);
                assert!(buf.chunks_exact(4).any(|p| p[3]>0 && p[3]<255));
            }
        }
    }

    #[test]
    fn unconfigured_orb_breathes_in_all_quadrants_without_motion() {
        let (cx, cy) = orb_center(128, 128, 80);
        for dark in [true, false] {
            let frame = |t, gain| {
                let mut pixels = vec![0; 128 * 128 * 4];
                render_orb_frame(&mut pixels,128,128,80,1.,t,OrbState::Setup,gain,dark,CloseBtnRender::default());
                pixels
            };
            let bright = frame(1., 1.);
            let dim = frame(3., 1.1);
            assert_eq!(bright, frame(5., 1.));
            let center = (cy as usize * 128 + cx as usize) * 4 + 3;
            assert!(bright[center] > dim[center] && dim[center] > 90);
            let mut changed=[0;4];
            for (i,(a,b)) in bright.chunks_exact(4).zip(dim.chunks_exact(4)).enumerate() {
                let x=(i%128) as f32-cx;
                let y=(i/128) as f32-cy;
                assert!(a[3]>=b[3]);
                if x.hypot(y)>14. && a[3]>b[3].saturating_add(40) {
                    changed[(x>0.) as usize + 2*(y>0.) as usize]+=1;
                }
            }
            assert!(changed.iter().all(|&n|n>25));
            assert_eq!(bright,frame(1.,1.1));
        }
    }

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
        let (mx,my,_) = orb_minimize_button(stage_w, stage_h, orb_size, scale);
        assert_eq!(buf[(my as usize * stage_w as usize + mx as usize) * 4 + 3],0);
        // Top-left corner stays strictly transparent.
        assert_eq!(buf[3], 0);
    }

    #[test]
    fn minimize_is_separate_and_visible_on_hover() {
        for scale in [1.,1.25,1.5,1.75,2.] {
            let (orb,w,h,_,_)=dimensions(scale);
            let (mx,my,r)=orb_minimize_button(w,h,orb,scale);
            let (cx,cy,_)=orb_close_button(w,h,orb,scale);
            assert!(mx-r>0. && my-r>0. && cx+r<w as f32 && mx+2.*r<cx && my==cy);
            let mut buf=vec![0; (w*h*4) as usize];
            render_orb_frame(&mut buf,w,h,orb,scale,0.,OrbState::Nap,1.,false,
                CloseBtnRender{alpha:1.,..Default::default()});
            let at=|x:f32,y:f32| {let i=(y as usize*w as usize+x as usize)*4;(buf[i],buf[i+3])};
            assert!(at(mx,my).1>230 && at(mx,my).0 < at(mx,my+r*0.5).0);
        }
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
                minimize_hovered: false,
            },
        );
        let close_a = buf[(ky as usize * stage_w as usize + kx as usize) * 4 + 3];
        assert!(close_a > 100);
        // Minimize mirrors close, but hovering close must not give it the danger color.
        let left_x = (cx - (kx - cx)).max(0.0) as usize;
        let left_a = buf[(ky as usize * stage_w as usize + left_x) * 4 + 3];
        assert!(left_a > 100);
        let rim=((ky as usize+6)*stage_w as usize+left_x)*4;
        assert!(buf[rim] > buf[rim+2]);
    }

    #[test]
    fn stale_voice_cannot_submit_or_cancel_a_new_turn() {
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        let first = Arc::new(AtomicBool::new(false));
        let second = Arc::new(AtomicBool::new(false));
        assert!(voice_session_current(Some(&first), &first));
        assert!(!voice_session_current(Some(&second), &first));
        first.store(true, Ordering::Release);
        assert!(!voice_session_current(Some(&first), &first));
        assert!(is_stop_phrase(" 停止任务。"));
        assert!(!is_stop_phrase("查找停止任务的按钮"));
    }

    #[test]
    fn native_edit_is_the_only_background_in_its_exact_rect() {
        for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
            let w = (350.0 * scale).round() as i32;
            let h = ((42.0 * scale).round() as i32 + 1) & !1;
            let (x, y, width, height) = edit_rect(w, h, scale);
            if scale == 1.5 { assert_eq!((x, y, width, height), (27, 15, 376, 33)); }
            for dark in [false, true] {
                for active in [false, true] {
                    let mut buf = vec![255; (w * h * 4) as usize];
                    render_input_pill(&mut buf, w as u32, h as u32, scale, dark, active,
                        false, active, false, false, false, false);
                    for row in y - 1..=y + height {
                        for col in x - 1..=x + width {
                            let i = ((row * w + col) * 4) as usize;
                            let inside = (x..x + width).contains(&col) && (y..y + height).contains(&row);
                            let gray = if dark { 20 } else { 250 };
                            assert_eq!(buf[i..i+4], if inside { [0;4] } else { [gray,gray,gray,255] });
                        }
                    }
                }
            }
        }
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
        render_input_pill(&mut buf, iw as u32, ih as u32, s, true, true, true, false, false, false, false, false);
        let idx = ((bcy as usize) * iw as usize + bcx as usize) * 4;
        // Center of stop square glyph is bright white.
        assert!(buf[idx] > 200 && buf[idx + 1] > 200 && buf[idx + 2] > 200);

        render_input_pill(&mut buf, iw as u32, ih as u32, s, true, true, false, true, false, false, false, false);
        // Dark mode active send button is crisp white with dark arrow stem; interior is opaque.
        assert_eq!(buf[idx + 3], 255);
        // Pure monochrome corners are strictly transparent (alpha == 0).
        assert_eq!(buf[3], 0);
        assert_eq!(buf[((ih as usize - 1) * iw as usize + iw as usize - 1) * 4 + 3], 0);
        // Verify smooth sub-pixel antialiasing along the right semicircular arc.
        let mut aa_pixels = 0usize;
        for y in 0..ih as usize {
            for x in (iw as usize - ih as usize)..iw as usize {
                let a = buf[(y * iw as usize + x) * 4 + 3];
                if a > 0 && a < 255 {
                    aa_pixels += 1;
                }
            }
        }
        assert!(aa_pixels > 12, "expected smooth AA arc pixels, got {aa_pixels}");
    }

    #[test]
    fn mic_btn_circle_sits_left_of_send_without_overlap() {
        let (iw, ih, s) = (525i32, 64i32, 1.5f32);
        let (scx, _, sr) = send_btn_circle(iw, ih, s);
        let (mcx, mcy, mr) = mic_btn_circle(iw, ih, s);
        assert!(mcx + mr < scx - sr);
        assert!((mr - sr).abs() < 0.01);

        let mut buf = vec![0u8; (iw * ih * 4) as usize];
        render_input_pill(&mut buf, iw as u32, ih as u32, s, true, true, false, false, false, false, true, false);
        let idx = ((mcy as usize) * iw as usize + mcx as usize) * 4;
        // Recording state fills mic circle with red/white center (high R).
        assert!(buf[idx + 2] > 220);
    }

    #[test]
    fn quota_remaining_ratio_clamps_properly() {
        assert!((quota_remaining_ratio(0.0, 95.0) - 1.0).abs() < 1e-4);
        assert!((quota_remaining_ratio(47.5, 95.0) - 0.5).abs() < 1e-4);
        assert!((quota_remaining_ratio(120.0, 95.0) - 0.0).abs() < 1e-4);
        assert!((quota_remaining_ratio(-5.0, 95.0) - 1.0).abs() < 1e-4);
        assert!((quota_remaining_ratio(10.0, 0.0) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn reply_text_stays_clear_of_toolbar() {
        for s in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
            let (_, _, (_, cy, r)) = reply_micro_controls(350, s);
            let (top, _) = reply_padding(s);
            assert!(top as f32 > cy + r + 3.0 * s);
        }
    }

    #[test]
    fn reply_micro_controls_layout_and_sdf_render() {
        let (rw, rh, s) = (525u32, 96u32, 1.5f32);
        let (q, c, x) = reply_micro_controls(rw as i32, s);
        assert!(q.0 < c.0 && c.0 < x.0);
        assert!(x.0 + x.2 < rw as f32);

        let mut buf_rest = vec![0u8; (rw * rh * 4) as usize];
        render_reply_card(
            &mut buf_rest,
            rw,
            rh,
            ReplyCardRender {
                scale: s,
                dark_mode: true,
                chrome_alpha: 0.0,
                quota_remaining: 0.75,
                quota_hovered: false,
                copy_enabled: true,
                copy_hovered: false,
                copied: false,
                close_hovered: false,
                show_scroll_thumb: false,
                scroll_ratio: 0.0,
                thumb_ratio: 1.0,
            },
        );
        // Pure board at rest: pixels at quota ring top (12 o'clock) equal pure monochrome background (20, 20, 20).
        let rx = q.0.round() as usize;
        let ry = (q.1 - q.2 * 0.62).round() as usize;
        let idx = (ry * rw as usize + rx) * 4;
        assert_eq!((buf_rest[idx + 2], buf_rest[idx + 1], buf_rest[idx]), (20, 20, 20));

        let mut buf_hover = vec![0u8; (rw * rh * 4) as usize];
        render_reply_card(
            &mut buf_hover,
            rw,
            rh,
            ReplyCardRender {
                scale: s,
                dark_mode: true,
                chrome_alpha: 1.0,
                quota_remaining: 0.75,
                quota_hovered: true,
                copy_enabled: true,
                copy_hovered: false,
                copied: false,
                close_hovered: false,
                show_scroll_thumb: false,
                scroll_ratio: 0.0,
                thumb_ratio: 1.0,
            },
        );
        assert_ne!((buf_hover[idx + 2], buf_hover[idx + 1], buf_hover[idx]), (20, 20, 20));
    }

    #[test]
    fn paused_orb_renders_warm_amber_gold() {
        let (stage_w, stage_h, orb_size, scale) = (128u32, 92u32, 84u32, 1.0f32);
        let mut buf = vec![0u8; (stage_w * stage_h * 4) as usize];
        render_orb_frame(
            &mut buf,
            stage_w,
            stage_h,
            orb_size,
            scale,
            0.5,
            OrbState::Paused,
            1.0,
            true,
            CloseBtnRender::default(),
        );
        // Find brightest rendered dot pixel and verify warm amber-gold hue (R > G > B).
        let mut best: Option<(u8, u8, u8, u8)> = None;
        for chunk in buf.chunks_exact(4) {
            if chunk[3] > 200 {
                let (b, g, r, a) = (chunk[0], chunk[1], chunk[2], chunk[3]);
                if best.map(|x| r > x.0).unwrap_or(true) {
                    best = Some((r, g, b, a));
                }
            }
        }
        let (r, g, b, _) = best.expect("paused orb should draw visible dots");
        assert!(r > 200 && g > 140 && b < 100, "expected warm amber-gold, got ({r},{g},{b})");
    }
}
