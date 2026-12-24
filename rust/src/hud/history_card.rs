//! The index owns metadata only. Exactly one answer is materialized for display.
use super::debug_history::{Entry, History};
use crate::settings_panel::BobPalette;
use windows_sys::Win32::{
    Foundation::{FILETIME, RECT, SYSTEMTIME},
    Graphics::Gdi::*,
    System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
};

const ROWS: usize = 4;
const HEADER: i32 = 34;
const ROW: i32 = 47;
const FOOT: i32 = HEADER + ROW * ROWS as i32;
pub const HEIGHT: i32 = FOOT + 38;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Older,
    Newer,
    Index,
    Pick(usize),
    Search,
    Reset,
}

pub struct Card {
    rows: Vec<Entry>,
    dates: Vec<String>,
    selected: Option<usize>,
    start: usize,
    query: String,
    unavailable: bool,
    en: bool,
    pub hover: Option<Action>,
    pub press: Option<Action>,
    pub question_height: i32,
}

fn local_time(unix: u64) -> Option<SYSTEMTIME> {
    let ticks = unix.checked_add(11_644_473_600)?.checked_mul(10_000_000)?;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    unsafe {
        let mut utc = std::mem::zeroed();
        let mut local = std::mem::zeroed();
        (FileTimeToSystemTime(&file, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0)
            .then_some(local)
    }
}

fn stamp(unix: u64, today: Option<SYSTEMTIME>, en: bool) -> String {
    let Some(t) = local_time(unix) else {
        return "—".into();
    };
    let day = |t: SYSTEMTIME| (t.wYear, t.wMonth, t.wDay);
    let date = if today.is_some_and(|d| day(d) == day(t)) {
        if en { "Today" } else { "今天" }.to_owned()
    } else if today.is_some_and(|d| {
        // Calendar date comparison, including month/year boundaries and DST.
        let next_day = |s: SYSTEMTIME| {
            let leap = s.wYear % 4 == 0 && (s.wYear % 100 != 0 || s.wYear % 400 == 0);
            let days = match s.wMonth {
                2 if leap => 29,
                2 => 28,
                4 | 6 | 9 | 11 => 30,
                _ => 31,
            };
            if s.wDay < days {
                (s.wYear, s.wMonth, s.wDay + 1)
            } else if s.wMonth == 12 {
                (s.wYear + 1, 1, 1)
            } else {
                (s.wYear, s.wMonth + 1, 1)
            }
        };
        next_day(t) == day(d)
    }) {
        if en { "Yesterday" } else { "昨天" }.to_owned()
    } else {
        format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
    };
    format!("{date}  {:02}:{:02}", t.wHour, t.wMinute)
}

impl Card {
    pub fn new(history: &History, en: bool, query: &str, selected: Option<u64>) -> Self {
        let query = query.trim().to_owned();
        let rows = history.entries(&query, en);
        let today = local_time(crate::recall::now());
        let dates = rows.iter().map(|r| stamp(r.at, today, en)).collect();
        let selected = selected
            .and_then(|seq| rows.iter().position(|r| r.seq == seq))
            .or_else(|| (query.starts_with('#') && rows.len() == 1).then_some(0));
        Self {
            rows,
            dates,
            selected,
            start: selected.unwrap_or(0) / ROWS * ROWS,
            query,
            unavailable: history.unavailable(),
            en,
            hover: None,
            press: None,
            question_height: 0,
        }
    }
    pub fn entry(&self) -> Option<&Entry> {
        self.selected.and_then(|i| self.rows.get(i))
    }
    pub fn is_index(&self) -> bool {
        self.selected.is_none()
    }
    fn text<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        if self.en {
            en
        } else {
            zh
        }
    }
    pub fn body(&self, history: &History) -> String {
        let Some(row) = self.entry() else {
            return String::new();
        };
        history
            .answer(row.seq)
            .filter(|s| !s.is_empty())
            .unwrap_or(row.state)
            .to_owned()
    }
    fn has_older(&self) -> bool {
        self.selected.map_or(self.start + ROWS, |i| i + 1) < self.rows.len()
    }
    fn has_newer(&self) -> bool {
        self.selected.unwrap_or(self.start) > 0
    }
    pub fn hit(&self, x: i32, y: i32, scale: f32) -> Option<Action> {
        let x = (x as f32 / scale).floor() as i32;
        let y = (y as f32 / scale).floor() as i32;
        if !(0..350).contains(&x) || !(0..HEIGHT).contains(&y) {
            return None;
        }
        if y >= FOOT {
            return match x {
                0..=100 if self.has_older() => Some(Action::Older),
                249..=349 if self.has_newer() => Some(Action::Newer),
                101..=248 if !self.is_index() => Some(Action::Index),
                101..=248 if !self.query.is_empty() => Some(Action::Reset),
                _ => None,
            };
        }
        if self.is_index() {
            if y < HEADER && (186..258).contains(&x) {
                return Some(Action::Search);
            }
            if y >= HEADER {
                let i = self.start + ((y - HEADER) / ROW) as usize;
                if i < self.rows.len() {
                    return Some(Action::Pick(i));
                }
            }
        }
        None
    }
    pub fn navigate(&mut self, action: Action, history: &History) {
        match action {
            Action::Index => self.selected = None,
            Action::Pick(i) if i < self.rows.len() => self.selected = Some(i),
            Action::Older if self.has_older() => {
                if let Some(i) = &mut self.selected {
                    *i += 1
                } else {
                    self.start += ROWS
                }
            }
            Action::Newer if self.has_newer() => {
                if let Some(i) = &mut self.selected {
                    *i -= 1
                } else {
                    self.start -= ROWS
                }
            }
            Action::Reset => *self = Self::new(history, self.en, "", None),
            _ => return,
        }
        if let Some(i) = self.selected {
            self.start = i / ROWS * ROWS;
        }
        self.hover = None;
        self.press = None;
    }

    pub unsafe fn draw(
        &self,
        dc: HDC,
        scale: f32,
        dark: bool,
        ui: HFONT,
        small: HFONT,
        bold: HFONT,
        scroll: i32,
        body: &str,
    ) {
        let px = |v: i32| (v as f32 * scale).round() as i32;
        let pal = BobPalette::for_theme(dark);
        let color = |(r, g, b): (f32, f32, f32)| r as u32 | (g as u32) << 8 | (b as u32) << 16;
        let saved = SaveDC(dc);
        SetBkMode(dc, TRANSPARENT as i32);
        let line = |text: &str, font: HFONT, ink, x, y, right, bottom, flags| {
            SelectObject(dc, font);
            SetTextColor(dc, color(ink));
            let mut rect = RECT {
                left: px(x),
                top: px(y),
                right: px(right),
                bottom: px(bottom),
            };
            if text.is_empty() {
                return;
            }
            let mut w: Vec<u16> = text.encode_utf16().chain([0]).collect();
            DrawTextW(
                dc,
                w.as_mut_ptr(),
                -1,
                &mut rect,
                DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | flags,
            );
        };
        let fill = |x, y, r, b, ink| {
            let brush = CreateSolidBrush(color(ink));
            let rect = RECT {
                left: px(x),
                top: px(y),
                right: px(r),
                bottom: px(b),
            };
            FillRect(dc, &rect, brush);
            DeleteObject(brush);
        };
        if let Some(i) = self.selected {
            let row = &self.rows[i];
            let state = if row.excerpt {
                self.text("旧版节选", "Excerpt")
            } else {
                row.state
            };
            let state = if self.unavailable {
                self.text("未保存", "Not saved")
            } else {
                state
            };
            line(
                &format!("{}   ·   #{}   {}", self.dates[i], row.seq, state),
                small,
                pal.muted,
                16,
                0,
                261,
                32,
                DT_LEFT,
            );
            let inner = SaveDC(dc);
            IntersectClipRect(dc, px(16), px(HEADER), px(334), px(FOOT - 5));
            let wrap = |text: &str, font: HFONT, y: i32| {
                SelectObject(dc, font);
                SetTextColor(dc, color(pal.text));
                let mut rect = RECT {
                    left: px(16),
                    top: y,
                    right: px(330),
                    bottom: px(FOOT),
                };
                if text.is_empty() {
                    return;
                }
                let mut w: Vec<u16> = text.encode_utf16().chain([0]).collect();
                DrawTextW(
                    dc,
                    w.as_mut_ptr(),
                    -1,
                    &mut rect,
                    DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
                );
            };
            let top = px(HEADER) - scroll;
            if top + self.question_height > 0 {
                wrap(&row.question, bold, top);
            }
            wrap(body, ui, top + self.question_height + px(10));
            RestoreDC(dc, inner);
        } else {
            let title = if self.query.is_empty() {
                self.text("问答历史", "Q&A history").to_owned()
            } else {
                format!("{} · {}", self.text("搜索", "Results"), self.query)
            };
            line(&title, bold, pal.text, 16, 0, 185, HEADER, DT_LEFT);
            line(
                self.text("搜索", "Search"),
                ui,
                if self.hover == Some(Action::Search) {
                    pal.text
                } else {
                    pal.muted
                },
                186,
                0,
                258,
                HEADER,
                DT_CENTER,
            );
            if self.rows.is_empty() {
                let msg = if self.unavailable {
                    self.text("本地加密记录暂不可用", "History unavailable")
                } else if self.query.is_empty() {
                    self.text("暂无对话", "No conversations yet")
                } else {
                    self.text("没有匹配的问答", "No matches")
                };
                line(msg, ui, pal.muted, 16, HEADER, 334, FOOT, DT_CENTER);
            }
            for (slot, row) in self.rows.iter().skip(self.start).take(ROWS).enumerate() {
                let i = self.start + slot;
                let y = HEADER + slot as i32 * ROW;
                if self.hover == Some(Action::Pick(i)) {
                    fill(9, y, 341, y + ROW, pal.surface3);
                }
                let caption = format!("{}   ·   #{}   {}", self.dates[i], row.seq, row.state);
                line(&caption, small, pal.muted, 16, y + 1, 334, y + 20, DT_LEFT);
                let title = row
                    .question
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                line(
                    &title,
                    bold,
                    pal.text,
                    16,
                    y + 19,
                    334,
                    y + ROW - 2,
                    DT_LEFT,
                );
            }
        }
        fill(16, FOOT, 334, FOOT + 1, pal.line);
        let mid = if let Some(i) = self.selected {
            format!(
                "{} / {}   ·   {}",
                i + 1,
                self.rows.len(),
                self.text("目录", "Index")
            )
        } else if !self.query.is_empty() {
            self.text("全部问答", "All chats").to_owned()
        } else if self.rows.is_empty() {
            String::new()
        } else {
            format!(
                "{} – {}  /  {}",
                self.start + 1,
                (self.start + ROWS).min(self.rows.len()),
                self.rows.len()
            )
        };
        let nav = |label: &str, x, r, action, enabled| {
            if enabled {
                let active = self.hover == Some(action);
                line(
                    label,
                    if active { bold } else { ui },
                    if active { pal.text } else { pal.muted },
                    x,
                    FOOT + 1,
                    r,
                    HEIGHT - 1,
                    DT_CENTER,
                );
            }
        };
        nav(
            self.text("‹  较早", "‹  Older"),
            0,
            101,
            Action::Older,
            self.has_older(),
        );
        nav(
            &mid,
            101,
            249,
            if self.is_index() {
                Action::Reset
            } else {
                Action::Index
            },
            true,
        );
        nav(
            self.text("较新  ›", "Newer  ›"),
            249,
            350,
            Action::Newer,
            self.has_newer(),
        );
        RestoreDC(dc, saved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pages_index_search_and_boundaries_share_one_order() {
        let mut h = History::default();
        for seq in 1..=24 {
            h.begin(seq, &format!("question {seq}"), false);
            h.interrupt(seq, true);
        }
        let mut c = Card::new(&h, false, "", Some(24));
        for scale in [1., 1.25, 1.5, 2.] {
            assert_eq!(
                c.hit((48. * scale) as i32, (240. * scale) as i32, scale),
                Some(Action::Older)
            );
            assert_eq!(
                c.hit((300. * scale) as i32, (240. * scale) as i32, scale),
                None
            );
        }
        for _ in 0..5 {
            c.navigate(Action::Older, &h);
        }
        c.navigate(Action::Index, &h);
        assert_eq!(c.start, 4);
        assert_eq!(c.hit(120, 56, 1.), Some(Action::Pick(4)));
        c.navigate(Action::Pick(4), &h);
        assert_eq!(c.entry().unwrap().seq, 20);
        for _ in 0..30 {
            c.navigate(Action::Older, &h);
        }
        assert_eq!(c.entry().unwrap().seq, 1);
        assert!(!c.has_older());
        let mut found = Card::new(&h, true, "question 2", None);
        assert_eq!(found.rows.len(), 6);
        found.navigate(Action::Older, &h);
        assert_eq!(found.start, 4);
        found.navigate(Action::Reset, &h);
        assert_eq!(found.rows.len(), 24);
        assert_eq!(Card::new(&h, true, "#12", None).entry().unwrap().seq, 12);
        assert!(Card::new(&h, true, "none", None).rows.is_empty());
    }

    #[test]
    fn stamps_use_local_calendar_dates() {
        let ts = crate::recall::now();
        let today = local_time(ts);
        let label = stamp(ts, today, false);
        assert!(label.starts_with("今天") && label.contains(':'));
        let mut previous = ts;
        while stamp(previous, today, true).starts_with("Today") {
            previous -= 3600;
        }
        assert!(stamp(previous, today, true).starts_with("Yesterday"));
        assert!(stamp(ts - 3 * 86400, today, true).contains('-'));
    }
}
