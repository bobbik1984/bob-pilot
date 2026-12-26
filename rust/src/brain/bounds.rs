//! Host-imposed ceiling for a single CLI turn. Never expands the ActionGate.
use serde_json::{json, Value};
#[derive(Clone)]
pub enum Bounds {
    Web,
    Windows(Vec<(i64, u64)>),
}
impl Bounds {
    pub fn parse(scope: &str) -> Option<Self> {
        if scope == "web" {
            return Some(Self::Web);
        }
        let mut allowed = vec![];
        for item in scope.strip_prefix("windows:")?.split(',') {
            let h = item.parse::<i64>().ok().filter(|h| *h > 0)?;
            if allowed.len() >= 16 {
                return None;
            }
            allowed.push((h, crate::observation::pin(h)?));
        }
        Some(Self::Windows(allowed))
    }
    pub fn offers(&self, name: &str) -> bool {
        if name == "plan_checks" {
            return true;
        }
        match self {
            Self::Web => matches!(name, "web_bg_review" | "web_bg_snapshot" | "web_bg_click" | "web_bg_type"),
            Self::Windows(_) => matches!(
                name,
                "desktop_list_windows"
                    | "desktop_inspect_html"
                    | "desktop_capture_window"
                    | "desktop_zoom_crop"
                    | "desktop_focus_window"
                    | "desktop_click"
                    | "desktop_type"
                    | "desktop_hotkey"
                    | "desktop_drag"
                    | "desktop_scroll"
                    | "sheet_read_tsv"
                    | "sheet_fill_cells"
            ),
        }
    }
    pub fn accepts(&self, name: &str, args: &Value) -> bool {
        if !self.offers(name) {
            return false;
        }
        if let Self::Windows(allowed) = self {
            if name == "desktop_list_windows" || name == "plan_checks" {
                return true;
            }
            let Some(h) = args["hwnd"].as_i64() else {
                return false;
            };
            return allowed
                .iter()
                .any(|(id, p)| *id == h && crate::observation::pin(h) == Some(*p))
                && args["restore_previous"] != true;
        }
        true
    }
    #[cfg(windows)]
    pub fn follow_verified_child(&mut self, h: i64, proof: u64) {
        if let Self::Windows(all) = self {
            if all.len() < 16 && crate::observation::pin(h) == Some(proof) {
                all.push((h, proof))
            }
        }
    }
    #[cfg(windows)]
    pub fn list(&self, gate: &crate::safety::ActionGate) -> Value {
        let Self::Windows(all) = self else {
            return crate::hitl::reject("outside_scope");
        };
        let windows = all
            .iter()
            .filter_map(|(h, p)| {
                let w = crate::win32_desktop::get_window_info(Some(*h as isize))?;
                (crate::observation::pin(*h) == Some(*p)
                    && !w.is_elevated
                    && gate
                        .is_privacy_blacklisted(&w.process_name, &w.title)
                        .is_none())
                .then_some(w)
            })
            .collect::<Vec<_>>();
        json!({"ok":true,"count":windows.len(),"windows":windows,"scope":"bound_windows_only"})
    }
}

#[test]
fn rc3_bound_windows_deny_global_or_foreign_observations() {
    for s in ["", "windows:", "windows:0", "windows:no", "all"] {
        assert!(Bounds::parse(s).is_none());
    }
    let only = Bounds::Windows(vec![(1, 11)]);
    assert!(only.offers("desktop_list_windows"));
    assert!(!only.accepts("desktop_capture_window", &json!({"hwnd":2})));
    assert!(!only.accepts("desktop_zoom_crop", &json!({})));
    assert!(!only.offers("desktop_capture_screen"));
    assert!(!only.offers("web_bg_open"));
    assert!(!Bounds::Web.offers("desktop_list_windows"));
    assert!(!Bounds::Web.offers("browser_open_url"));
    assert!(Bounds::Web.offers("web_bg_snapshot"));
}
