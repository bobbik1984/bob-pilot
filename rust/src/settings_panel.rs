//! Sleek minimal single-column right-click menu (`280 logical px` wide, zero Win32 child `EDIT` controls).
//! Detailed model/thinking/key/telemetry controls live in the embedded Geek Advanced Web Console (`console.rs`).

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelCommand {
    ResumePaused,
    AskPoint,
    AskMotion,
    Standby,
    AskRegion,
    OpenAdvancedConsole,
    SetControlMode(String),
    TogglePinInput,
    Minimize,
    ToggleTheme,
    CopyAgentConnect,
    OpenWorkEdge,
    DebugHistory,
    ExportDiagnostic,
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
    pub pin_input: bool,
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
    pub toggle_control: PanelRect,
    pub div1_y: i32,
    pub toggle_pin: PanelRect,
    pub row_minimize: PanelRect,
    pub row_history: PanelRect,
    pub toggle_theme: PanelRect,
    pub div2_y: i32,
    pub row_watch: PanelRect,
    pub row_motion: PanelRect,
    pub row_point: PanelRect,
    pub row_region: PanelRect,
    pub row_advanced: PanelRect,
    pub row_export: PanelRect,
    pub row_edge: PanelRect,
    pub row_copy: PanelRect,
    pub row_clear: PanelRect,
    pub div3_y: i32,
    pub btn_kill: PanelRect,
    pub btn_quit: PanelRect,
}

fn menu_for_work_area(scale: f32, paused: bool, available: i32) -> MenuLayout {
    let layout = compute_menu_layout(scale, paused, 0);
    if layout.height <= available {
        return layout;
    }
    // Short work areas lose vertical padding first, never character height.
    let rows = if paused { 11 } else { 10 };
    let trim = ((layout.height - available + rows - 1) / rows).min((7.0 * scale).round() as i32);
    compute_menu_layout(scale, paused, trim)
}

