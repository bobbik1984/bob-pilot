//! In-memory evidence only. Neither pixel buffers nor OCR strings enter diagnostics.
use super::*;
pub(super) fn key(s: &str) -> String {
    crate::state::sanitize_text(s)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
#[derive(Default)]
pub(super) struct Layout {
    pub lines: Vec<(u32, u32, String)>,
    badges: Vec<(u32, u32)>,
    marks: Vec<(u32, u32, u64)>,
}
impl Layout {
    #[cfg(windows)]
    pub fn image(bytes: &[u8]) -> Option<Self> {
        let (w, h, rgb) = crate::frames::decode(bytes)?;
        let (w, h, rgb) =
            crate::win32_desktop::downscale_rgb_bilinear(w as u32, h as u32, &rgb, 1280);
        let data = crate::ocr::recognize_layout(w, h, &rgb, true);
        let mut words = Vec::new();
        for v in data["words"].as_array()? {
            let t = key(v[0].as_str()?);
            if !t.is_empty() {
                words.push((v[1].as_f64()? as u32, v[2].as_f64()? as u32, t))
            }
        }
        words.sort_by_key(|a| a.1);
        let mut lines = Vec::new();
        while !words.is_empty() {
            let y = words[0].1;
            let end = words.partition_point(|v| v.1 <= y + 6);
            let mut row: Vec<_> = words.drain(..end).collect();
            row.sort_by_key(|v| v.0);
            let mut group = String::new();
            let mut start = row[0].0;
            let mut prev = start;
            for (x, _, text) in row {
                if x > prev + 40 {
                    lines.push((start, y, std::mem::take(&mut group)));
                    start = x;
                }
                prev = x + 5 * text.chars().count() as u32;
                group.push_str(&text);
            }
            lines.push((start, y, group));
        }
        // Require a compact patch of badge-coloured pixels in the list column.
        let mut badges = Vec::new();
        for y in (1..h - 1).step_by(2) {
            for x in (1..w * 3 / 5).step_by(2) {
                let i = ((y * w + x) * 3) as usize;
                let red = |k: usize| {
                    rgb[k] > 160
                        && rgb[k] > rgb[k + 1].saturating_add(65)
                        && rgb[k] > rgb[k + 2].saturating_add(55)
                };
                if red(i) && red(i + 3) && red(i + 3 * w as usize) {
                    badges.push((1000 * x / w, 1000 * y / h))
                }
            }
        }
        let marks = patches(&badges, w, h, &rgb);
        Some(Self {
            lines,
            badges,
            marks,
        })
    }
    pub fn structured(html: &str) -> Self {
        let mut page = Self::default();
        for line in html.lines().take(3000) {
            let Some((_, pos)) = line.split_once("xy=\"") else {
                continue;
            };
            let Some((coords, node)) = pos.split_once('\"') else {
                continue;
            };
            let Some((x, y)) = coords.split_once(',') else {
                continue;
            };
            let (Ok(x), Ok(y)) = (x.parse::<u32>(), y.parse::<u32>()) else {
                continue;
            };
            let Some((_, text)) = node.split_once('>') else {
                continue;
            };
            let t = key(text.split('<').next().unwrap_or(""));
            if x > 1000 || y > 1000 || t.is_empty() {
                continue;
            }
            // A naked number in a generic control might be a date or a price.
            let count = if line.trim_start().starts_with("<badge ") {
                Some(t.as_str())
            } else {
                t.strip_prefix("未读").or_else(|| t.strip_prefix("unread"))
            };
            if count
                .and_then(|s| s.parse::<u32>().ok())
                .is_some_and(|v| v > 0 && v <= 9999)
            {
                page.badges.extend([(x, y); 4]);
            }
            page.lines.push((x, y, t));
        }
        page
    }
    pub fn pin(&self, x: u32, y: u32) -> Option<u64> {
        let mut candidates = self
            .marks
            .iter()
            .filter(|(l, t, _)| l.abs_diff(x) <= 120 && t.abs_diff(y) <= 31);
        let mark = candidates.next()?.2;
        if candidates.next().is_some() || self.marks.iter().filter(|m| m.2 == mark).count() != 1 {
            return None;
        }
        Some(mark)
    }
    pub fn follow(&self, mark: u64, column: u32) -> Option<(u32, u32)> {
        let mut rows = self
            .marks
            .iter()
            .filter(|(x, _, h)| *h == mark && x.abs_diff(column) <= 120);
        let (x, y, _) = *rows.next()?;
        rows.next().is_none().then_some((x, y))
    }
    // Unique label + adjacent badge. No matching on old coordinates alone.
    pub fn locate(&self, label: &str, column: u32) -> Option<(u32, u32)> {
        let k = key(label);
        if k.chars().count() < 2 {
            return None;
        }
        let mut rows = self
            .lines
            .iter()
            .filter(|(x, _, s)| x.abs_diff(column) <= 130 && *x < 500 && s.starts_with(&k));
        let (x, y, _) = rows.next()?;
        if rows.next().is_some() {
            return None;
        }
        let mut nearby = self
            .badges
            .iter()
            .filter(|(bx, by)| *bx < *x && x - bx < 115 && by.abs_diff(*y) <= 24);
        let a = nearby.next()?;
        if nearby.take(3).count() < 3 || a.0 == 0 {
            return None;
        }
        Some((*x + 6, *y))
    }
    pub fn body(&self, label: &str, col: u32) -> Option<Vec<String>> {
        let k = key(label);
        if k.is_empty() {
            return None;
        }
        let mut heads = self.lines.iter().filter(|(x, y, s)| {
            *x > col + 50
                && *y < 160
                && (s == &k
                    || s.strip_prefix(&k)
                        .is_some_and(|t| t.len() <= 6 && t.chars().all(|c| c.is_ascii_digit())))
        });
        let (x, y, _) = heads.next()?;
        if heads.next().is_some() {
            return None;
        }
        let cut = (*x).min(col + 180).max(col + 55);
        Some(
            self.lines
                .iter()
                .filter(|(l, t, _)| *l >= cut && *t > y + 18 && *t < 890)
                .map(|v| v.2.clone())
                .collect(),
        )
    }
}
// Relative to a compact badge, keep only a fingerprint of the high-contrast
// label area. Ignore background shading. Never persist these references.
fn patches(points: &[(u32, u32)], w: u32, h: u32, data: &[u8]) -> Vec<(u32, u32, u64)> {
    let mut clusters: Vec<(u32, u32, u32, u32, usize)> = vec![];
    for &(x, y) in points {
        if x >= 450 {
            continue;
        }
        if let Some(b) = clusters
            .iter_mut()
            .rev()
            .find(|b| y <= b.3 + 5 && x + 4 >= b.0 && x <= b.2 + 4)
        {
            b.0 = b.0.min(x);
            b.2 = b.2.max(x);
            b.3 = b.3.max(y);
            b.4 += 1;
        } else if clusters.len() < 256 {
            clusters.push((x, y, x, y, 1))
        }
    }
    let mut out = Vec::new();
    for (x, y, r, b, n) in clusters {
        if n < 9 || !(4..=42).contains(&(r - x)) || !(6..=44).contains(&(b - y)) {
            continue;
        }
        let (l, t) = ((r + 4) * w / 1000, y * h / 1000);
        let (rw, rh) = ((w / 15).max(32), (h / 54).max(12));
        if l + rw >= w || t + rh >= h {
            continue;
        }
        let mut ink = Vec::new();
        for j in t..t + rh {
            for i in l..l + rw {
                let k = ((j * w + i) * 3) as usize;
                ink.push((data[k] as u16 + data[k + 1] as u16 + data[k + 2] as u16) / 48);
            }
        }
        let base = ink[0];
        if ink.iter().filter(|p| p.abs_diff(base) > 4).count() < 20 {
            continue;
        }
        out.push((r + 10, (y + b) / 2, crate::hitl::hash(&ink)));
    }
    out
}
#[derive(Default)]
pub(super) struct Coverage {
    pub opened: bool,
    pub matched: bool,
    pub anchors: Vec<String>,
}
impl Coverage {
    pub fn record(&mut self, lines: &[String], quotes: &[Value], expected: u32) {
        if !self.opened || !self.matched {
            return;
        }
        for q in quotes.iter().take(64) {
            let s = key(q.as_str().unwrap_or(""));
            if self.anchors.len() >= expected as usize
                || !(4..=40).contains(&s.chars().count())
                || self
                    .anchors
                    .iter()
                    .any(|old| old.contains(&s) || s.contains(old))
            {
                continue;
            }
            let mut rows = lines.iter().filter(|line| line.contains(&s));
            if let Some(line) = rows.next() {
                if rows.next().is_none() && !self.anchors.iter().any(|a| line.contains(a)) {
                    self.anchors.push(s)
                }
            }
        }
    }
    pub fn done(&self, n: u32) -> bool {
        self.opened && self.matched && n > 0 && self.anchors.len() == n as usize
    }
}

// The agent sets evidence requirements. Never interpret a model-supplied
// "done" boolean as an observation, or let a checklist confer permission.
pub const PLAN: &str = "plan_checks";
pub fn tool() -> Value {
    json!({"type":"function","function":{"name":PLAN,"description":"For multi-step work, declare ordered evidence checks before acting. One tool per observable outcome. Repeated names require separate successful calls. This only tracks evidence, never authorizes or runs actions.","parameters":{"type":"object","properties":{"checks":{"type":"array","items":{"type":"string"},"minItems":1,"maxItems":24}},"required":["checks"],"additionalProperties":false}}})
}
#[derive(Default)]
pub struct Checklist {
    order: Vec<String>,
    done: usize,
    pub reminded: bool,
}
impl Checklist {
    pub fn plan(&mut self, args: &Value, tools: &[Value]) -> bool {
        let Some(rows) = args["checks"].as_array() else {
            return false;
        };
        if !self.order.is_empty()
            || !(1..=24).contains(&rows.len())
            || rows.iter().any(|s| {
                !s.is_string()
                    || s == PLAN
                    || s == unread::REQUEST
                    || !tools.iter().any(|t| &t["function"]["name"] == s)
            })
        {
            return false;
        }
        self.order = rows
            .iter()
            .map(|x| x.as_str().unwrap().to_owned())
            .collect();
        true
    }
    pub fn record(&mut self, name: &str, r: &Value) {
        if self.order.get(self.done).map(String::as_str) == Some(name)
            && r["ok"] == true
            && r["outcome_unknown"] != true
            && (!is_mutating_tool(name) || r["execution_status"] == "confirmed")
        {
            self.done += 1;
        }
    }
    pub fn pending(&self) -> Option<Value> {
        self.order.get(self.done).map(|next|json!({"verified":self.done,"total":self.order.len(),"next_expected":next,"instruction":"Review missing evidence only. Do not repeat any dispatched action."}))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_duplicate_and_wrong_title() {
        let mut c = Coverage {
            opened: true,
            ..Default::default()
        };
        let lines = vec!["budgetmeeting".into(), "sitevisit".into()];
        c.record(&lines, &[json!("meeting")], 2);
        assert!(c.anchors.is_empty());
        c.matched = true;
        c.record(
            &lines,
            &[json!("meeting"), json!("budget"), json!("invented")],
            2,
        );
        assert!(!c.done(2));
        c.record(&lines, &[json!("visit")], 2);
        assert!(c.done(2));
    }
    #[test]
    fn locate_moved_only_with_unique_badge() {
        let mut l = Layout {
            lines: vec![(133, 380, "team".into()), (400, 36, "other".into())],
            badges: vec![],
            marks: vec![],
        };
        assert_eq!(l.locate("team", 130), None);
        l.badges = vec![(108, 375); 6];
        assert_eq!(l.locate("team", 130), Some((139, 380)));
        assert!(l.body("team", 130).is_none());
        l.lines.push((134, 230, "team".into()));
        assert_eq!(l.locate("team", 130), None);
    }
    #[test]
    fn unrelated_numbers_never_authorize_rows() {
        let html = "<item xy=\"130,210\">Inbox</item>\n<text xy=\"100,210\">4</text>";
        assert!(Layout::structured(html).locate("Inbox", 130).is_none());
        assert!(Layout::structured(&html.replace(">4<", ">Unread 4<"))
            .locate("Inbox", 130)
            .is_some());
    }
    #[test]
    fn pinned_marks_follow_only_unique_rows() {
        let mut page = Layout {
            marks: vec![(128, 120, 42)],
            ..Default::default()
        };
        let m = page.pin(130, 122).unwrap();
        page.marks[0].1 = 310;
        assert_eq!(page.follow(m, 130), Some((128, 310)));
        page.marks.push((130, 480, 42));
        assert!(page.follow(m, 130).is_none());
        assert!(page.pin(130, 480).is_none());
    }
    #[test]
    fn checks_require_real_receipts() {
        let mut c = Checklist::default();
        let tools = agent_tools();
        assert!(c.plan(
            &json!({"checks":["desktop_click","desktop_capture_window"]}),
            &tools
        ));
        c.record(
            "desktop_click",
            &json!({"ok":true,"execution_status":"dispatched"}),
        );
        assert_eq!(c.done, 0);
        c.record(
            "desktop_click",
            &json!({"ok":true,"execution_status":"confirmed"}),
        );
        assert!(c.pending().is_some());
        c.record("desktop_capture_window", &json!({"ok":true}));
        assert!(c.pending().is_none());
    }
}
