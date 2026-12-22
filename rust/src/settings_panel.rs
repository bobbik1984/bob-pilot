//! Sleek minimal single-column right-click menu (`256px` wide, zero Win32 child `EDIT` controls).
//! Detailed model/thinking/key/telemetry controls live in the embedded Geek Advanced Web Console (`console.rs`).

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelCommand {
    ResumePaused,
    AskPoint,
    AskRegion,
    OpenAdvancedConsole,
    SetControlMode(String),
    SetWechatMode(String),
    TogglePinInput,
    ToggleStealth,
    ToggleTheme,
    CopyAgentConnect,
    OpenWorkEdge,
    ClearHistory,
    ToggleKillSwitch,
    Quit,
}

#[derive(Debug, Clone)]
pub struct PanelOpenSnapshot {
    pub state_root: PathBuf,
    pub orb_hwnd_raw: isize,
    pub anchor_x: i32,
    pub anchor_y: i32,
    pub work_area: (i32, i32, i32, i32),
    pub scale: f32,
    pub dark_mode: bool,
    pub control_mode: String,
    pub wechat_mode: String,
    pub pin_input: bool,
    pub stealth: bool,
    pub protected_count: usize,
    #[allow(dead_code)]
    pub is_stopped: bool,
    pub paused_task_present: bool,
    pub working: bool,
    pub english: bool,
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
                surface: (20.0, 20.0, 20.0),
                surface2: (30.0, 30.0, 30.0),
                surface3: (44.0, 44.0, 44.0),
                text: (244.0, 244.0, 244.0),
                muted: (154.0, 154.0, 154.0),
                line: (42.0, 42.0, 42.0),
                accent: (242.0, 242.0, 242.0),
                accent_soft: (34.0, 34.0, 34.0),
                accent_ink: (20.0, 20.0, 20.0),
                danger: (230.0, 230.0, 230.0),
                danger_soft: (42.0, 42.0, 42.0),
                ok: (236.0, 236.0, 236.0),
                warn: (186.0, 186.0, 186.0),
                warn_soft: (40.0, 40.0, 40.0),
            }
        } else {
            Self {
                surface: (255.0, 255.0, 255.0),
                surface2: (243.0, 243.0, 243.0),
                surface3: (230.0, 230.0, 230.0),
                text: (18.0, 18.0, 18.0),
                muted: (110.0, 110.0, 110.0),
                line: (228.0, 228.0, 228.0),
                accent: (22.0, 22.0, 22.0),
                accent_soft: (240.0, 240.0, 240.0),
                accent_ink: (255.0, 255.0, 255.0),
                danger: (28.0, 28.0, 28.0),
                danger_soft: (238.0, 238.0, 238.0),
                ok: (28.0, 28.0, 28.0),
                warn: (82.0, 82.0, 82.0),
                warn_soft: (236.0, 236.0, 236.0),
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct MenuLayout {
    pub width: i32,
    pub height: i32,
    pub pad: i32,
    pub header_card: PanelRect,
    pub resume_btn: Option<PanelRect>,
    pub ctrl_label_y: i32,
    pub ctrl_group: PanelRect,
    pub ctrl_segs: [PanelRect; 4],
    pub wx_label_y: i32,
    pub wx_group: PanelRect,
    pub wx_segs: [PanelRect; 3],
    pub div1_y: i32,
    pub toggle_pin: PanelRect,
    pub toggle_stealth: PanelRect,
    pub toggle_theme: PanelRect,
    pub div2_y: i32,
    pub row_point: PanelRect,
    pub row_region: PanelRect,
    pub row_advanced: PanelRect,
    pub row_edge: PanelRect,
    pub row_copy: PanelRect,
    pub row_clear: PanelRect,
    pub div3_y: i32,
    pub btn_kill: PanelRect,
    pub btn_quit: PanelRect,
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

pub fn compute_menu_layout(scale: f32, paused_task_present: bool) -> MenuLayout {
    let s = |v: f32| (v * scale.max(0.85)).round() as i32;
    let width = s(256.0);
    let pad = s(10.0);
    let inner_w = width - pad * 2;
    let mut y = pad;

    let header_card = PanelRect::new(pad, y, inner_w, s(40.0));
    y = header_card.bottom() + s(8.0);

    let resume_btn = if paused_task_present {
        let r = PanelRect::new(pad, y, inner_w, s(32.0));
        y = r.bottom() + s(8.0);
        Some(r)
    } else {
        None
    };

    let ctrl_label_y = y;
    y += s(16.0);
    let ctrl_group = PanelRect::new(pad, y, inner_w, s(28.0));
    let ctrl_segs = split_segments::<4>(ctrl_group, s(2.0));
    y = ctrl_group.bottom() + s(8.0);

    let wx_label_y = y;
    y += s(16.0);
    let wx_group = PanelRect::new(pad, y, inner_w, s(28.0));
    let wx_segs = split_segments::<3>(wx_group, s(2.0));
    y = wx_group.bottom() + s(8.0);

    let div1_y = y;
    y += s(7.0);

    let row_h = s(30.0);
    let toggle_pin = PanelRect::new(pad, y, inner_w, row_h);
    y = toggle_pin.bottom() + s(1.0);
    let toggle_stealth = PanelRect::new(pad, y, inner_w, row_h);
    y = toggle_stealth.bottom() + s(1.0);
    let toggle_theme = PanelRect::new(pad, y, inner_w, row_h);
    y = toggle_theme.bottom() + s(6.0);

    let div2_y = y;
    y += s(7.0);

    let act_h = s(29.0);
    let row_advanced = PanelRect::new(pad, y, inner_w, act_h);
    y = row_advanced.bottom() + s(1.0);
    let half = (inner_w - s(4.0)) / 2;
    let row_point = PanelRect::new(pad, y, half, act_h);
    let row_region = PanelRect::new(pad + inner_w - half, y, half, act_h);
    y = row_point.bottom() + s(1.0);
    let row_edge = PanelRect::new(pad, y, inner_w, act_h);
    y = row_edge.bottom() + s(1.0);
    let row_copy = PanelRect::new(pad, y, inner_w, act_h);
    y = row_copy.bottom() + s(1.0);
    let row_clear = PanelRect::new(pad, y, inner_w, act_h);
    y = row_clear.bottom() + s(6.0);

    let div3_y = y;
    y += s(7.0);

    let gap = s(8.0);
    let half_w = (inner_w - gap) / 2;
    let btn_kill = PanelRect::new(pad, y, half_w, s(30.0));
    let btn_quit = PanelRect::new(pad + half_w + gap, y, inner_w - half_w - gap, s(30.0));
    y = btn_kill.bottom() + pad;

    MenuLayout {
        width,
        height: y,
        pad,
        header_card,
        resume_btn,
        ctrl_label_y,
        ctrl_group,
        ctrl_segs,
        wx_label_y,
        wx_group,
        wx_segs,
        div1_y,
        toggle_pin,
        toggle_stealth,
        toggle_theme,
        div2_y,
        row_point, row_region,
        row_advanced,
        row_edge,
        row_copy,
        row_clear,
        div3_y,
        btn_kill,
        btn_quit,
    }
}

pub fn hover_zone_id(layout: &MenuLayout, px: i32, py: i32) -> u16 {
    if layout.header_card.contains(px, py) { return 1; }
    if layout.resume_btn.map(|r| r.contains(px, py)).unwrap_or(false) { return 2; }
    for (i, r) in layout.ctrl_segs.iter().enumerate() {
        if r.contains(px, py) { return 10 + i as u16; }
    }
    for (i, r) in layout.wx_segs.iter().enumerate() {
        if r.contains(px, py) { return 20 + i as u16; }
    }
    if layout.toggle_pin.contains(px, py) { return 30; }
    if layout.toggle_stealth.contains(px, py) { return 31; }
    if layout.toggle_theme.contains(px, py) { return 32; }
    if layout.row_point.contains(px, py) { return 44; }
    if layout.row_region.contains(px, py) { return 45; }
    if layout.row_advanced.contains(px, py) { return 40; }
    if layout.row_edge.contains(px, py) { return 41; }
    if layout.row_copy.contains(px, py) { return 42; }
    if layout.row_clear.contains(px, py) { return 43; }
    if layout.btn_kill.contains(px, py) { return 50; }
    if layout.btn_quit.contains(px, py) { return 51; }
    0
}

#[derive(Debug, Clone)]
pub struct MenuRenderState {
    pub dark_mode: bool,
    pub control_mode: String,
    pub wechat_mode: String,
    pub pin_input: bool,
    pub stealth: bool,
    #[allow(dead_code)]
    pub is_stopped: bool,
    pub has_key: bool,
    pub hover_x: i32,
    pub hover_y: i32,
}

fn fill_round_rect_bgra(
    buf: &mut [u8],
    bw: u32,
    bh: u32,
    rect: PanelRect,
    radius: f32,
    color: (f32, f32, f32),
    alpha: f32,
) {
    let x0 = rect.x.max(0) as usize;
    let y0 = rect.y.max(0) as usize;
    let x1 = rect.right().min(bw as i32).max(0) as usize;
    let y1 = rect.bottom().min(bh as i32).max(0) as usize;
    let cx = rect.x as f32 + rect.w as f32 / 2.0;
    let cy = rect.y as f32 + rect.h as f32 / 2.0;
    let hx = (rect.w as f32 / 2.0 - radius).max(0.0);
    let hy = (rect.h as f32 / 2.0 - radius).max(0.0);
    let wi = bw as usize;

    for py in y0..y1 {
        let dy = (py as f32 + 0.5 - cy).abs() - hy;
        for px in x0..x1 {
            let dx = (px as f32 + 0.5 - cx).abs() - hx;
            let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
            let cov = (0.5 - dist).clamp(0.0, 1.0) * alpha.clamp(0.0, 1.0);
            if cov <= 0.002 { continue; }
            let idx = (py * wi + px) * 4;
            let inv = 1.0 - cov;
            buf[idx] = (color.2 * cov + buf[idx] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            buf[idx + 1] = (color.1 * cov + buf[idx + 1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            buf[idx + 2] = (color.0 * cov + buf[idx + 2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            buf[idx + 3] = 255;
        }
    }
}

fn fill_circle_bgra(
    buf: &mut [u8],
    bw: u32,
    bh: u32,
    cx: f32,
    cy: f32,
    r: f32,
    color: (f32, f32, f32),
    alpha: f32,
) {
    let x0 = (cx - r - 1.5).floor().max(0.0) as usize;
    let y0 = (cy - r - 1.5).floor().max(0.0) as usize;
    let x1 = (cx + r + 1.5).ceil().min(bw as f32).max(0.0) as usize;
    let y1 = (cy + r + 1.5).ceil().min(bh as f32).max(0.0) as usize;
    let wi = bw as usize;
    for py in y0..y1 {
        let dy = py as f32 + 0.5 - cy;
        for px in x0..x1 {
            let dx = px as f32 + 0.5 - cx;
            let cov = (r + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0) * alpha.clamp(0.0, 1.0);
            if cov <= 0.002 { continue; }
            let idx = (py * wi + px) * 4;
            let inv = 1.0 - cov;
            buf[idx] = (color.2 * cov + buf[idx] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            buf[idx + 1] = (color.1 * cov + buf[idx + 1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            buf[idx + 2] = (color.0 * cov + buf[idx + 2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            buf[idx + 3] = 255;
        }
    }
}

fn fill_toggle_switch(
    buf: &mut [u8],
    bw: u32,
    bh: u32,
    right_x: i32,
    center_y: i32,
    scale: f32,
    on: bool,
    pal: BobPalette,
) {
    let sw = (30.0 * scale).round() as i32;
    let sh = (17.0 * scale).round() as i32;
    let rect = PanelRect::new(right_x - sw, center_y - sh / 2, sw, sh);
    let track = if on { pal.accent } else { pal.surface3 };
    fill_round_rect_bgra(buf, bw, bh, rect, sh as f32 / 2.0, track, 1.0);
    let knob_r = sh as f32 / 2.0 - 2.1 * scale;
    let knob_x = if on {
        rect.right() as f32 - sh as f32 / 2.0
    } else {
        rect.x as f32 + sh as f32 / 2.0
    };
    let knob_col = if on { pal.accent_ink } else { pal.muted };
    fill_circle_bgra(buf, bw, bh, knob_x, center_y as f32, knob_r, knob_col, 1.0);
}

fn draw_divider(buf: &mut [u8], bw: u32, bh: u32, x0: i32, x1: i32, y: i32, color: (f32, f32, f32)) {
    if y < 0 || y >= bh as i32 { return; }
    let wi = bw as usize;
    let xs = x0.max(0) as usize;
    let xe = x1.min(bw as i32).max(0) as usize;
    for px in xs..xe {
        let idx = (y as usize * wi + px) * 4;
        buf[idx] = color.2.round() as u8;
        buf[idx + 1] = color.1.round() as u8;
        buf[idx + 2] = color.0.round() as u8;
        buf[idx + 3] = 255;
    }
}

pub fn render_menu_bgra(buf: &mut [u8], layout: &MenuLayout, st: &MenuRenderState, scale: f32) {
    let bw = layout.width as u32;
    let bh = layout.height as u32;
    let pal = BobPalette::for_theme(st.dark_mode);
    let r_sm = 6.0 * scale;
    let r_md = 9.0 * scale;

    // Solid base + subtle border
    for p in buf.chunks_exact_mut(4) {
        p[0] = pal.surface.2.round() as u8;
        p[1] = pal.surface.1.round() as u8;
        p[2] = pal.surface.0.round() as u8;
        p[3] = 255;
    }

    // Header brain card
    let h_hov = layout.header_card.contains(st.hover_x, st.hover_y);
    fill_round_rect_bgra(buf, bw, bh, layout.header_card, r_md, if h_hov { pal.surface3 } else { pal.surface2 }, 1.0);
    let dot_col = if st.has_key { pal.ok } else { pal.warn };
    fill_circle_bgra(
        buf, bw, bh,
        layout.header_card.x as f32 + 12.0 * scale,
        layout.header_card.y as f32 + layout.header_card.h as f32 / 2.0,
        3.6 * scale,
        dot_col,
        1.0,
    );

    if let Some(rb) = layout.resume_btn {
        let hov = rb.contains(st.hover_x, st.hover_y);
        fill_round_rect_bgra(buf, bw, bh, rb, r_sm, if hov { pal.warn } else { pal.warn_soft }, 1.0);
    }

    let draw_segs = |buf: &mut [u8], group: PanelRect, segs: &[PanelRect], active: usize| {
        fill_round_rect_bgra(buf, bw, bh, group, r_sm, pal.surface2, 1.0);
        for (i, seg) in segs.iter().enumerate() {
            if i == active {
                fill_round_rect_bgra(buf, bw, bh, *seg, r_sm - 1.5, pal.accent, 1.0);
            } else if seg.contains(st.hover_x, st.hover_y) {
                fill_round_rect_bgra(buf, bw, bh, *seg, r_sm - 1.5, pal.surface3, 1.0);
            }
        }
    };

    let ctrl_idx = match st.control_mode.as_str() { "observe" => 0, "tutor" => 1, "copilot" => 2, _ => 3 };
    draw_segs(buf, layout.ctrl_group, &layout.ctrl_segs, ctrl_idx);

    let wx_idx = match st.wechat_mode.as_str() { "readonly" => 0, "draft_assist" => 1, _ => 2 };
    draw_segs(buf, layout.wx_group, &layout.wx_segs, wx_idx);

    draw_divider(buf, bw, bh, layout.pad, layout.width - layout.pad, layout.div1_y, pal.line);

    for (rect, on) in [
        (layout.toggle_pin, st.pin_input),
        (layout.toggle_stealth, st.stealth),
        (layout.toggle_theme, st.dark_mode),
    ] {
        if rect.contains(st.hover_x, st.hover_y) {
            fill_round_rect_bgra(buf, bw, bh, rect, r_sm, pal.surface2, 1.0);
        }
        fill_toggle_switch(buf, bw, bh, rect.right() - (6.0 * scale).round() as i32, rect.y + rect.h / 2, scale, on, pal);
    }

    draw_divider(buf, bw, bh, layout.pad, layout.width - layout.pad, layout.div2_y, pal.line);

    // Highlight Advanced Console row softly
    let adv_hov = layout.row_advanced.contains(st.hover_x, st.hover_y);
    fill_round_rect_bgra(
        buf, bw, bh, layout.row_advanced, r_sm,
        if adv_hov { pal.accent } else { pal.accent_soft },
        1.0,
    );
    for rect in [layout.row_point,layout.row_region,layout.row_edge, layout.row_copy, layout.row_clear] {
        if rect.contains(st.hover_x, st.hover_y) {
            fill_round_rect_bgra(buf, bw, bh, rect, r_sm, pal.surface2, 1.0);
        }
    }

    draw_divider(buf, bw, bh, layout.pad, layout.width - layout.pad, layout.div3_y, pal.line);

    let kill_hov = layout.btn_kill.contains(st.hover_x, st.hover_y);
    fill_round_rect_bgra(buf, bw, bh, layout.btn_kill, r_sm, if kill_hov { pal.danger } else { pal.danger_soft }, 1.0);
    let quit_hov = layout.btn_quit.contains(st.hover_x, st.hover_y);
    fill_round_rect_bgra(buf, bw, bh, layout.btn_quit, r_sm, if quit_hov { pal.surface3 } else { pal.surface2 }, 1.0);
}

#[cfg(windows)]
mod win32_menu {
    use super::*;
    use crate::brain::BrainConfig;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE};
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject,
        DrawTextW, InvalidateRect, SelectObject, SetBkMode, SetTextColor, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
        DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, HFONT, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
    };
    use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, LoadCursorW, PostMessageW, RegisterClassW, SetCursor,
        SetForegroundWindow, SetWindowDisplayAffinity, ShowWindow, WDA_EXCLUDEFROMCAPTURE,
        WM_ACTIVATE, WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_PAINT,
        WM_SETCURSOR, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, IDC_ARROW, IDC_HAND,
        SW_SHOW,
    };

    pub const WM_PANEL_CMD: u32 = 0x8000 + 71;

    struct ActiveMenu {
        hwnd: HWND,
        orb_hwnd: HWND,
        cmd_queue: Arc<Mutex<VecDeque<PanelCommand>>>,
        layout: MenuLayout,
        scale: f32,
        dark_mode: bool,
        control_mode: String,
        wechat_mode: String,
        pin_input: bool,
        stealth: bool,
        protected_count: usize,
        is_stopped: bool,
        #[allow(dead_code)]
        paused_task_present: bool,
        working: bool,
        english: bool,
        model_label: String,
        has_key: bool,
        hover_x: i32,
        hover_y: i32,
        hover_zone: u16,
        font_ui: HFONT,
        font_sm: HFONT,
        font_bold: HFONT,
    }

    thread_local! {
        static MENU: RefCell<Option<ActiveMenu>> = const { RefCell::new(None) };
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn rgb_u32(c: (f32, f32, f32)) -> u32 {
        (c.0.round() as u32) | ((c.1.round() as u32) << 8) | ((c.2.round() as u32) << 16)
    }

    unsafe fn make_font(px: i32, weight: i32) -> HFONT {
        let face = wide("Microsoft YaHei UI");
        CreateFontW(px, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr())
    }

    unsafe fn draw_lbl(
        hdc: windows_sys::Win32::Graphics::Gdi::HDC,
        font: HFONT,
        rect: PanelRect,
        text: &str,
        color: (f32, f32, f32),
        flags: u32,
    ) {
        let old = SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, rgb_u32(color));
        let mut tw = wide(text);
        let mut r = RECT {
            left: rect.x,
            top: rect.y,
            right: rect.right(),
            bottom: rect.bottom(),
        };
        DrawTextW(hdc, tw.as_mut_ptr(), tw.len().saturating_sub(1) as i32, &mut r, flags | DT_NOPREFIX);
        SelectObject(hdc, old);
    }

    fn emit(cmd: PanelCommand) {
        let target = MENU.with(|cell| {
            let b = cell.borrow();
            let m = b.as_ref()?;
            if let Ok(mut q) = m.cmd_queue.lock() {
                q.push_back(cmd);
            }
            Some(m.orb_hwnd)
        });
        if let Some(orb) = target {
            unsafe { PostMessageW(orb, WM_PANEL_CMD, 0, 0); }
        }
    }

    pub fn is_panel_open() -> bool {
        MENU.with(|cell| cell.borrow().is_some())
    }

    pub fn close_panel() {
        let hwnd_opt = MENU.with(|cell| {
            cell.borrow_mut().take().map(|m| {
                unsafe {
                    DeleteObject(m.font_ui);
                    DeleteObject(m.font_sm);
                    DeleteObject(m.font_bold);
                }
                m.hwnd
            })
        });
        if let Some(h) = hwnd_opt {
            unsafe { DestroyWindow(h); }
        }
    }

    unsafe extern "system" fn menu_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_ERASEBKGND => 1,
            WM_ACTIVATE => {
                if (wparam & 0xFFFF) == 0 {
                    close_panel();
                }
                0
            }
            WM_SETCURSOR => {
                let z = MENU.with(|c| c.borrow().as_ref().map(|m| m.hover_zone).unwrap_or(0));
                SetCursor(LoadCursorW(std::ptr::null_mut(), if z != 0 { IDC_HAND } else { IDC_ARROW }));
                1
            }
            WM_MOUSEMOVE => {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let dirty = MENU.with(|cell| {
                    let mut b = cell.borrow_mut();
                    let Some(m) = b.as_mut() else { return false };
                    m.hover_x = x;
                    m.hover_y = y;
                    let next_z = hover_zone_id(&m.layout, x, y);
                    if next_z != m.hover_zone {
                        m.hover_zone = next_z;
                        true
                    } else {
                        false
                    }
                });
                if dirty {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                0
            }
            WM_LBUTTONDOWN => {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let z = MENU.with(|cell| {
                    cell.borrow().as_ref().map(|m| hover_zone_id(&m.layout, x, y)).unwrap_or(0)
                });
                match z {
                    1 | 40 => { emit(PanelCommand::OpenAdvancedConsole); close_panel(); }
                    2 => { emit(PanelCommand::ResumePaused); close_panel(); }
                    10 => { emit(PanelCommand::SetControlMode("observe".into())); close_panel(); }
                    11 => { emit(PanelCommand::SetControlMode("tutor".into())); close_panel(); }
                    12 => { emit(PanelCommand::SetControlMode("copilot".into())); close_panel(); }
                    13 => { emit(PanelCommand::SetControlMode("auto".into())); close_panel(); }
                    20 => { emit(PanelCommand::SetWechatMode("readonly".into())); close_panel(); }
                    21 => { emit(PanelCommand::SetWechatMode("draft_assist".into())); close_panel(); }
                    22 => { emit(PanelCommand::SetWechatMode("interactive_confirm".into())); close_panel(); }
                    30 => { emit(PanelCommand::TogglePinInput); close_panel(); }
                    31 => { emit(PanelCommand::ToggleStealth); close_panel(); }
                    32 => { emit(PanelCommand::ToggleTheme); close_panel(); }
                    41 => { emit(PanelCommand::OpenWorkEdge); close_panel(); }
                    42 => { emit(PanelCommand::CopyAgentConnect); close_panel(); }
                    44 => { emit(PanelCommand::AskPoint); close_panel(); }
                    45 => { emit(PanelCommand::AskRegion); close_panel(); }
                    43 => { emit(PanelCommand::ClearHistory); close_panel(); }
                    50 => { emit(PanelCommand::ToggleKillSwitch); close_panel(); }
                    51 => { emit(PanelCommand::Quit); close_panel(); }
                    _ => {}
                }
                0
            }
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                MENU.with(|cell| {
                    let b = cell.borrow();
                    let Some(m) = b.as_ref() else { return };
                    let w = m.layout.width;
                    let h = m.layout.height;
                    let s = m.scale;
                    let pal = BobPalette::for_theme(m.dark_mode);
                    let rs = MenuRenderState {
                        dark_mode: m.dark_mode,
                        control_mode: m.control_mode.clone(),
                        wechat_mode: m.wechat_mode.clone(),
                        pin_input: m.pin_input,
                        stealth: m.stealth,
                        is_stopped: m.is_stopped,
                        has_key: m.has_key,
                        hover_x: m.hover_x,
                        hover_y: m.hover_y,
                    };
                    let mut buf = vec![0u8; (w * h * 4) as usize];
                    render_menu_bgra(&mut buf, &m.layout, &rs, s);

                    let mem_dc = CreateCompatibleDC(hdc);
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
                    let hbm = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                    if !hbm.is_null() && !bits.is_null() {
                        let old = SelectObject(mem_dc, hbm);
                        std::ptr::copy_nonoverlapping(buf.as_ptr(), bits as *mut u8, buf.len());

                        // Header text
                        let hl = PanelRect::new(
                            m.layout.header_card.x + (22.0 * s).round() as i32,
                            m.layout.header_card.y,
                            m.layout.header_card.w - (72.0 * s).round() as i32,
                            m.layout.header_card.h,
                        );
                        draw_lbl(mem_dc, m.font_bold, hl, &m.model_label, pal.text, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                        let hr = PanelRect::new(m.layout.header_card.right() - (54.0 * s).round() as i32, m.layout.header_card.y, (46.0 * s).round() as i32, m.layout.header_card.h);
                        draw_lbl(mem_dc, m.font_sm, hr, "高级 ↗", pal.muted, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);

                        if let Some(rb) = m.layout.resume_btn {
                            let col = if rb.contains(m.hover_x, m.hover_y) {
                                pal.accent_ink
                            } else {
                                pal.text
                            };
                            draw_lbl(
                                mem_dc,
                                m.font_bold,
                                rb,
                                match (m.working, m.english) {
                                    (true, true) => "Pause",
                                    (true, false) => "暂停任务",
                                    (false, true) => "Resume",
                                    _ => "▶ 继续暂停的任务",
                                },
                                col,
                                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            );
                        }

                        draw_lbl(mem_dc, m.font_sm, PanelRect::new(m.layout.pad + 2, m.layout.ctrl_label_y, 120, 16), "权限", pal.muted, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                        let ctrl_idx = match m.control_mode.as_str() { "observe" => 0, "tutor" => 1, "copilot" => 2, _ => 3 };
                        for (i, lbl) in ["只看", "指引", "协作", "代办"].iter().enumerate() {
                            let col = if i == ctrl_idx { pal.accent_ink } else { pal.text };
                            draw_lbl(mem_dc, m.font_sm, m.layout.ctrl_segs[i], lbl, col, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                        }

                        draw_lbl(mem_dc, m.font_sm, PanelRect::new(m.layout.pad + 2, m.layout.wx_label_y, 120, 16), "微信", pal.muted, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                        let wx_idx = match m.wechat_mode.as_str() { "readonly" => 0, "draft_assist" => 1, _ => 2 };
                        for (i, lbl) in ["只读", "草稿", "确认"].iter().enumerate() {
                            let col = if i == wx_idx { pal.accent_ink } else { pal.text };
                            draw_lbl(mem_dc, m.font_sm, m.layout.wx_segs[i], lbl, col, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                        }

                        let lp = (8.0 * s).round() as i32;
                        let protection = if m.stealth && m.protected_count < 4 {
                            format!("截屏隐身（{}/4 窗口）", m.protected_count)
                        } else if !m.stealth && m.protected_count > 0 {
                            format!("仍有 {} 个窗口隐身", m.protected_count)
                        } else {
                            "截屏隐身".to_owned()
                        };
                        for (r, lbl) in [
                            (m.layout.toggle_pin, "固定显示输入框"),
                            (m.layout.toggle_stealth, protection.as_str()),
                            (m.layout.toggle_theme, "深色外观"),
                        ] {
                            let tr = PanelRect::new(r.x + lp, r.y, r.w - (48.0 * s).round() as i32, r.h);
                            draw_lbl(mem_dc, m.font_ui, tr, lbl, pal.text, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                        }

                        let adv_hov = m.layout.row_advanced.contains(m.hover_x, m.hover_y);
                        let adv_tr = PanelRect::new(m.layout.row_advanced.x + lp, m.layout.row_advanced.y, m.layout.row_advanced.w - lp * 2, m.layout.row_advanced.h);
                        draw_lbl(
                            mem_dc, m.font_bold, adv_tr, "⚙ 高级设置与模型…",
                            if adv_hov { pal.accent_ink } else { pal.text },
                            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                        );

                        for (r, lbl) in [
                            (m.layout.row_point, if m.english { "Ask at point" } else { "指向提问" }),
                            (m.layout.row_region, if m.english { "Ask region" } else { "框选提问" }),
                            (m.layout.row_edge, "打开专用工作浏览器"),
                            (m.layout.row_copy, "复制给其他 AI 接入"),
                            (m.layout.row_clear, "清空当前对话"),
                        ] {
                            let tr = PanelRect::new(r.x + lp, r.y, r.w - lp * 2, r.h);
                            draw_lbl(mem_dc, m.font_ui, tr, lbl, pal.text, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                        }

                        let kill_hov = m.layout.btn_kill.contains(m.hover_x, m.hover_y);
                        let kill_lbl = if m.is_stopped { "解除急停" } else { "急停" };
                        draw_lbl(mem_dc, m.font_bold, m.layout.btn_kill, kill_lbl, if kill_hov { pal.accent_ink } else { pal.text }, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                        draw_lbl(mem_dc, m.font_ui, m.layout.btn_quit, "退出", pal.muted, DT_CENTER | DT_VCENTER | DT_SINGLELINE);

                        BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
                        SelectObject(mem_dc, old);
                        DeleteObject(hbm);
                    }
                    DeleteDC(mem_dc);
                });
                EndPaint(hwnd, &ps);
                0
            }
            WM_DESTROY => 0,
            _ => windows_sys::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn open_or_toggle_panel(snap: PanelOpenSnapshot, cmd_queue: Arc<Mutex<VecDeque<PanelCommand>>>) {
        if is_panel_open() {
            close_panel();
            return;
        }
        let (model, thinking, has_key) = BrainConfig::menu_summary(&snap.state_root);
        let tl = match thinking.as_str() {
            "off" => "关思考",
            "minimal" => "极简",
            "low" => "轻思考",
            "medium" => "适中",
            "high" => "深思考",
            "xhigh" => "极致",
            "auto" => "厂商默认",
            "on" => "开启",
            other => other,
        };
        let model_label = format!("{model} · {tl}");
        let layout = compute_menu_layout(snap.scale, snap.paused_task_present);

        let (left, top, right, bottom) = snap.work_area;
        let x = snap.anchor_x.min(right - layout.width - 8).max(left + 8);
        let y = snap.anchor_y.min(bottom - layout.height - 8).max(top + 8);

        unsafe {
            let cls = wide("BobPilotContextMenuRs");
            let hinst = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(menu_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: crate::hud::window_icon(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: cls.as_ptr(),
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                cls.as_ptr(),
                cls.as_ptr(),
                WS_POPUP,
                x, y, layout.width, layout.height,
                std::ptr::null_mut(), std::ptr::null_mut(), hinst, std::ptr::null(),
            );
            if hwnd.is_null() {
                return;
            }
            let pref: i32 = 2; // DWMWCP_ROUND
            DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &pref as *const _ as *const _, 4);
            if snap.stealth {
                SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            }
            let s = snap.scale.max(0.85);
            let font_ui = make_font((14.5 * s).round() as i32, 400);
            let font_sm = make_font((12.5 * s).round() as i32, 500);
            let font_bold = make_font((13.5 * s).round() as i32, 600);

            MENU.with(|cell| {
                *cell.borrow_mut() = Some(ActiveMenu {
                    hwnd,
                    orb_hwnd: snap.orb_hwnd_raw as HWND,
                    cmd_queue,
                    layout,
                    scale: s,
                    dark_mode: snap.dark_mode,
                    control_mode: snap.control_mode,
                    wechat_mode: snap.wechat_mode,
                    pin_input: snap.pin_input,
                    stealth: snap.stealth,
                    protected_count: snap.protected_count,
                    is_stopped: snap.is_stopped,
                    paused_task_present: snap.paused_task_present,
                    working: snap.working,
                    english: snap.english,
                    model_label,
                    has_key,
                    hover_x: -1,
                    hover_y: -1,
                    hover_zone: 0,
                    font_ui,
                    font_sm,
                    font_bold,
                });
            });
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        }
    }
}

#[cfg(windows)]
pub use win32_menu::{close_panel, is_panel_open, open_or_toggle_panel, WM_PANEL_CMD};

#[cfg(not(windows))]
pub const WM_PANEL_CMD: u32 = 0x8000 + 71;
#[cfg(not(windows))]
pub fn is_panel_open() -> bool { false }
#[cfg(not(windows))]
pub fn close_panel() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleek_menu_layout_fits_compactly_with_no_overlap() {
        let l = compute_menu_layout(1.0, true);
        assert_eq!(l.width, 256);
        assert!(l.height < 520, "menu should stay sleek & compact, got {}", l.height);
        assert!(l.header_card.bottom() < l.resume_btn.unwrap().y + 1);
        assert!(l.row_advanced.bottom() <= l.row_point.y && l.row_region.bottom() <= l.row_edge.y);
        assert_eq!(hover_zone_id(&l,l.row_point.x+4,l.row_point.y+4),44);
        assert_eq!(hover_zone_id(&l,l.row_region.x+4,l.row_region.y+4),45);
        assert!(l.btn_kill.right() < l.btn_quit.x);
    }

    #[test]
    fn hover_zone_groups_controls_and_returns_zero_on_padding() {
        let l = compute_menu_layout(1.0, false);
        assert_eq!(hover_zone_id(&l, 1, 1), 0);
        assert_eq!(hover_zone_id(&l, l.header_card.x + 8, l.header_card.y + 8), 1);
        assert_eq!(hover_zone_id(&l, l.row_advanced.x + 8, l.row_advanced.y + 8), 40);
        assert_eq!(hover_zone_id(&l, l.btn_quit.x + 8, l.btn_quit.y + 8), 51);
    }

    #[test]
    fn menu_sdf_renders_bob_palette_cleanly() {
        let l = compute_menu_layout(1.0, false);
        let st = MenuRenderState {
            dark_mode: true,
            control_mode: "copilot".into(),
            wechat_mode: "readonly".into(),
            pin_input: true,
            stealth: true,
            is_stopped: false,
            has_key: true,
            hover_x: -1,
            hover_y: -1,
        };
        let mut buf = vec![0u8; (l.width * l.height * 4) as usize];
        render_menu_bgra(&mut buf, &l, &st, 1.0);
        assert_eq!(buf[3], 255);
    }
}