fn compute_menu_layout(scale: f32, paused_task_present: bool, trim: i32) -> MenuLayout {
    let s = |v: f32| (v * scale.max(0.85)).round() as i32;
    let width = s(280.0);
    let row_h = s(34.0) - trim;
    let pad = s(10.0);
    let inner_w = width - pad * 2;
    let mut y = pad;

    let header_card = PanelRect::new(pad, y, inner_w, s(40.0));
    y = header_card.bottom() + s(8.0);

    let resume_btn = if paused_task_present {
        let r = PanelRect::new(pad, y, inner_w, row_h + s(2.0));
        y = r.bottom() + s(8.0);
        Some(r)
    } else {
        None
    };

    let toggle_control = PanelRect::new(pad, y, inner_w, row_h + s(2.0));
    y = toggle_control.bottom() + s(6.0);

    let div1_y = y;
    y += s(7.0);

    let toggle_pin = PanelRect::new(pad, y, inner_w, row_h);
    y = toggle_pin.bottom() + s(1.0);
    let half = (inner_w - s(4.0)) / 2;
    let row_minimize = PanelRect::new(pad, y, half, row_h);
    let row_history = PanelRect::new(pad + inner_w - half, y, half, row_h);
    y = row_minimize.bottom() + s(1.0);
    let toggle_theme = PanelRect::new(pad, y, inner_w, row_h);
    y = toggle_theme.bottom() + s(6.0);

    let div2_y = y;
    y += s(7.0);

    let row_advanced = PanelRect::new(pad, y, inner_w, row_h);
    y = row_advanced.bottom() + s(1.0);
    let row_point = PanelRect::new(pad, y, half, row_h);
    let row_region = PanelRect::new(pad + inner_w - half, y, half, row_h);
    y = row_point.bottom() + s(1.0);
    let row_motion = PanelRect::new(pad,y,half,row_h);
    let row_watch = PanelRect::new(pad + inner_w - half,y,half,row_h);
    y = row_watch.bottom()+s(1.0);
    let row_edge = PanelRect::new(pad, y, half, row_h);
    let row_export = PanelRect::new(pad + inner_w - half,y,half,row_h);
    y = row_edge.bottom() + s(1.0);
    let row_copy = PanelRect::new(pad, y, half, row_h);
    let row_clear = PanelRect::new(pad + inner_w - half, y, half, row_h);
    y = row_clear.bottom() + s(6.0);

    let div3_y = y;
    y += s(7.0);

    let gap = s(8.0);
    let half_w = (inner_w - gap) / 2;
    let btn_kill = PanelRect::new(pad, y, half_w, row_h);
    let btn_quit = PanelRect::new(pad + half_w + gap, y, inner_w - half_w - gap, row_h);
    y = btn_kill.bottom() + pad;

    MenuLayout {
        width,
        height: y,
        pad,
        header_card,
        resume_btn,
        toggle_control,
        div1_y,
        toggle_pin,
        row_minimize,
        row_history,
        toggle_theme,
        div2_y,
        row_point, row_region,row_motion,row_watch,
        row_advanced,
        row_export,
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
    if layout.toggle_control.contains(px, py) { return 10; }
    if layout.toggle_pin.contains(px, py) { return 30; }
    if layout.row_history.contains(px, py) { return 48; }
    if layout.row_minimize.contains(px, py) { return 31; }
    if layout.toggle_theme.contains(px, py) { return 32; }
    if layout.row_motion.contains(px,py) {return 46;}
    if layout.row_watch.contains(px,py) {return 47;}
    if layout.row_point.contains(px, py) { return 44; }
    if layout.row_region.contains(px, py) { return 45; }
    if layout.row_advanced.contains(px, py) { return 40; }
    if layout.row_export.contains(px,py) {return 49;}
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
    pub pin_input: bool,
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

    draw_divider(buf, bw, bh, layout.pad, layout.width - layout.pad, layout.div1_y, pal.line);

    for (rect, on) in [
        (layout.toggle_control, matches!(st.control_mode.as_str(), "copilot" | "auto")),
        (layout.toggle_pin, st.pin_input),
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
    for rect in [layout.row_minimize,layout.row_history,layout.row_point,layout.row_region,layout.row_motion,layout.row_watch,layout.row_export,layout.row_edge, layout.row_copy, layout.row_clear] {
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
        BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
        DrawTextW, InvalidateRect, SelectObject, SetBkMode, SetTextColor, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
        DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, HFONT, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
    };
    use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, LoadCursorW, PostMessageW, RegisterClassW, SetCursor,
        SetForegroundWindow, ShowWindow,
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
        pin_input: bool,
        is_stopped: bool,
        #[allow(dead_code)]
        paused_task_present: bool,
        working: bool,
        english: bool,
        model_label: String,
        thinking_label: String,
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

    const MENU_TEXT: f32 = 16.0;
    const MENU_HINT: f32 = 14.0;
    const HINT_WIDTH: f32 = 80.0;

    #[test]
    fn native_menu_labels_fit_at_common_dpis() {
        use windows_sys::Win32::Graphics::Gdi::{GetTextExtentPoint32W, GetTextMetricsW};
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            assert!(!dc.is_null());
            for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5] {
                let px = |v: f32| (v * scale).round() as i32;
                for paused in [false, true] {
                    let max_height = px(440.0);
                    let l = menu_for_work_area(scale, paused, max_height);
                    assert!(l.height <= max_height && l.btn_quit.bottom() < l.height);
                    for (size, weight, label, width) in [
                        (MENU_TEXT, 400, "允许自动操作电脑", l.toggle_control.w - px(54.0)),
                        (MENU_TEXT, 400, "Allow automatic control", l.toggle_control.w - px(54.0)),
                        (MENU_TEXT, 400, "工作浏览器", l.row_edge.w - px(16.0)),
                        (MENU_TEXT, 400, "Debug history", l.row_history.w - px(16.0)),
                        (MENU_TEXT, 400, "调试历史", l.row_history.w - px(16.0)),
                        (MENU_TEXT, 400, "Ask at point", l.row_point.w - px(16.0)),
                        (MENU_TEXT, 400, "Read sticker", l.row_motion.w - px(16.0)),
                        (MENU_TEXT, 400, "复制接入配置", l.row_copy.w - px(16.0)),
                        (MENU_TEXT, 400, "Standby…", l.row_watch.w - px(16.0)),
                        (MENU_TEXT, 400, "框选提问", l.row_region.w - px(16.0)),
                        (MENU_TEXT, 600, "解除急停", l.btn_kill.w),
                        (MENU_HINT, 400, "厂商默认 ↗", px(HINT_WIDTH)),
                    ] {
                        let font = crate::hud::hud_font(size, scale, weight);
                        assert!(!font.is_null());
                        let prev = SelectObject(dc, font);
                        let mut metrics = std::mem::zeroed();
                        assert_ne!(GetTextMetricsW(dc, &mut metrics), 0);
                        assert_eq!(metrics.tmHeight - metrics.tmInternalLeading, px(size));
                        let mut extent = std::mem::zeroed();
                        let text = wide(label);
                        assert_ne!(GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32 - 1, &mut extent), 0);
                        SelectObject(dc, prev);
                        DeleteObject(font);
                        assert!(extent.cx <= width && extent.cy < l.row_point.h, "{label} at {scale}x");
                    }
                }
            }
            DeleteDC(dc);
        }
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
                    10 => {
                        let enabled = MENU.with(|c| c.borrow().as_ref().is_some_and(|m| matches!(m.control_mode.as_str(),"auto"|"copilot")));
                        emit(PanelCommand::SetControlMode(if enabled {"observe"} else {"copilot"}.into()));
                        close_panel();
                    }
                    30 => { emit(PanelCommand::TogglePinInput); close_panel(); }
                    49 => { emit(PanelCommand::ExportDiagnostic); close_panel(); }
                    48 => { emit(PanelCommand::DebugHistory); close_panel(); }
                    31 => { emit(PanelCommand::Minimize); close_panel(); }
                    32 => { emit(PanelCommand::ToggleTheme); close_panel(); }
                    41 => { emit(PanelCommand::OpenWorkEdge); close_panel(); }
                    42 => { emit(PanelCommand::CopyAgentConnect); close_panel(); }
                    44 => { emit(PanelCommand::AskPoint); close_panel(); }
                    45 => { emit(PanelCommand::AskRegion); close_panel(); }
                    46 => { emit(PanelCommand::AskMotion); close_panel(); }
                    47 => { emit(PanelCommand::Standby); close_panel(); }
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
                        pin_input: m.pin_input,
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

                        // Keep thinking status visible even when the model ID is long.
                        let card = m.layout.header_card;
                        let inset = (8.0 * s).round() as i32;
                        let hint_w = (HINT_WIDTH * s).round() as i32;
                        let hint = PanelRect::new(card.right() - inset - hint_w, card.y, hint_w, card.h);
                        let start = card.x + (22.0 * s).round() as i32;
                        let title = PanelRect::new(start, card.y, hint.x - inset - start, card.h);
                        let flags = DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
                        draw_lbl(mem_dc, m.font_bold, title, &m.model_label, pal.text, DT_LEFT | flags);
                        draw_lbl(mem_dc, m.font_sm, hint, &m.thinking_label, pal.muted, DT_RIGHT | flags);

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

                        let lp = (8.0 * s).round() as i32;
                        for (r, lbl) in [
                            (m.layout.toggle_control, if m.english { "Allow automatic control" } else { "允许自动操作电脑" }),
                            (m.layout.toggle_pin, "固定显示输入框"),
                            (m.layout.toggle_theme, "深色外观"),
                        ] {
                            let tr = PanelRect::new(r.x + lp, r.y, r.w - (54.0 * s).round() as i32, r.h);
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
                            (m.layout.row_minimize, if m.english { "Minimize" } else { "最小化" }),
                            (m.layout.row_history, if m.english { "Debug history" } else { "调试历史" }),
                            (m.layout.row_point, if m.english { "Ask at point" } else { "指向提问" }),
                            (m.layout.row_region, if m.english { "Ask region" } else { "框选提问" }),
                            (m.layout.row_motion, if m.english {"Read sticker"} else {"框选表情"}),
                            (m.layout.row_watch, match (m.english,crate::standby::active()){
                                (true,true)=>"● Standby…",(false,true)=>"● 待命管理…",(true,false)=>"Standby…",_=>"待命…"}),
                            (m.layout.row_export, if m.english {"Export report"}else{"导出诊断"}),
                            (m.layout.row_edge, if m.english {"Work browser"}else{"工作浏览器"}),
                            (m.layout.row_copy, if m.english {"Copy MCP"}else{"复制接入配置"}),
                            (m.layout.row_clear, if m.english {"Clear chat"}else{"清空对话"}),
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
        let thinking_label = format!("{tl} ↗");
        let (left, top, right, bottom) = snap.work_area;
        let layout = menu_for_work_area(snap.scale, snap.paused_task_present, bottom - top - 16);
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
            let s = snap.scale.max(0.85);
            let font_ui = crate::hud::hud_font(MENU_TEXT, s, 400);
            let font_sm = crate::hud::hud_font(MENU_HINT, s, 400);
            let font_bold = crate::hud::hud_font(MENU_TEXT, s, 600);

            MENU.with(|cell| {
                *cell.borrow_mut() = Some(ActiveMenu {
                    hwnd,
                    orb_hwnd: snap.orb_hwnd_raw as HWND,
                    cmd_queue,
                    layout,
                    scale: s,
                    dark_mode: snap.dark_mode,
                    control_mode: snap.control_mode,
                    pin_input: snap.pin_input,
                    is_stopped: snap.is_stopped,
                    paused_task_present: snap.paused_task_present,
                    working: snap.working,
                    english: snap.english,
                    model_label: model,
                    thinking_label,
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
        let l = menu_for_work_area(1.0, true, 720);
        assert_eq!(l.width, 280);
        assert!(l.height < 520, "menu should stay sleek & compact, got {}", l.height);
        assert!(l.header_card.bottom() < l.resume_btn.unwrap().y + 1);
        assert!(l.row_advanced.bottom() <= l.row_point.y && l.row_region.bottom() <= l.row_edge.y);
        assert_eq!(hover_zone_id(&l,l.row_point.x+4,l.row_point.y+4),44);
        assert_eq!(hover_zone_id(&l,l.row_region.x+4,l.row_region.y+4),45);
        assert!(l.btn_kill.right() < l.btn_quit.x);
    }

    #[test]
    fn hover_zone_groups_controls_and_returns_zero_on_padding() {
        let l = menu_for_work_area(1.0, false, 720);
        assert_eq!(hover_zone_id(&l, 1, 1), 0);
        assert_eq!(hover_zone_id(&l,l.row_history.x+6,l.row_history.y+6),48);
        assert_eq!(hover_zone_id(&l,l.row_minimize.x+6,l.row_minimize.y+6),31);
        assert_eq!(hover_zone_id(&l, l.header_card.x + 8, l.header_card.y + 8), 1);
        assert_eq!(hover_zone_id(&l, l.row_advanced.x + 8, l.row_advanced.y + 8), 40);
        assert_eq!(hover_zone_id(&l, l.btn_quit.x + 8, l.btn_quit.y + 8), 51);
    }

    #[test]
    fn menu_sdf_renders_bob_palette_cleanly() {
        let l = menu_for_work_area(1.0, false, 720);
        let st = MenuRenderState {
            dark_mode: true,
            control_mode: "copilot".into(),
            pin_input: true,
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
