//! Negative limits from the user's instruction. A hint never grants a capability.
#[derive(Default)]
pub(super) struct Scope {
    pub web_only: bool,
    pub no_open: bool,
    pub passive: bool,
    pub source: Option<Source>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Source {
    Desktop,
    Web,
}

impl Scope {
    pub fn bind(&mut self, source: Source) -> bool {
        if self.source.is_some_and(|old| old != source) || self.web_only && source != Source::Web {
            return false;
        }
        self.source = Some(source);
        true
    }
    pub fn web_seen(&self) -> bool {
        self.source == Some(Source::Web)
    }

    pub fn new(text: &str) -> Self {
        let direct = crate::consent::instruction_text(text).to_lowercase();
        let has = |xs: &[&str]| xs.iter().any(|s| direct.contains(s));
        let web = has(&[
            "网页",
            "浏览器",
            "页面",
            "edge",
            "browser",
            "web page",
            "cdp",
        ]);
        let web_only = web
            && (has(&[
                "background browser only",
                "cdp only",
                "do not use the desktop",
            ]) || direct.split(['，', '。', '；', ',', ';']).any(|clause| {
                (["仅用", "只用", "仅使用", "只使用", "只在", "仅在"]
                    .iter()
                    .any(|p| clause.contains(p))
                    && ["后台", "cdp"].iter().any(|p| clause.contains(p)))
                    || (["禁止", "不得", "不要"].iter().any(|p| clause.contains(p))
                        && clause.contains("桌面"))
            }));
        Self {
            web_only,
            no_open: has(&[
                "不要新建",
                "禁止新建",
                "不要新开",
                "不新开",
                "不要另开",
                "no new tab",
                "do not open a new",
            ]),
            passive: has(&[
                "不要切窗",
                "禁止切窗",
                "仅后台",
                "只在后台",
                "不激活窗口",
                "do not switch windows",
                "without activating",
            ]),
            ..Self::default()
        }
    }
    pub fn allows(&self, name: &str, overview: bool) -> bool {
        if self.web_only && !name.starts_with("web_bg_") {
            return false;
        }
        if self.no_open && matches!(name, "web_bg_open" | "browser_open_url" | "recipe_replay") {
            return false;
        }
        if self.passive && !name.starts_with("web_bg_") && !super::overview_tool(name) {
            return false;
        }
        if overview {
            if name == "web_bg_snapshot" {
                return self.source != Some(Source::Desktop);
            }
            if self.web_seen() {
                return false;
            }
        }
        true
    }
}

#[test]
fn of05_source_limits_are_not_permissions() {
    for t in ["仅在后台查看网页未读，禁止新建标签", "CDP only, no new tab"] {
        let s = Scope::new(t);
        assert!(s.allows("web_bg_snapshot", true));
        for n in [
            "desktop_list_windows",
            "desktop_click",
            "recipe_replay",
            "web_bg_open",
            "browser_open_url",
        ] {
            assert!(!s.allows(n, true));
        }
    }
    let mut s = Scope::default();
    assert!(s.allows("desktop_inspect_html", true) && s.allows("web_bg_snapshot", true));
    assert!(s.bind(Source::Web));
    assert!(!s.bind(Source::Desktop));
    assert!(!s.allows("desktop_capture_window", true));
    let mut s = Scope::default();
    assert!(s.bind(Source::Desktop));
    assert!(!s.bind(Source::Web));
    assert!(!s.allows("web_bg_snapshot", true));
    assert!(!super::overview_tool("web_bg_click"));
    assert!(!super::overview_tool("web_bg_type"));
}
