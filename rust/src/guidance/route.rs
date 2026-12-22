//! A plan contains names, never future coordinates, input or permission.
use super::*;
use crate::uia_html::RawUiaNode;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Hit {
    pub window: isize,
    pub frame: Area,
    pub kind: i32,
}
impl Hit {
    pub fn center(self) -> (i32, i32) {
        let r = self.frame;
        (r.0 + r.w() / 2, r.1 + r.h() / 2)
    }
}

pub(super) fn name(s: &str) -> String {
    let mut s = s
        .split('\t')
        .next()
        .unwrap_or("")
        .trim()
        .trim_end_matches(['…', '.'])
        .trim();
    if let Some((head, key)) = s.rsplit_once("(&") {
        if key.len() == 2 && key.ends_with(')') && key.as_bytes()[0].is_ascii_alphanumeric() {
            s = head.trim_end()
        }
    }
    s.replace("&&", "\0")
        .replace('&', "")
        .replace('\0', "&")
        .to_lowercase()
}
pub(super) fn plan(args: &Value) -> Result<Vec<String>, &'static str> {
    if !args["hwnd"].as_i64().is_some_and(|h| h > 0)
        || args.as_object().is_none_or(|m| {
            m.keys()
                .any(|k| !matches!(k.as_str(), "hwnd" | "guide_path"))
        })
    {
        return Err("invalid_guide_path");
    }
    let list = args["guide_path"]
        .as_array()
        .filter(|a| (1..=12).contains(&a.len()))
        .ok_or("invalid_guide_path")?;
    let mut out: Vec<String> = Vec::new();
    for v in list {
        let Some(s) = v.as_str().map(str::trim) else {
            return Err("invalid_guide_path");
        };
        if s.chars().count() > 36
            || s.chars().any(|c| {
                c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            || name(s).is_empty()
            || sensitive(s)
            || sensitive(&name(s))
            || out.last().is_some_and(|p| name(p) == name(s))
        {
            return Err("invalid_guide_path");
        }
        out.push(s.into())
    }
    Ok(out)
}

// Resolve only the current step and its immediate successor, never a hidden item.
pub(super) fn resolve(
    label: &str,
    groups: &[(isize, Area, Vec<RawUiaNode>)],
    mut visible: impl FnMut(Hit) -> bool,
) -> Result<Option<Hit>, &'static str> {
    let expected = name(label);
    let mut found = None;
    for (window, bounds, nodes) in groups {
        for n in nodes {
            if n.is_offscreen
                || n.is_password
                || !matches!(
                    n.control_type_id,
                    50000 | 50002 | 50003 | 50005 | 50007 | 50011 | 50013 | 50019 | 50024 | 50031
                )
                || name(&n.name) != expected
            {
                continue;
            }
            let frame = Area::from(n.rect);
            if frame.clip(*bounds) != Some(frame)
                || !(6..=1200).contains(&frame.w())
                || !(6..=420).contains(&frame.h())
            {
                continue;
            }
            let hit = Hit {
                window: *window,
                frame,
                kind: n.control_type_id,
            };
            if !visible(hit) {
                continue;
            }
            if sensitive(&name(&n.name)) || super::native::private(nodes, frame) {
                return Err("private_region");
            }
            if found.replace(hit).is_some() {
                return Err("guide_ambiguous");
            }
        }
    }
    Ok(found)
}

#[derive(Default)]
pub(super) struct Click {
    down: bool,
    inside: bool,
}
impl Click {
    pub fn active(&self) -> bool {
        self.down
    }
    pub fn sample(&mut self, down: bool, inside: bool) -> bool {
        if down && !self.down {
            self.inside = inside
        }
        self.inside &= inside;
        let released = self.down && !down && self.inside;
        self.down = down;
        released
    }
}

