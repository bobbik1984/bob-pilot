//! One inert guide per process. No physical input path lives here.
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(windows)]
mod native;
#[cfg(windows)]
mod route;
#[cfg(windows)]
pub(crate) use native::{freeze, guide, im_text, pick, pointer, prepare, motion, uncovered};
#[cfg(windows)]
pub(crate) use route::{local_command, status};
static EPOCH: AtomicU64 = AtomicU64::new(0);
pub(crate) fn dismiss() {
    EPOCH.fetch_add(1, Ordering::AcqRel);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Area(pub i32, pub i32, pub i32, pub i32);
impl From<(i32, i32, i32, i32)> for Area {
    fn from(v: (i32, i32, i32, i32)) -> Self {
        Self(v.0, v.1, v.2, v.3)
    }
}
impl Area {
    fn w(self) -> i32 {
        self.2.saturating_sub(self.0)
    }
    fn h(self) -> i32 {
        self.3.saturating_sub(self.1)
    }
    fn shifted(self, x: i32, y: i32) -> Self {
        Self(self.0 + x, self.1 + y, self.2 + x, self.3 + y)
    }
    fn contains(self, (x, y): (i32, i32)) -> bool {
        x >= self.0 && x < self.2 && y >= self.1 && y < self.3
    }
    fn clip(self, b: Self) -> Option<Self> {
        let a = Self(
            self.0.max(b.0),
            self.1.max(b.1),
            self.2.min(b.2),
            self.3.min(b.3),
        );
        (a.w() > 0 && a.h() > 0).then_some(a)
    }
    fn around((x, y): (i32, i32), w: i32, h: i32) -> Self {
        Self(x - w / 2, y - h / 2, x + (w + 1) / 2, y + (h + 1) / 2)
    }
    fn tag(self, screen: Self, w: i32, h: i32, gap: i32) -> Option<Self> {
        if screen.w() < w || screen.h() < h {
            return None;
        }
        let x = (self.0 + (self.w() - w) / 2).clamp(screen.0, screen.2 - w);
        let y = (self.1 + (self.h() - h) / 2).clamp(screen.1, screen.3 - h);
        [
            (x, self.1 - gap - h),
            (x, self.3 + gap),
            (self.2 + gap, y),
            (self.0 - gap - w, y),
        ]
        .into_iter()
        .map(|(x, y)| Self(x, y, x + w, y + h))
        .find(|a| a.clip(screen) == Some(*a) && self.clip(*a).is_none())
    }
}
pub(crate) fn caption(args: &Value, english: bool) -> String {
    let text = args["label"]
        .as_str()
        .unwrap_or("")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let text = crate::state::sanitize_text(&text);
    let label = if text.is_empty() || sensitive(&text) {
        if english {
            "Click here"
        } else {
            "请点这里"
        }
    } else {
        &text
    };
    let step = args["step"]
        .as_u64()
        .filter(|s| (1..=999).contains(s))
        .unwrap_or(1);
    let count = args["total"].as_u64().filter(|s| (step..=999).contains(s));
    let prefix = count.map_or_else(|| format!("{step}"), |c| format!("{step}/{c}"));
    format!(
        "{prefix}   {}",
        label
            .chars()
            .filter(|c| !c.is_control())
            .take(36)
            .collect::<String>()
    )
}
pub(crate) fn sensitive(s: &str) -> bool {
    crate::uia_html::secret_hint(s)
        || s.contains("[REDACTED]")
        || crate::state::sanitize_text(s) != s
        || s.split(|c: char| !c.is_ascii_digit())
            .any(|x| matches!(x.len(), 6 | 8 | 12..=19))
}
pub(crate) fn valid_click(args: &Value, name: &str) -> bool {
    if args.get("guide_action").is_some() {
        return false;
    }
    if args.get("guide_path").is_some() {
        return name.strip_prefix("pilot_").unwrap_or(name) == "desktop_click"
            && args["hwnd"].as_i64().is_some_and(|h| h > 0);
    }
    ["x_norm", "y_norm"].iter().all(|k| {
        args[*k]
            .as_f64()
            .is_some_and(|v| (0.0..=1000.0).contains(&v))
    })
}
pub(crate) fn has_guide(args: &Value) -> bool {
    ["label", "step", "total", "target_rect", "guide_path"]
        .iter()
        .any(|k| args.get(*k).is_some())
}
pub(crate) fn reject(status: &str) -> Value {
    json!({"ok":false,"status":status,"execution_status":"not_executed"})
}
fn explicit(args: &Value, b: Area, pt: (i32, i32)) -> Option<Area> {
    let a = args["target_rect"].as_array()?;
    if a.len() != 4 {
        return None;
    }
    let n = |i: usize| a[i].as_f64().filter(|z| (0.0..=1000.).contains(z));
    let px = |i| n(i).map(|z| b.0 + (z * b.w() as f64 / 1000.).round() as i32);
    let py = |i| n(i).map(|z| b.1 + (z * b.h() as f64 / 1000.).round() as i32);
    let r = Area(px(0)?, py(1)?, px(2)?, py(3)?);
    r.contains(pt).then_some(r)
}
fn target(nodes: &[crate::uia_html::RawUiaNode], pt: (i32, i32), bounds: Area) -> Option<Area> {
    nodes
        .iter()
        .filter(|n| !n.is_offscreen && !n.is_password)
        .filter_map(|n| Area::from(n.rect).clip(bounds))
        .filter(|r| r.contains(pt) && (6..=900).contains(&r.w()) && (6..=420).contains(&r.h()))
        .min_by_key(|r| r.w() * r.h())
}
pub(crate) struct Question {
    pub png: Vec<u8>,
    pub note: String,
    pub created: std::time::Instant,
}
impl Question {
    pub fn expired(&self) -> bool {
        self.png.is_empty() || self.created.elapsed().as_secs() >= 90
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edges_and_mixed_dpi() {
        for scale in [1, 2, 3] {
            let screen = Area(-1920, -120, 0, 960);
            for p in [(-1919, -119), (-5, 950), (-940, 370)] {
                let r = Area::around(p, 90 * scale, 40 * scale)
                    .clip(screen)
                    .unwrap();
                let tag = r.tag(screen, 150 * scale, 28 * scale, 7 * scale).unwrap();
                assert!(tag.clip(r).is_none());
                assert_eq!(tag.clip(screen), Some(tag));
                assert!(Area::around(p, 384 * scale, 256 * scale)
                    .clip(screen)
                    .unwrap()
                    .contains(p));
            }
        }
    }
    #[test]
    fn exact_target_and_safe_label() {
        let b = Area(-100, 10, 900, 1010);
        let a = json!({"target_rect":[0,0,200,80],"label":"  View\n menu","step":2,"total":4});
        assert_eq!(explicit(&a, b, (0, 50)), Some(Area(-100, 10, 100, 90)));
        assert_eq!(explicit(&a, b, (500, 50)), None);
        assert_eq!(caption(&a, true), "2/4   View menu");
        assert!(!caption(&json!({"label":"verification code 123456"}), true).contains("123456"));
        assert!(has_guide(&a));
    }
    #[test]
    fn smallest_visible_control() {
        let node = |rect, is_password| crate::uia_html::RawUiaNode {
            rect,
            name: String::new(),
            control_type_id: 0,
            is_password,
            is_offscreen: false,
        };
        let nodes = [
            node((0, 0, 400, 100), false),
            node((0, 0, 40, 30), false),
            node((0, 0, 20, 20), true),
        ];
        assert_eq!(
            target(&nodes, (15, 10), Area(0, 0, 500, 300)),
            Some(Area(0, 0, 40, 30))
        );
    }
}
