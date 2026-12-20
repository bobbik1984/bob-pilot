//! Pure-Rust SDF Popover Menu & Model/API Settings Panel matching Bob ecosystem CSS tokens
//! (`bob-bot/gateway/public/index.html` light & dark palettes — zero WebView2, zero new crates).

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelCommand {
    ResumePaused,
    SetControlMode(String),
    SetWechatMode(String),
    SetResourceMode(String),
    TogglePinInput,
    ToggleStealth,
    ToggleTheme,
    CopyAgentConnect,
    OpenAgentsMd,
    OpenWorkEdge,
    ClearHistory,
    ToggleKillSwitch,
    BrainConfigSaved { model: String },
    Quit,
}

#[derive(Debug, Clone)]
pub struct PanelOpenSnapshot {
    pub state_root: PathBuf,
    pub orb_hwnd_raw: isize,
    pub anchor_x: i32,
    pub anchor_y: i32,
    pub screen_w: i32,
    pub screen_h: i32,
    pub scale: f32,
    pub dark_mode: bool,
    pub control_mode: String,
    pub wechat_mode: String,
    pub resource_mode: String,
    pub pin_input: bool,
    pub stealth: bool,
    pub is_stopped: bool,
    pub paused_task_present: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl PanelRect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    #[inline]
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
    #[inline]
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    #[inline]
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BobPalette {
    pub surface: (f32, f32, f32),
    pub surface2: (f32, f32, f32),
    pub surface3: (f32, f32, f32),
    pub text: (f32, f32, f32),
    pub muted: (f32, f32, f32),
    pub line: (f32, f32, f32),
    pub accent: (f32, f32, f32),
    pub accent_soft: (f32, f32, f32),
    pub accent_ink: (f32, f32, f32),
    pub danger: (f32, f32, f32),
    pub danger_soft: (f32, f32, f32),
    pub ok: (f32, f32, f32),
    pub warn: (f32, f32, f32),
    pub warn_soft: (f32, f32, f32),
}

impl BobPalette {
    pub fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                surface: (22.0, 26.0, 34.0),
                surface2: (31.0, 36.0, 46.0),
                surface3: (43.0, 49.0, 61.0),
                text: (232.0, 235.0, 242.0),
                muted: (152.0, 162.0, 179.0),
                line: (39.0, 45.0, 57.0),
                accent: (75.0, 125.0, 255.0),
                accent_soft: (26.0, 39.0, 72.0),
                accent_ink: (163.0, 188.0, 255.0),
                danger: (240.0, 115.0, 111.0),
                danger_soft: (58.0, 28.0, 30.0),
                ok: (76.0, 195.0, 138.0),
                warn: (227.0, 173.0, 82.0),
                warn_soft: (51.0, 40.0, 15.0),
            }
        } else {
            Self {
                surface: (255.0, 255.0, 255.0),
                surface2: (238.0, 240.0, 246.0),
                surface3: (226.0, 230.0, 239.0),
                text: (23.0, 28.0, 40.0),
                muted: (102.0, 112.0, 133.0),
                line: (228.0, 231.0, 238.0),
                accent: (47.0, 107.0, 255.0),
                accent_soft: (232.0, 239.0, 255.0),
                accent_ink: (33.0, 82.0, 204.0),
                danger: (214.0, 69.0, 69.0),
                danger_soft: (253.0, 236.0, 235.0),
                ok: (31.0, 157.0, 107.0),
                warn: (169.0, 106.0, 18.0),
                warn_soft: (255.0, 243.0, 220.0),
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct PanelLayout {
    pub width: i32,
    pub height: i32,
    pub pad: i32,
    pub tab_bar: PanelRect,
    pub tab_quick: PanelRect,
    pub tab_model: PanelRect,
    // Tab 0 (Quick Controls)
    pub resume_btn: Option<PanelRect>,
    pub brain_card: PanelRect,
    pub ctrl_group: PanelRect,
    pub ctrl_segs: [PanelRect; 4],
    pub wx_group: PanelRect,
    pub wx_segs: [PanelRect; 3],
    pub res_group: PanelRect,
    pub res_segs: [PanelRect; 3],
    pub toggle_pin: PanelRect,
    pub toggle_stealth: PanelRect,
    pub toggle_theme: PanelRect,
    pub action_copy: PanelRect,
    pub action_agents: PanelRect,
    pub action_edge: PanelRect,
    pub action_clear: PanelRect,
    pub btn_kill: PanelRect,
    pub btn_quit: PanelRect,
    // Tab 1 (Model & API)
    pub prov_group: PanelRect,
    pub prov_segs: [PanelRect; 4],
    pub model_box: PanelRect,
    pub url_box: PanelRect,
    pub key_box: PanelRect,
    pub env_chip: Option<PanelRect>,
    pub toggle_fallback: PanelRect,
    pub save_btn: PanelRect,
    pub status_rect: PanelRect,
}

fn split_segments<const N: usize>(group: PanelRect, pad: i32) -> [PanelRect; N] {
    let inner_w = (group.w - pad * 2).max(N as i32);
    let seg_w = inner_w / N as i32;
    let mut out = [PanelRect::new(0, 0, 0, 0); N];
    for i in 0..N {
        let x = group.x + pad + i as i32 * seg_w;
        let w = if i + 1 == N {
            group.right() - pad - x
        } else {
            seg_w
        };
        out[i] = PanelRect::new(x, group.y + pad, w.max(1), (group.h - pad * 2).max(1));
    }
    out
}

pub fn compute_panel_layout(
    scale: f32,
    tab: u8,
    paused_task_present: bool,
    has_env_chip: bool,
) -> PanelLayout {
    let s = |v: f32| (v * scale.max(0.85)).round() as i32;
    let width = s(320.0);
    let pad = s(14.0);
    let inner_w = width - pad * 2;
    let mut y = pad;

    // Header segmented tab bar
    let tab_bar = PanelRect::new(pad, y, inner_w, s(34.0));
    let [tab_quick, tab_model] = split_segments::<2>(tab_bar, s(3.0));
    y = tab_bar.bottom() + s(12.0);

    // Tab 0 geometry
    let mut y0 = y;
    let resume_btn = if paused_task_present {
        let r = PanelRect::new(pad, y0, inner_w, s(34.0));
        y0 = r.bottom() + s(10.0);
        Some(r)
    } else {
        None
    };

    let brain_card = PanelRect::new(pad, y0, inner_w, s(46.0));
    y0 = brain_card.bottom() + s(12.0);

    let seg_h = s(30.0);
    let label_h = s(18.0);

    y0 += label_h;
    let ctrl_group = PanelRect::new(pad, y0, inner_w, seg_h);
    let ctrl_segs = split_segments::<4>(ctrl_group, s(3.0));
    y0 = ctrl_group.bottom() + s(8.0);

    y0 += label_h;
    let wx_group = PanelRect::new(pad, y0, inner_w, seg_h);
    let wx_segs = split_segments::<3>(wx_group, s(3.0));
    y0 = wx_group.bottom() + s(8.0);

    y0 += label_h;
    let res_group = PanelRect::new(pad, y0, inner_w, seg_h);
    let res_segs = split_segments::<3>(res_group, s(3.0));
    y0 = res_group.bottom() + s(12.0);

    let row_h = s(32.0);
    let toggle_pin = PanelRect::new(pad, y0, inner_w, row_h);
    y0 = toggle_pin.bottom() + s(2.0);
    let toggle_stealth = PanelRect::new(pad, y0, inner_w, row_h);
    y0 = toggle_stealth.bottom() + s(2.0);
    let toggle_theme = PanelRect::new(pad, y0, inner_w, row_h);
    y0 = toggle_theme.bottom() + s(10.0);

    let gap = s(8.0);
    let half_w = (inner_w - gap) / 2;
    let act_h = s(32.0);
    let action_copy = PanelRect::new(pad, y0, half_w, act_h);
    let action_agents = PanelRect::new(pad + half_w + gap, y0, inner_w - half_w - gap, act_h);
    y0 = action_copy.bottom() + gap;
    let action_edge = PanelRect::new(pad, y0, half_w, act_h);
    let action_clear = PanelRect::new(pad + half_w + gap, y0, inner_w - half_w - gap, act_h);
    y0 = action_edge.bottom() + s(10.0);

    let btn_kill = PanelRect::new(pad, y0, half_w, s(34.0));
    let btn_quit = PanelRect::new(pad + half_w + gap, y0, inner_w - half_w - gap, s(34.0));
    y0 = btn_kill.bottom() + pad;

    // Tab 1 geometry (Model & API)
    let mut y1 = y;
    y1 += label_h;
    let prov_group = PanelRect::new(pad, y1, inner_w, seg_h);
    let prov_segs = split_segments::<4>(prov_group, s(3.0));
    y1 = prov_group.bottom() + s(12.0);

    let field_h = s(34.0);
    y1 += label_h;
    let model_box = PanelRect::new(pad, y1, inner_w, field_h);
    y1 = model_box.bottom() + s(10.0);

    y1 += label_h;
    let url_box = PanelRect::new(pad, y1, inner_w, field_h);
    y1 = url_box.bottom() + s(10.0);

    y1 += label_h;
    let key_box = PanelRect::new(pad, y1, inner_w, field_h);
    y1 = key_box.bottom() + s(8.0);

    let env_chip = if has_env_chip {
        let c = PanelRect::new(pad, y1, inner_w, s(26.0));
        y1 = c.bottom() + s(8.0);
        Some(c)
    } else {
        None
    };

    let toggle_fallback = PanelRect::new(pad, y1, inner_w, row_h);
    y1 = toggle_fallback.bottom() + s(12.0);

    let status_rect = PanelRect::new(pad, y1, inner_w - s(108.0), s(36.0));
    let save_btn = PanelRect::new(pad + inner_w - s(100.0), y1, s(100.0), s(36.0));
    y1 = save_btn.bottom() + pad;

    let height = if tab == 0 { y0 } else { y1 };

    PanelLayout {
        width,
        height,
        pad,
        tab_bar,
        tab_quick,
        tab_model,
        resume_btn,
        brain_card,
        ctrl_group,
        ctrl_segs,
        wx_group,
        wx_segs,
        res_group,
        res_segs,
        toggle_pin,
        toggle_stealth,
        toggle_theme,
        action_copy,
        action_agents,
        action_edge,
        action_clear,
        btn_kill,
        btn_quit,
        prov_group,
        prov_segs,
        model_box,
        url_box,
        key_box,
        env_chip,
        toggle_fallback,
        save_btn,
        status_rect,
    }
}

pub fn hover_zone_id(lay: &PanelLayout, tab: u8, px: i32, py: i32) -> i32 {
    if lay.tab_quick.contains(px, py) {
        return 1;
    }
    if lay.tab_model.contains(px, py) {
        return 2;
    }
    if tab == 0 {
        if let Some(rb) = lay.resume_btn {
            if rb.contains(px, py) {
                return 10;
            }
        }
        if lay.brain_card.contains(px, py) {
            return 11;
        }
        for (i, r) in lay.ctrl_segs.iter().enumerate() {
            if r.contains(px, py) {
                return 20 + i as i32;
            }
        }
        for (i, r) in lay.wx_segs.iter().enumerate() {
            if r.contains(px, py) {
                return 30 + i as i32;
            }
        }
        for (i, r) in lay.res_segs.iter().enumerate() {
            if r.contains(px, py) {
                return 40 + i as i32;
            }
        }
        if lay.toggle_pin.contains(px, py) {
            return 50;
        }
        if lay.toggle_stealth.contains(px, py) {
            return 51;
        }
        if lay.toggle_theme.contains(px, py) {
            return 52;
        }
        if lay.action_copy.contains(px, py) {
            return 60;
        }
        if lay.action_agents.contains(px, py) {
            return 61;
        }
        if lay.action_edge.contains(px, py) {
            return 62;
        }
        if lay.action_clear.contains(px, py) {
            return 63;
        }
        if lay.btn_kill.contains(px, py) {
            return 70;
        }
        if lay.btn_quit.contains(px, py) {
            return 71;
        }
    } else {
        for (i, r) in lay.prov_segs.iter().enumerate() {
            if r.contains(px, py) {
                return 100 + i as i32;
            }
        }
        if let Some(chip) = lay.env_chip {
            if chip.contains(px, py) {
                return 110;
            }
        }
        if lay.toggle_fallback.contains(px, py) {
            return 111;
        }
        if lay.save_btn.contains(px, py) {
            return 112;
        }
    }
    0
}

#[derive(Debug, Clone, Copy)]
pub struct PanelRenderState<'a> {
    pub scale: f32,
    pub dark_mode: bool,
    pub tab: u8,
    pub hover_pt: (i32, i32),
    pub brain_has_key: bool,
    pub control_mode: &'a str,
    pub wechat_mode: &'a str,
    pub resource_mode: &'a str,
    pub pin_input: bool,
    pub stealth: bool,
    pub is_stopped: bool,
    pub form_provider: &'a str,
    pub form_allow_fallback: bool,
}

#[inline]
fn blend_px(buf: &mut [u8], w: i32, px: i32, py: i32, sr: f32, sg: f32, sb: f32, sa: f32) {
    let a = sa.clamp(0.0, 1.0);
    if a <= 0.002 {
        return;
    }
    let idx = ((py * w + px) * 4) as usize;
    let inv = 1.0 - a;
    buf[idx] = (sb * a + buf[idx] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    buf[idx + 1] = (sg * a + buf[idx + 1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    buf[idx + 2] = (sr * a + buf[idx + 2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    buf[idx + 3] = 255;
}

fn draw_rounded_rect(
    buf: &mut [u8],
    buf_w: i32,
    buf_h: i32,
    rect: PanelRect,
    radius: f32,
    fill: (f32, f32, f32),
    stroke: Option<((f32, f32, f32), f32)>,
) {
    let r = radius.min(rect.w as f32 / 2.0).min(rect.h as f32 / 2.0).max(0.0);
    let cx = rect.x as f32 + rect.w as f32 / 2.0;
    let cy = rect.y as f32 + rect.h as f32 / 2.0;
    let hw = (rect.w as f32 / 2.0 - r).max(0.0);
    let hh = (rect.h as f32 / 2.0 - r).max(0.0);
    let x0 = (rect.x - 1).max(0);
    let y0 = (rect.y - 1).max(0);
    let x1 = (rect.right() + 1).min(buf_w);
    let y1 = (rect.bottom() + 1).min(buf_h);

    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        let qy = (fy - cy).abs() - hh;
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let qx = (fx - cx).abs() - hw;
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            let fill_cov = (0.55 - d).clamp(0.0, 1.0);
            if fill_cov > 0.0 {
                blend_px(buf, buf_w, px, py, fill.0, fill.1, fill.2, fill_cov);
            }
            if let Some((sc, sw)) = stroke {
                let bd = (d + sw * 0.5).abs() - sw * 0.5;
                let bd_cov = (0.55 - bd).clamp(0.0, 1.0);
                if bd_cov > 0.0 {
                    blend_px(buf, buf_w, px, py, sc.0, sc.1, sc.2, bd_cov);
                }
            }
        }
    }
}

fn draw_circle(buf: &mut [u8], buf_w: i32, buf_h: i32, cx: f32, cy: f32, r: f32, col: (f32, f32, f32)) {
    let x0 = (cx - r - 1.5).floor().max(0.0) as i32;
    let y0 = (cy - r - 1.5).floor().max(0.0) as i32;
    let x1 = (cx + r + 1.5).ceil().min(buf_w as f32) as i32;
    let y1 = (cy + r + 1.5).ceil().min(buf_h as f32) as i32;
    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let cov = (r + 0.55 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_px(buf, buf_w, px, py, col.0, col.1, col.2, cov);
            }
        }
    }
}

pub fn toggle_rect_for_row(row: PanelRect, scale: f32) -> PanelRect {
    let s = scale.max(0.85);
    let tw = (36.0 * s).round() as i32;
    let th = (20.0 * s).round() as i32;
    let tx = row.right() - tw - (6.0 * s).round() as i32;
    let ty = row.y + (row.h - th) / 2;
    PanelRect::new(tx, ty, tw, th)
}

fn draw_toggle_switch(buf: &mut [u8], buf_w: i32, buf_h: i32, row: PanelRect, on: bool, scale: f32, pal: BobPalette) {
    let tr = toggle_rect_for_row(row, scale);
    let track_col = if on { pal.accent } else { pal.surface3 };
    draw_rounded_rect(buf, buf_w, buf_h, tr, tr.h as f32 / 2.0, track_col, None);
    let pad = (2.5 * scale.max(0.85)).round();
    let knob_r = (tr.h as f32 / 2.0) - pad;
    let kx = if on {
        tr.right() as f32 - pad - knob_r
    } else {
        tr.x as f32 + pad + knob_r
    };
    let ky = tr.y as f32 + tr.h as f32 / 2.0;
    draw_circle(buf, buf_w, buf_h, kx, ky, knob_r, (255.0, 255.0, 255.0));
}

pub fn render_panel_surface(buf: &mut [u8], lay: &PanelLayout, st: PanelRenderState<'_>) {
    let w = lay.width;
    let h = lay.height;
    if buf.len() < (w * h * 4) as usize || w <= 0 || h <= 0 {
        return;
    }
    let pal = BobPalette::for_theme(st.dark_mode);
    let s = st.scale.max(0.85);
    let (hx, hy) = st.hover_pt;

    // Fill solid base surface (region clipping handles crisp outer rounded corners on Win10/11).
    for chunk in buf.chunks_exact_mut(4) {
        chunk[0] = pal.surface.2 as u8;
        chunk[1] = pal.surface.1 as u8;
        chunk[2] = pal.surface.0 as u8;
        chunk[3] = 255;
    }
    // Outer rounded border
    draw_rounded_rect(
        buf,
        w,
        h,
        PanelRect::new(0, 0, w, h),
        16.0 * s,
        pal.surface,
        Some((pal.line, 1.0)),
    );

    // Header segmented tab bar
    draw_rounded_rect(buf, w, h, lay.tab_bar, 10.0 * s, pal.surface2, None);
    let active_tab = if st.tab == 0 { lay.tab_quick } else { lay.tab_model };
    draw_rounded_rect(buf, w, h, active_tab, 8.0 * s, pal.surface, Some((pal.line, 1.0)));

    if st.tab == 0 {
        if let Some(rb) = lay.resume_btn {
            let bg = if rb.contains(hx, hy) { pal.warn } else { pal.warn_soft };
            draw_rounded_rect(buf, w, h, rb, 10.0 * s, bg, Some((pal.warn, 1.0)));
        }

        let card_bg = if lay.brain_card.contains(hx, hy) { pal.surface3 } else { pal.surface2 };
        draw_rounded_rect(buf, w, h, lay.brain_card, 12.0 * s, card_bg, Some((pal.line, 1.0)));
        let dot_col = if st.brain_has_key { pal.ok } else { pal.danger };
        draw_circle(
            buf,
            w,
            h,
            lay.brain_card.x as f32 + 16.0 * s,
            lay.brain_card.y as f32 + lay.brain_card.h as f32 / 2.0,
            4.5 * s,
            dot_col,
        );

        let draw_seg_group = |buf: &mut [u8], group: PanelRect, segs: &[PanelRect], active_idx: usize| {
            draw_rounded_rect(buf, w, h, group, 9.0 * s, pal.surface2, None);
            for (i, seg) in segs.iter().enumerate() {
                if i == active_idx {
                    draw_rounded_rect(buf, w, h, *seg, 7.0 * s, pal.accent_soft, Some((pal.accent, 1.0)));
                } else if seg.contains(hx, hy) {
                    draw_rounded_rect(buf, w, h, *seg, 7.0 * s, pal.surface3, None);
                }
            }
        };

        let ctrl_idx = match st.control_mode {
            "observe" => 0,
            "tutor" => 1,
            "auto" => 3,
            _ => 2,
        };
        draw_seg_group(buf, lay.ctrl_group, &lay.ctrl_segs, ctrl_idx);

        let wx_idx = match st.wechat_mode {
            "draft_assist" => 1,
            "interactive_confirm" => 2,
            _ => 0,
        };
        draw_seg_group(buf, lay.wx_group, &lay.wx_segs, wx_idx);

        let res_idx = match st.resource_mode {
            "eco" => 0,
            "live" => 2,
            _ => 1,
        };
        draw_seg_group(buf, lay.res_group, &lay.res_segs, res_idx);

        // Toggle rows with subtle hover highlight
        for (row, on) in [
            (lay.toggle_pin, st.pin_input),
            (lay.toggle_stealth, st.stealth),
            (lay.toggle_theme, st.dark_mode),
        ] {
            if row.contains(hx, hy) {
                draw_rounded_rect(buf, w, h, row, 8.0 * s, pal.surface2, None);
            }
            draw_toggle_switch(buf, w, h, row, on, s, pal);
        }

        // 2x2 action grid
        for r in [lay.action_copy, lay.action_agents, lay.action_edge, lay.action_clear] {
            let bg = if r.contains(hx, hy) { pal.surface3 } else { pal.surface2 };
            draw_rounded_rect(buf, w, h, r, 10.0 * s, bg, Some((pal.line, 1.0)));
        }

        // Bottom row: Kill switch + Quit
        let (kill_bg, kill_bd) = if st.is_stopped {
            (if lay.btn_kill.contains(hx, hy) { pal.ok } else { pal.surface2 }, pal.ok)
        } else {
            (if lay.btn_kill.contains(hx, hy) { pal.danger } else { pal.danger_soft }, pal.danger)
        };
        draw_rounded_rect(buf, w, h, lay.btn_kill, 10.0 * s, kill_bg, Some((kill_bd, 0.8)));

        let quit_bg = if lay.btn_quit.contains(hx, hy) { pal.surface3 } else { pal.surface2 };
        draw_rounded_rect(buf, w, h, lay.btn_quit, 10.0 * s, quit_bg, Some((pal.line, 1.0)));
    } else {
        // Tab 1: Model & API Settings
        draw_rounded_rect(buf, w, h, lay.prov_group, 9.0 * s, pal.surface2, None);
        let pidx = match st.form_provider {
            "deepseek" => 0,
            "openai" => 1,
            "gemini" => 2,
            _ => 3,
        };
        for (i, seg) in lay.prov_segs.iter().enumerate() {
            if i == pidx {
                draw_rounded_rect(buf, w, h, *seg, 7.0 * s, pal.accent_soft, Some((pal.accent, 1.0)));
            } else if seg.contains(hx, hy) {
                draw_rounded_rect(buf, w, h, *seg, 7.0 * s, pal.surface3, None);
            }
        }

        for r in [lay.model_box, lay.url_box, lay.key_box] {
            draw_rounded_rect(buf, w, h, r, 10.0 * s, pal.surface2, Some((pal.line, 1.0)));
        }

        if let Some(chip) = lay.env_chip {
            let bg = if chip.contains(hx, hy) { pal.surface3 } else { pal.accent_soft };
            draw_rounded_rect(buf, w, h, chip, 8.0 * s, bg, Some((pal.accent, 0.8)));
        }

        if lay.toggle_fallback.contains(hx, hy) {
            draw_rounded_rect(buf, w, h, lay.toggle_fallback, 8.0 * s, pal.surface2, None);
        }
        draw_toggle_switch(buf, w, h, lay.toggle_fallback, st.form_allow_fallback, s, pal);

        let save_bg = if lay.save_btn.contains(hx, hy) {
            (
                (pal.accent.0 + 18.0).min(255.0),
                (pal.accent.1 + 18.0).min(255.0),
                (pal.accent.2 + 18.0).min(255.0),
            )
        } else {
            pal.accent
        };
        draw_rounded_rect(buf, w, h, lay.save_btn, 10.0 * s, save_bg, None);
    }
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use crate::brain::{
        load_brain_config_view, load_provider_slot_hint, provider_preset, save_brain_config_update,
    };
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateRoundRectRgn,
        CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, InvalidateRect,
        SelectObject, SetBkColor, SetBkMode, SetTextColor, SetWindowRgn, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS,
        DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, HBRUSH, HDC, HFONT, PAINTSTRUCT,
        SRCCOPY, TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowTextLengthW, GetWindowTextW,
        IsWindow, LoadCursorW, PostMessageW, RegisterClassW, SendMessageW, SetCursor,
        SetForegroundWindow, SetWindowDisplayAffinity, SetWindowPos, SetWindowTextW, ShowWindow,
        ES_AUTOHSCROLL, HWND_TOPMOST, IDC_ARROW, IDC_HAND, SW_HIDE, SW_SHOW, WDA_EXCLUDEFROMCAPTURE,
        WDA_NONE, WM_APP, WM_CTLCOLOREDIT, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN,
        WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_SETFONT, WNDCLASSW, WS_CHILD, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };

    pub const WM_PANEL_CMD: u32 = WM_APP + 12;
    const WS_CLIPCHILDREN: u32 = 0x0200_0000;
    const WM_ACTIVATE: u32 = 0x0006;
    const WA_INACTIVE: usize = 0;
    const ES_PASSWORD: u32 = 0x0020;
    const EM_SETCUEBANNER: u32 = 0x1501;

    struct ActivePanel {
        hwnd: HWND,
        orb_hwnd_raw: isize,
        cmd_queue: Arc<Mutex<VecDeque<PanelCommand>>>,
        state_root: PathBuf,
        screen_w: i32,
        screen_h: i32,
        scale: f32,
        dark_mode: bool,
        stealth: bool,
        tab: u8,
        hover_id: i32,
        hover_pt: (i32, i32),
        paused_task_present: bool,
        control_mode: String,
        wechat_mode: String,
        resource_mode: String,
        pin_input: bool,
        is_stopped: bool,
        // Current brain view & editable form
        cur_provider: String,
        cur_model: String,
        cur_has_key: bool,
        form_provider: String,
        form_allow_fallback: bool,
        form_key_hint: String,
        env_keys: Vec<String>,
        status_msg: String,
        status_is_err: bool,
        model_edit: HWND,
        url_edit: HWND,
        key_edit: HWND,
        edit_brush: HBRUSH,
        font_ui: HFONT,
        font_bold: HFONT,
        font_small: HFONT,
    }

    thread_local! {
        static PANEL_STATE: RefCell<Option<ActivePanel>> = const { RefCell::new(None) };
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn rgb_cr(c: (f32, f32, f32)) -> COLORREF {
        (c.0.round() as u32) | ((c.1.round() as u32) << 8) | ((c.2.round() as u32) << 16)
    }

    fn read_edit_text(hwnd: HWND) -> String {
        unsafe {
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return String::new();
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let got = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            String::from_utf16_lossy(&buf[..got.max(0) as usize])
        }
    }

    unsafe fn set_cue(hwnd: HWND, text: &str) {
        let w = wide(text);
        SendMessageW(hwnd, EM_SETCUEBANNER, 1, w.as_ptr() as LPARAM);
    }

    unsafe fn draw_lbl(hdc: HDC, r: PanelRect, text: &str, color: COLORREF, flags: u32, font: HFONT) {
        let old = SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, color);
        let mut tw = wide(text);
        let tl = tw.len().saturating_sub(1) as i32;
        let mut rc = RECT {
            left: r.x,
            top: r.y,
            right: r.right(),
            bottom: r.bottom(),
        };
        DrawTextW(hdc, tw.as_mut_ptr(), tl, &mut rc, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
        SelectObject(hdc, old);
    }

    unsafe fn apply_panel_geometry(st: &ActivePanel, anchor_x: Option<i32>, anchor_y: Option<i32>) {
        let has_env = !st.env_keys.is_empty();
        let lay = compute_panel_layout(st.scale, st.tab, st.paused_task_present, has_env);
        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(st.hwnd, &mut rc);
        let px = anchor_x
            .unwrap_or(rc.left)
            .clamp(12, (st.screen_w - lay.width - 12).max(12));
        let py = anchor_y
            .unwrap_or(rc.top)
            .clamp(12, (st.screen_h - lay.height - 12).max(12));

        let d = (32.0 * st.scale.max(0.85)).round() as i32;
        let rgn = CreateRoundRectRgn(0, 0, lay.width + 1, lay.height + 1, d, d);
        if !rgn.is_null() {
            SetWindowRgn(st.hwnd, rgn, 1);
        }
        SetWindowPos(st.hwnd, HWND_TOPMOST, px, py, lay.width, lay.height, 0);

        let show_edits = if st.tab == 1 { SW_SHOW } else { SW_HIDE };
        let s = st.scale.max(0.85);
        let pad_x = (10.0 * s).round() as i32;
        let edit_h = (20.0 * s).round() as i32;
        for (eh, box_r) in [
            (st.model_edit, lay.model_box),
            (st.url_edit, lay.url_box),
            (st.key_edit, lay.key_box),
        ] {
            SetWindowPos(
                eh,
                std::ptr::null_mut(),
                box_r.x + pad_x,
                box_r.y + (box_r.h - edit_h) / 2,
                (box_r.w - pad_x * 2).max(40),
                edit_h,
                0,
            );
            ShowWindow(eh, show_edits);
        }
    }

    fn emit_cmd(orb_raw: isize, q: &Arc<Mutex<VecDeque<PanelCommand>>>, cmd: PanelCommand) {
        if let Ok(mut g) = q.lock() {
            g.push_back(cmd);
        }
        unsafe {
            PostMessageW(orb_raw as HWND, WM_PANEL_CMD, 0, 0);
        }
    }

    pub fn is_panel_open() -> bool {
        PANEL_STATE.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|b| b.as_ref().map(|p| unsafe { IsWindow(p.hwnd) != 0 }))
                .unwrap_or(false)
        })
    }

    pub fn close_panel() {
        let h = PANEL_STATE.with(|c| c.try_borrow_mut().ok().and_then(|mut b| b.take()).map(|p| p.hwnd));
        if let Some(hwnd) = h {
            unsafe {
                DestroyWindow(hwnd);
            }
        }
    }

    unsafe extern "system" fn panel_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_ERASEBKGND => 1,
            WM_ACTIVATE => {
                if (wparam & 0xFFFF) == WA_INACTIVE {
                    PostMessageW(hwnd, WM_APP + 1, 0, 0);
                }
                0
            }
            m if m == WM_APP + 1 => {
                close_panel();
                0
            }
            WM_KEYDOWN => {
                if wparam == 0x1B {
                    close_panel();
                    return 0;
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CTLCOLOREDIT => {
                let hdc = wparam as HDC;
                PANEL_STATE.with(|c| {
                    if let Ok(b) = c.try_borrow() {
                        if let Some(st) = b.as_ref() {
                            let pal = BobPalette::for_theme(st.dark_mode);
                            SetTextColor(hdc, rgb_cr(pal.text));
                            SetBkColor(hdc, rgb_cr(pal.surface2));
                            return st.edit_brush as LRESULT;
                        }
                    }
                    0
                })
            }
            WM_MOUSEMOVE => {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let need_inv = PANEL_STATE.with(|c| {
                    if let Ok(mut b) = c.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            let lay = compute_panel_layout(
                                st.scale,
                                st.tab,
                                st.paused_task_present,
                                !st.env_keys.is_empty(),
                            );
                            let new_id = hover_zone_id(&lay, st.tab, x, y);
                            if new_id != st.hover_id {
                                st.hover_id = new_id;
                                st.hover_pt = if new_id == 0 { (-1, -1) } else { (x, y) };
                                return true;
                            }
                        }
                    }
                    false
                });
                if need_inv {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                0
            }
            WM_SETCURSOR => {
                let cur = LoadCursorW(std::ptr::null_mut(), IDC_HAND);
                let is_child_edit = PANEL_STATE.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|b| {
                            let st = b.as_ref()?;
                            let src = wparam as HWND;
                            Some(src == st.model_edit || src == st.url_edit || src == st.key_edit)
                        })
                        .unwrap_or(false)
                });
                if is_child_edit {
                    return DefWindowProcW(hwnd, msg, wparam, lparam);
                }
                SetCursor(if cur.is_null() { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) } else { cur });
                1
            }
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let snap = PANEL_STATE.with(|c| {
                    let b = c.try_borrow().ok()?;
                    let st = b.as_ref()?;
                    let lay = compute_panel_layout(
                        st.scale,
                        st.tab,
                        st.paused_task_present,
                        !st.env_keys.is_empty(),
                    );
                    let mut buf = vec![0u8; (lay.width * lay.height * 4) as usize];
                    render_panel_surface(
                        &mut buf,
                        &lay,
                        PanelRenderState {
                            scale: st.scale,
                            dark_mode: st.dark_mode,
                            tab: st.tab,
                            hover_pt: st.hover_pt,
                            brain_has_key: st.cur_has_key,
                            control_mode: &st.control_mode,
                            wechat_mode: &st.wechat_mode,
                            resource_mode: &st.resource_mode,
                            pin_input: st.pin_input,
                            stealth: st.stealth,
                            is_stopped: st.is_stopped,
                            form_provider: &st.form_provider,
                            form_allow_fallback: st.form_allow_fallback,
                        },
                    );
                    Some((
                        lay,
                        buf,
                        BobPalette::for_theme(st.dark_mode),
                        st.tab,
                        st.hover_id,
                        st.scale,
                        st.cur_provider.clone(),
                        st.cur_model.clone(),
                        st.cur_has_key,
                        st.control_mode.clone(),
                        st.wechat_mode.clone(),
                        st.resource_mode.clone(),
                        st.is_stopped,
                        st.form_provider.clone(),
                        st.env_keys.first().cloned(),
                        st.status_msg.clone(),
                        st.status_is_err,
                        st.font_ui,
                        st.font_bold,
                        st.font_small,
                    ))
                });
                if let Some((
                    lay,
                    buf,
                    pal,
                    tab,
                    hover_id,
                    scale,
                    cur_prov,
                    cur_model,
                    cur_has_key,
                    ctrl_m,
                    wx_m,
                    res_m,
                    stopped,
                    form_prov,
                    env_first,
                    status_msg,
                    status_err,
                    f_ui,
                    f_bold,
                    f_sm,
                )) = snap
                {
                    let mem_dc = CreateCompatibleDC(hdc);
                    let bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: lay.width,
                            biHeight: -lay.height,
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

                        // Draw ALL text onto the offscreen mem_dc BEFORE one atomic BitBlt (zero flicker).
                        let s = scale.max(0.85);
                        let txt = rgb_cr(pal.text);
                        let muted = rgb_cr(pal.muted);
                        let accent_ink = rgb_cr(pal.accent_ink);
                        let danger = rgb_cr(pal.danger);
                        let ok_col = rgb_cr(pal.ok);
                        let warn_col = rgb_cr(pal.warn);
                        let white = rgb_cr((255.0, 255.0, 255.0));

                        // Tab bar labels
                        draw_lbl(mem_dc, lay.tab_quick, "快捷控制", if tab == 0 { txt } else { muted }, DT_CENTER, if tab == 0 { f_bold } else { f_ui });
                        draw_lbl(mem_dc, lay.tab_model, "模型与 API", if tab == 1 { txt } else { muted }, DT_CENTER, if tab == 1 { f_bold } else { f_ui });

                        if tab == 0 {
                            if let Some(rb) = lay.resume_btn {
                                let rc = if hover_id == 10 { white } else { warn_col };
                                draw_lbl(mem_dc, rb, "▶ 继续暂停的任务", rc, DT_CENTER, f_bold);
                            }
                            let brain_lbl = if cur_has_key {
                                format!("{cur_prov} · {cur_model}")
                            } else {
                                "未配置 API Key · 点击设置".to_string()
                            };
                            let name_r = PanelRect::new(
                                lay.brain_card.x + (28.0 * s).round() as i32,
                                lay.brain_card.y,
                                lay.brain_card.w - (88.0 * s).round() as i32,
                                lay.brain_card.h,
                            );
                            draw_lbl(mem_dc, name_r, &brain_lbl, txt, DT_LEFT | DT_END_ELLIPSIS, f_bold);
                            let sw_r = PanelRect::new(
                                lay.brain_card.right() - (64.0 * s).round() as i32,
                                lay.brain_card.y,
                                (52.0 * s).round() as i32,
                                lay.brain_card.h,
                            );
                            draw_lbl(mem_dc, sw_r, "切换 ›", accent_ink, DT_RIGHT, f_sm);

                            let lbl_h = (18.0 * s).round() as i32;
                            draw_lbl(mem_dc, PanelRect::new(lay.pad, lay.ctrl_group.y - lbl_h, lay.ctrl_group.w, lbl_h), "权限模式", muted, DT_LEFT, f_sm);
                            let ctrls = [("observe", "只看"), ("tutor", "指引"), ("copilot", "协作"), ("auto", "代办")];
                            for (i, (k, lbl)) in ctrls.iter().enumerate() {
                                draw_lbl(mem_dc, lay.ctrl_segs[i], lbl, if ctrl_m == *k { accent_ink } else { txt }, DT_CENTER, f_sm);
                            }

                            draw_lbl(mem_dc, PanelRect::new(lay.pad, lay.wx_group.y - lbl_h, lay.wx_group.w, lbl_h), "微信策略", muted, DT_LEFT, f_sm);
                            let wxs = [("readonly", "只读"), ("draft_assist", "草稿"), ("interactive_confirm", "确认")];
                            for (i, (k, lbl)) in wxs.iter().enumerate() {
                                draw_lbl(mem_dc, lay.wx_segs[i], lbl, if wx_m == *k { accent_ink } else { txt }, DT_CENTER, f_sm);
                            }

                            draw_lbl(mem_dc, PanelRect::new(lay.pad, lay.res_group.y - lbl_h, lay.res_group.w, lbl_h), "资源档位", muted, DT_LEFT, f_sm);
                            let ress = [("eco", "省额"), ("balanced", "均衡"), ("live", "实时")];
                            for (i, (k, lbl)) in ress.iter().enumerate() {
                                draw_lbl(mem_dc, lay.res_segs[i], lbl, if res_m == *k { accent_ink } else { txt }, DT_CENTER, f_sm);
                            }

                            for (row, title) in [
                                (lay.toggle_pin, "固定显示输入框"),
                                (lay.toggle_stealth, "截屏隐身 (Stealth)"),
                                (lay.toggle_theme, "深色外观"),
                            ] {
                                let lr = PanelRect::new(row.x + (6.0 * s).round() as i32, row.y, row.w - (56.0 * s).round() as i32, row.h);
                                draw_lbl(mem_dc, lr, title, txt, DT_LEFT, f_ui);
                            }

                            draw_lbl(mem_dc, lay.action_copy, "复制 AI 接入", txt, DT_CENTER, f_sm);
                            draw_lbl(mem_dc, lay.action_agents, "工作规范", txt, DT_CENTER, f_sm);
                            draw_lbl(mem_dc, lay.action_edge, "工作 Edge", txt, DT_CENTER, f_sm);
                            draw_lbl(mem_dc, lay.action_clear, "清空对话", txt, DT_CENTER, f_sm);

                            if stopped {
                                let kc = if hover_id == 70 { white } else { ok_col };
                                draw_lbl(mem_dc, lay.btn_kill, "解除急停", kc, DT_CENTER, f_bold);
                            } else {
                                let kc = if hover_id == 70 { white } else { danger };
                                draw_lbl(mem_dc, lay.btn_kill, "紧急停止", kc, DT_CENTER, f_bold);
                            }
                            draw_lbl(mem_dc, lay.btn_quit, "退出 BobPilot", muted, DT_CENTER, f_ui);
                        } else {
                            let lbl_h = (18.0 * s).round() as i32;
                            draw_lbl(mem_dc, PanelRect::new(lay.pad, lay.prov_group.y - lbl_h, lay.prov_group.w, lbl_h), "服务商预设", muted, DT_LEFT, f_sm);
                            let provs = [("deepseek", "DeepSeek"), ("openai", "OpenAI"), ("gemini", "Gemini"), ("custom", "自定义")];
                            for (i, (k, lbl)) in provs.iter().enumerate() {
                                draw_lbl(mem_dc, lay.prov_segs[i], lbl, if form_prov == *k { accent_ink } else { txt }, DT_CENTER, f_sm);
                            }
                            draw_lbl(mem_dc, PanelRect::new(lay.pad, lay.model_box.y - lbl_h, lay.model_box.w, lbl_h), "模型 ID", muted, DT_LEFT, f_sm);
                            draw_lbl(mem_dc, PanelRect::new(lay.pad, lay.url_box.y - lbl_h, lay.url_box.w, lbl_h), "Base URL", muted, DT_LEFT, f_sm);
                            draw_lbl(mem_dc, PanelRect::new(lay.pad, lay.key_box.y - lbl_h, lay.key_box.w, lbl_h), "API Key（按服务商独立保存）", muted, DT_LEFT, f_sm);

                            if let (Some(chip), Some(env_name)) = (lay.env_chip, env_first) {
                                let label = format!("一键引用环境变量：env:{env_name}");
                                draw_lbl(mem_dc, chip, &label, accent_ink, DT_CENTER | DT_END_ELLIPSIS, f_sm);
                            }
                            let fb_r = PanelRect::new(lay.toggle_fallback.x + (4.0 * s).round() as i32, lay.toggle_fallback.y, lay.toggle_fallback.w - (52.0 * s).round() as i32, lay.toggle_fallback.h);
                            draw_lbl(mem_dc, fb_r, "异常时允许切换备用模型", txt, DT_LEFT, f_ui);

                            if !status_msg.is_empty() {
                                draw_lbl(mem_dc, lay.status_rect, &status_msg, if status_err { danger } else { ok_col }, DT_LEFT | DT_END_ELLIPSIS, f_sm);
                            }
                            draw_lbl(mem_dc, lay.save_btn, "保存配置", white, DT_CENTER, f_bold);
                        }

                        // Single atomic presentation to screen!
                        BitBlt(hdc, 0, 0, lay.width, lay.height, mem_dc, 0, 0, SRCCOPY);
                        SelectObject(mem_dc, old);
                        DeleteObject(hbm);
                    }
                    DeleteDC(mem_dc);
                }
                EndPaint(hwnd, &ps);
                0
            }
            WM_LBUTTONDOWN => {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                enum HitAct {
                    None,
                    Relayout,
                    CloseAndEmit(PanelCommand),
                    EmitKeepOpen(PanelCommand),
                    FocusEdit(HWND),
                }
                let act = PANEL_STATE.with(|c| {
                    let mut b = c.borrow_mut();
                    let Some(st) = b.as_mut() else { return HitAct::None; };
                    let lay = compute_panel_layout(
                        st.scale,
                        st.tab,
                        st.paused_task_present,
                        !st.env_keys.is_empty(),
                    );
                    if lay.tab_quick.contains(x, y) && st.tab != 0 {
                        st.tab = 0;
                        return HitAct::Relayout;
                    }
                    if lay.tab_model.contains(x, y) && st.tab != 1 {
                        st.tab = 1;
                        return HitAct::Relayout;
                    }
                    if st.tab == 0 {
                        if let Some(rb) = lay.resume_btn {
                            if rb.contains(x, y) {
                                return HitAct::CloseAndEmit(PanelCommand::ResumePaused);
                            }
                        }
                        if lay.brain_card.contains(x, y) {
                            st.tab = 1;
                            return HitAct::Relayout;
                        }
                        let ctrls = ["observe", "tutor", "copilot", "auto"];
                        for (i, k) in ctrls.iter().enumerate() {
                            if lay.ctrl_segs[i].contains(x, y) {
                                st.control_mode = (*k).to_string();
                                InvalidateRect(hwnd, std::ptr::null(), 0);
                                return HitAct::EmitKeepOpen(PanelCommand::SetControlMode((*k).to_string()));
                            }
                        }
                        let wxs = ["readonly", "draft_assist", "interactive_confirm"];
                        for (i, k) in wxs.iter().enumerate() {
                            if lay.wx_segs[i].contains(x, y) {
                                st.wechat_mode = (*k).to_string();
                                InvalidateRect(hwnd, std::ptr::null(), 0);
                                return HitAct::EmitKeepOpen(PanelCommand::SetWechatMode((*k).to_string()));
                            }
                        }
                        let ress = ["eco", "balanced", "live"];
                        for (i, k) in ress.iter().enumerate() {
                            if lay.res_segs[i].contains(x, y) {
                                st.resource_mode = (*k).to_string();
                                InvalidateRect(hwnd, std::ptr::null(), 0);
                                return HitAct::EmitKeepOpen(PanelCommand::SetResourceMode((*k).to_string()));
                            }
                        }
                        if lay.toggle_pin.contains(x, y) {
                            st.pin_input = !st.pin_input;
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                            return HitAct::EmitKeepOpen(PanelCommand::TogglePinInput);
                        }
                        if lay.toggle_stealth.contains(x, y) {
                            st.stealth = !st.stealth;
                            SetWindowDisplayAffinity(hwnd, if st.stealth { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                            return HitAct::EmitKeepOpen(PanelCommand::ToggleStealth);
                        }
                        if lay.toggle_theme.contains(x, y) {
                            st.dark_mode = !st.dark_mode;
                            let pal = BobPalette::for_theme(st.dark_mode);
                            if !st.edit_brush.is_null() {
                                DeleteObject(st.edit_brush);
                            }
                            st.edit_brush = CreateSolidBrush(rgb_cr(pal.surface2));
                            InvalidateRect(hwnd, std::ptr::null(), 1);
                            return HitAct::EmitKeepOpen(PanelCommand::ToggleTheme);
                        }
                        if lay.action_copy.contains(x, y) {
                            return HitAct::CloseAndEmit(PanelCommand::CopyAgentConnect);
                        }
                        if lay.action_agents.contains(x, y) {
                            return HitAct::CloseAndEmit(PanelCommand::OpenAgentsMd);
                        }
                        if lay.action_edge.contains(x, y) {
                            return HitAct::CloseAndEmit(PanelCommand::OpenWorkEdge);
                        }
                        if lay.action_clear.contains(x, y) {
                            return HitAct::CloseAndEmit(PanelCommand::ClearHistory);
                        }
                        if lay.btn_kill.contains(x, y) {
                            st.is_stopped = !st.is_stopped;
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                            return HitAct::EmitKeepOpen(PanelCommand::ToggleKillSwitch);
                        }
                        if lay.btn_quit.contains(x, y) {
                            return HitAct::CloseAndEmit(PanelCommand::Quit);
                        }
                    } else {
                        let provs = ["deepseek", "openai", "gemini", "custom"];
                        for (i, k) in provs.iter().enumerate() {
                            if lay.prov_segs[i].contains(x, y) {
                                st.form_provider = (*k).to_string();
                                let (dm, du) = provider_preset(k);
                                if !dm.is_empty() {
                                    SetWindowTextW(st.model_edit, wide(dm).as_ptr());
                                }
                                if !du.is_empty() {
                                    SetWindowTextW(st.url_edit, wide(du).as_ptr());
                                }
                                let url_now = if !du.is_empty() { du.to_string() } else { read_edit_text(st.url_edit) };
                                let (hk, hint) = load_provider_slot_hint(&st.state_root, k, &url_now);
                                st.form_key_hint = hint.clone();
                                SetWindowTextW(st.key_edit, wide("").as_ptr());
                                let cue = if hk {
                                    format!("已保存 ({hint})，留空保留")
                                } else {
                                    "填入 API Key 或 env:VAR_NAME".to_string()
                                };
                                set_cue(st.key_edit, &cue);
                                st.status_msg.clear();
                                InvalidateRect(hwnd, std::ptr::null(), 0);
                                return HitAct::None;
                            }
                        }
                        if lay.model_box.contains(x, y) {
                            return HitAct::FocusEdit(st.model_edit);
                        }
                        if lay.url_box.contains(x, y) {
                            return HitAct::FocusEdit(st.url_edit);
                        }
                        if lay.key_box.contains(x, y) {
                            return HitAct::FocusEdit(st.key_edit);
                        }
                        if let Some(chip) = lay.env_chip {
                            if chip.contains(x, y) {
                                if let Some(env_name) = st.env_keys.first() {
                                    SetWindowTextW(st.key_edit, wide(&format!("env:{env_name}")).as_ptr());
                                    st.status_msg = format!("已填入 env:{env_name}，点击保存");
                                    st.status_is_err = false;
                                    InvalidateRect(hwnd, std::ptr::null(), 0);
                                }
                                return HitAct::None;
                            }
                        }
                        if lay.toggle_fallback.contains(x, y) {
                            st.form_allow_fallback = !st.form_allow_fallback;
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                            return HitAct::None;
                        }
                        if lay.save_btn.contains(x, y) {
                            let model = read_edit_text(st.model_edit);
                            let url = read_edit_text(st.url_edit);
                            let key = read_edit_text(st.key_edit);
                            match save_brain_config_update(
                                &st.state_root,
                                &st.form_provider,
                                &model,
                                &url,
                                &key,
                                st.form_allow_fallback,
                            ) {
                                Ok(v) => {
                                    st.cur_provider = v.provider.clone();
                                    st.cur_model = v.model.clone();
                                    st.cur_has_key = v.has_key;
                                    st.form_key_hint = v.key_hint.clone();
                                    SetWindowTextW(st.key_edit, wide("").as_ptr());
                                    let cue = if v.has_key {
                                        format!("已保存 ({})，留空保留", v.key_hint)
                                    } else {
                                        "填入 API Key 或 env:VAR_NAME".to_string()
                                    };
                                    set_cue(st.key_edit, &cue);
                                    st.status_msg = "已保存，立即生效".to_string();
                                    st.status_is_err = false;
                                    InvalidateRect(hwnd, std::ptr::null(), 0);
                                    return HitAct::EmitKeepOpen(PanelCommand::BrainConfigSaved {
                                        model: v.model,
                                    });
                                }
                                Err(e) => {
                                    st.status_msg = e;
                                    st.status_is_err = true;
                                    InvalidateRect(hwnd, std::ptr::null(), 0);
                                    return HitAct::None;
                                }
                            }
                        }
                    }
                    HitAct::None
                });

                match act {
                    HitAct::None => {}
                    HitAct::FocusEdit(eh) => {
                        SetFocus(eh);
                    }
                    HitAct::Relayout => {
                        PANEL_STATE.with(|c| {
                            if let Ok(b) = c.try_borrow() {
                                if let Some(st) = b.as_ref() {
                                    apply_panel_geometry(st, None, None);
                                }
                            }
                        });
                        InvalidateRect(hwnd, std::ptr::null(), 1);
                    }
                    HitAct::EmitKeepOpen(cmd) => {
                        let target = PANEL_STATE.with(|c| {
                            c.try_borrow().ok().and_then(|b| b.as_ref().map(|s| (s.orb_hwnd_raw, s.cmd_queue.clone())))
                        });
                        if let Some((orb, q)) = target {
                            emit_cmd(orb, &q, cmd);
                        }
                    }
                    HitAct::CloseAndEmit(cmd) => {
                        let target = PANEL_STATE.with(|c| {
                            c.try_borrow().ok().and_then(|b| b.as_ref().map(|s| (s.orb_hwnd_raw, s.cmd_queue.clone())))
                        });
                        close_panel();
                        if let Some((orb, q)) = target {
                            emit_cmd(orb, &q, cmd);
                        }
                    }
                }
                0
            }
            WM_DESTROY => {
                PANEL_STATE.with(|c| {
                    if let Ok(mut b) = c.try_borrow_mut() {
                        if let Some(st) = b.take() {
                            if !st.edit_brush.is_null() {
                                DeleteObject(st.edit_brush);
                            }
                            if !st.font_ui.is_null() {
                                DeleteObject(st.font_ui);
                            }
                            if !st.font_bold.is_null() {
                                DeleteObject(st.font_bold);
                            }
                            if !st.font_small.is_null() {
                                DeleteObject(st.font_small);
                            }
                        }
                    }
                });
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn open_or_toggle_panel(
        snap: PanelOpenSnapshot,
        cmd_queue: Arc<Mutex<VecDeque<PanelCommand>>>,
    ) {
        if is_panel_open() {
            close_panel();
            return;
        }
        let view = load_brain_config_view(&snap.state_root);
        let pal = BobPalette::for_theme(snap.dark_mode);
        let lay = compute_panel_layout(snap.scale, 0, snap.paused_task_present, !view.env_keys.is_empty());
        let px = snap.anchor_x.clamp(12, (snap.screen_w - lay.width - 12).max(12));
        let py = snap.anchor_y.clamp(12, (snap.screen_h - lay.height - 12).max(12));

        unsafe {
            let cls = wide("BobPilotSettingsPanelRs");
            let hinst = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(panel_wnd_proc),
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
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                cls.as_ptr(),
                wide("BobPilot 设置").as_ptr(),
                WS_POPUP | WS_CLIPCHILDREN,
                px,
                py,
                lay.width,
                lay.height,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return;
            }
            let pref_round: u32 = 2;
            let _ = DwmSetWindowAttribute(hwnd, 33, &pref_round as *const _ as *const _, 4);
            let bd = rgb_cr(pal.line);
            let _ = DwmSetWindowAttribute(hwnd, 34, &bd as *const _ as *const _, 4);
            SetWindowDisplayAffinity(hwnd, if snap.stealth { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });

            let s = snap.scale.max(0.85);
            let font_ui = CreateFontW(-((13.0 * s).round() as i32), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide("Microsoft YaHei UI").as_ptr());
            let font_bold = CreateFontW(-((13.0 * s).round() as i32), 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide("Microsoft YaHei UI").as_ptr());
            let font_small = CreateFontW(-((12.0 * s).round() as i32), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide("Microsoft YaHei UI").as_ptr());
            let edit_brush = CreateSolidBrush(rgb_cr(pal.surface2));

            let mk_edit = |is_pwd: bool, initial: &str| -> HWND {
                let mut style = WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32;
                if is_pwd {
                    style |= ES_PASSWORD;
                }
                let h = CreateWindowExW(
                    0,
                    wide("EDIT").as_ptr(),
                    wide(initial).as_ptr(),
                    style,
                    0,
                    0,
                    80,
                    20,
                    hwnd,
                    std::ptr::null_mut(),
                    hinst,
                    std::ptr::null(),
                );
                SendMessageW(h, WM_SETFONT, font_ui as usize, 1);
                h
            };

            let model_edit = mk_edit(false, &view.model);
            let url_edit = mk_edit(false, &view.base_url);
            let key_edit = mk_edit(true, "");
            let cue = if view.has_key {
                format!("已保存 ({})，留空保留", view.key_hint)
            } else {
                "填入 API Key 或 env:VAR_NAME".to_string()
            };
            set_cue(key_edit, &cue);

            let active = ActivePanel {
                hwnd,
                orb_hwnd_raw: snap.orb_hwnd_raw,
                cmd_queue,
                state_root: snap.state_root,
                screen_w: snap.screen_w,
                screen_h: snap.screen_h,
                scale: snap.scale,
                dark_mode: snap.dark_mode,
                stealth: snap.stealth,
                tab: 0,
                hover_id: 0,
                hover_pt: (-1, -1),
                paused_task_present: snap.paused_task_present,
                control_mode: snap.control_mode,
                wechat_mode: snap.wechat_mode,
                resource_mode: snap.resource_mode,
                pin_input: snap.pin_input,
                is_stopped: snap.is_stopped,
                cur_provider: view.provider.clone(),
                cur_model: view.model,
                cur_has_key: view.has_key,
                form_provider: view.provider,
                form_allow_fallback: view.allow_fallback,
                form_key_hint: view.key_hint,
                env_keys: view.env_keys,
                status_msg: String::new(),
                status_is_err: false,
                model_edit,
                url_edit,
                key_edit,
                edit_brush,
                font_ui,
                font_bold,
                font_small,
            };

            PANEL_STATE.with(|c| {
                *c.borrow_mut() = Some(active);
            });
            PANEL_STATE.with(|c| {
                if let Ok(b) = c.try_borrow() {
                    if let Some(st) = b.as_ref() {
                        apply_panel_geometry(st, Some(px), Some(py));
                    }
                }
            });
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            InvalidateRect(hwnd, std::ptr::null(), 1);
        }
    }
}

#[cfg(windows)]
pub use win_impl::{close_panel, is_panel_open, open_or_toggle_panel, WM_PANEL_CMD};

#[cfg(not(windows))]
pub const WM_PANEL_CMD: u32 = 0;

#[cfg(not(windows))]
pub fn is_panel_open() -> bool {
    false
}

#[cfg(not(windows))]
pub fn close_panel() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_layout_fits_and_has_non_overlapping_tabs() {
        let lay0 = compute_panel_layout(1.25, 0, true, true);
        assert!(lay0.tab_quick.right() <= lay0.tab_model.x);
        assert!(lay0.resume_btn.is_some());
        assert!(lay0.btn_quit.bottom() <= lay0.height);

        let lay1 = compute_panel_layout(1.25, 1, false, true);
        assert!(lay1.model_box.bottom() < lay1.url_box.y);
        assert!(lay1.url_box.bottom() < lay1.key_box.y);
        assert!(lay1.save_btn.bottom() <= lay1.height);
    }

    #[test]
    fn panel_sdf_renders_bob_palette_and_toggle_states() {
        let lay = compute_panel_layout(1.0, 0, false, false);
        let mut buf_off = vec![0u8; (lay.width * lay.height * 4) as usize];
        let mut buf_on = vec![0u8; (lay.width * lay.height * 4) as usize];

        render_panel_surface(
            &mut buf_off,
            &lay,
            PanelRenderState {
                scale: 1.0,
                dark_mode: true,
                tab: 0,
                hover_pt: (-1, -1),
                brain_has_key: true,
                control_mode: "copilot",
                wechat_mode: "readonly",
                resource_mode: "balanced",
                pin_input: false,
                stealth: true,
                is_stopped: false,
                form_provider: "deepseek",
                form_allow_fallback: false,
            },
        );
        render_panel_surface(
            &mut buf_on,
            &lay,
            PanelRenderState {
                scale: 1.0,
                dark_mode: true,
                tab: 0,
                hover_pt: (-1, -1),
                brain_has_key: true,
                control_mode: "copilot",
                wechat_mode: "readonly",
                resource_mode: "balanced",
                pin_input: true,
                stealth: true,
                is_stopped: false,
                form_provider: "deepseek",
                form_allow_fallback: false,
            },
        );

        let tr = toggle_rect_for_row(lay.toggle_pin, 1.0);
        let idx = (((tr.y + tr.h / 2) * lay.width + tr.x + 6) * 4) as usize;
        // ON toggle track uses Bob dark accent blue (75,125,255) -> B > R
        assert!(buf_on[idx] > buf_on[idx + 2]);
        assert_ne!(
            (buf_off[idx], buf_off[idx + 1], buf_off[idx + 2]),
            (buf_on[idx], buf_on[idx + 1], buf_on[idx + 2])
        );
    }

    #[test]
    fn hover_zone_id_groups_same_button_and_returns_zero_on_padding() {
        let lay = compute_panel_layout(1.0, 0, false, false);
        let id1 = hover_zone_id(&lay, 0, lay.action_copy.x + 2, lay.action_copy.y + 2);
        let id2 = hover_zone_id(&lay, 0, lay.action_copy.right() - 2, lay.action_copy.bottom() - 2);
        assert!(id1 > 0 && id1 == id2);
        assert_eq!(hover_zone_id(&lay, 0, 1, 1), 0);
    }
}