#[derive(Default)]
pub(super) struct Progress {
    pub index: usize,
    pub shown: Option<Hit>,
    next_was_visible: bool,
    candidate: Option<Hit>,
    pub clicked: bool,
}
impl Progress {
    // Require two independent snapshots of the same newly exposed successor.
    // A repaint or the overlay itself cannot be mistaken for menu navigation.
    pub fn observe(&mut self, current: Option<Hit>, next: Option<Hit>, last: bool) -> bool {
        if last && self.clicked {
            return true;
        }
        if self.shown.is_none() && !self.clicked {
            self.shown = current;
            self.next_was_visible = next.is_some();
            return false;
        }
        if next.is_some() && (self.clicked || !self.next_was_visible || current.is_none()) {
            if self.candidate == next {
                self.index += 1;
                *self = Self {
                    index: self.index,
                    ..Self::default()
                };
                return false;
            }
            self.candidate = next;
        } else {
            self.candidate = None
        }
        if !self.clicked && current.is_some() {
            self.shown = current
        }
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Tutor,
    Copilot,
}
#[derive(Default)]
struct Report {
    epoch: u64,
    step: usize,
    total: usize,
    state: &'static str,
    mode: Option<Mode>,
    requested: Option<Mode>,
    mouse_assist: bool,
    receipt: Option<&'static str>,
}
static REPORT: Mutex<Option<Report>> = Mutex::new(None);
pub(super) fn report(
    epoch: u64,
    step: usize,
    total: usize,
    state: &'static str,
    mode: Mode,
    mouse_assist: bool,
    receipt: Option<&'static str>,
) -> Option<Mode> {
    let mut r = REPORT.lock().ok()?;
    if EPOCH.load(Ordering::Acquire) != epoch {
        return None;
    }
    let previous = r.take().filter(|p| p.epoch == epoch);
    let request = previous
        .as_ref()
        .filter(|p| p.step == step && p.state == "guiding" && state == "guiding")
        .and_then(|p| p.requested);
    *r = Some(Report {
        epoch,
        step,
        total,
        state,
        mode: Some(mode),
        mouse_assist,
        receipt,
        ..Report::default()
    });
    request
}
pub(crate) fn status() -> Value {
    let guard = REPORT.lock().unwrap_or_else(|e| e.into_inner());
    let Some(r) = guard
        .as_ref()
        .filter(|p| p.epoch == EPOCH.load(Ordering::Acquire))
    else {
        return json!({"ok":true,"status":"idle","execution_status":"not_executed"});
    };
    json!({"ok":true,"status":r.state,"step":r.step,"total":r.total,"guide_mode":if r.mode==Some(Mode::Copilot){"copilot"}else{"tutor"},
        "local_shortcuts":false,"mouse_assist":r.mouse_assist,"last_assist":r.receipt,"execution_status":"not_executed","outcome_verified":false})
}
fn intent(text: &str) -> Option<Mode> {
    match text
        .trim()
        .trim_end_matches(['。', '！', '!', '.'])
        .to_ascii_lowercase()
        .as_str()
    {
        "切到协作" | "切换到协作" | "帮我点这一步" | "switch to copilot" => {
            Some(Mode::Copilot)
        }
        "切回教学" | "切回指引" | "我自己来" | "back to tutor" => Some(Mode::Tutor),
        _ => None,
    }
}
// Only HUD final transcripts / local commands can change the displayed mode.
// Even an exact command cannot authorize a physical click.
pub(crate) fn local_command(text: &str) -> bool {
    let Some(mode) = intent(text) else {
        return false;
    };
    let Ok(mut g) = REPORT.lock() else {
        return false;
    };
    let Some(r) = g.as_mut().filter(|r| {
        r.epoch == EPOCH.load(Ordering::Acquire)
            && matches!(r.state, "guiding" | "waiting_for_target")
    }) else {
        return false;
    };
    if r.mouse_assist && r.state == "guiding" {
        r.requested = Some(mode)
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    fn node(label: &str, x: i32) -> RawUiaNode {
        RawUiaNode {
            control_type_id: 50011,
            name: label.into(),
            rect: (x, 20, x + 80, 48),
            is_password: false,
            is_offscreen: false,
        }
    }
    fn find(label: &str, nodes: Vec<RawUiaNode>) -> Result<Option<Hit>, &'static str> {
        resolve(label, &[(11, Area(0, 0, 600, 400), nodes)], |_| true)
    }
    #[test]
    fn nested_path_requires_stable_visible_successor() {
        let labels = plan(&json!({"hwnd":11,"guide_path":["文件","导出","图片"]})).unwrap();
        let a = find(&labels[0], vec![node("文件(&F)", 10)]).unwrap();
        let b = find(&labels[1], vec![node("导出…\tCtrl+E", 130)]).unwrap();
        let c = find(&labels[2], vec![node("图片", 240)]).unwrap();
        assert!(a.is_some() && b.is_some() && c.is_some());
        let mut p = Progress::default();
        p.observe(a, None, false);
        p.observe(a, b, false);
        p.observe(a, None, false);
        p.observe(a, b, false);
        assert_eq!(p.index, 0);
        p.observe(a, b, false);
        assert_eq!(p.index, 1);
        p.observe(b, c, false);
        p.observe(b, c, false);
        p.observe(b, c, false);
        assert_eq!(p.index, 1);
        p.clicked = true;
        p.observe(None, None, false);
        p.observe(None, c, false);
        p.observe(None, c, false);
        assert_eq!(p.index, 2);
        assert!(!p.observe(c, None, true));
        p.clicked = true;
        assert!(p.observe(c, None, true))
    }
    #[test]
    fn reject_ambiguous_sensitive_or_unbound() {
        assert_eq!(
            find("File", vec![node("&File", 2), node("File", 90)]),
            Err("guide_ambiguous")
        );
        let mut n = node("File", 2);
        n.is_offscreen = true;
        assert_eq!(find("File", vec![n]).unwrap(), None);
        let mut secret = node("", 2);
        secret.is_password = true;
        assert_eq!(
            find("File", vec![secret, node("File", 2)]),
            Err("private_region")
        );
        for a in [
            json!({"guide_path":["File"]}),
            json!({"hwnd":1,"guide_path":[]}),
            json!({"hwnd":1,"guide_path":["File"],"auto_click":true}),
            json!({"hwnd":1,"guide_path":["File","&File"]}),
            json!({"hwnd":1,"guide_path":["Password"]}),
            json!({"hwnd":1,"guide_path":["File"],"x_norm":2}),
        ] {
            assert!(plan(&a).is_err())
        }
    }
    #[test]
    fn only_inside_press_release_counts() {
        let mut c = Click::default();
        for (down, inside) in [
            (true, false),
            (false, true),
            (true, true),
            (true, false),
            (false, true),
            (true, true),
        ] {
            assert!(!c.sample(down, inside))
        }
        assert!(c.sample(false, true));
        assert!(!c.sample(false, true));
    }
    #[test]
    fn exact_local_intent_does_not_mean_click() {
        assert_eq!(intent("切到协作。"), Some(Mode::Copilot));
        assert_eq!(intent("我自己来"), Some(Mode::Tutor));
        assert_eq!(intent("不要切到协作"), None);
        assert_eq!(intent("帮我点这一步然后发送"), None);
    }
}
