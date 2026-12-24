//! Observe a visible search dispatched by this standalone turn. Never attach
//! to a personal profile or infer foreground ownership from a title alone.
use super::*;
use windows_sys::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE};

fn handler(protocol: &str) -> Option<String> {
    let scheme = match protocol.to_ascii_lowercase().as_str() {
        "http" => windows_sys::w!("http"),
        "https" => windows_sys::w!("https"),
        _ => return None,
    };
    let mut buf = [0u16; 2048];
    let mut len = buf.len() as u32;
    let hr = unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_EXECUTABLE,
            scheme,
            windows_sys::w!("open"),
            buf.as_mut_ptr(),
            &mut len,
        )
    };
    if hr != 0 || len < 2 || len as usize > buf.len() {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize - 1]))
}

// Compare only in memory. A malformed URL, missing term or an unrecognized
// handler cannot establish evidence or authorize moving the foreground.
fn term(url: &str) -> Option<String> {
    let raw = url
        .split('#')
        .next()?
        .split_once('?')?
        .1
        .split('&')
        .find_map(|p| {
            let (k, v) = p.split_once('=')?;
            matches!(k, "q" | "wd" | "query" | "text" | "keyword").then_some(v)
        })?;
    let mut bytes = raw.bytes();
    let mut out = Vec::new();
    while let Some(b) = bytes.next() {
        out.push(match b {
            b'+' => b' ',
            b'%' => {
                let hex = |x: u8| (x as char).to_digit(16).map(|v| v as u8);
                hex(bytes.next()?)? * 16 + hex(bytes.next()?)?
            }
            _ => b,
        });
    }
    let query = String::from_utf8(out).ok()?.trim().to_lowercase();
    (!query.is_empty() && !query.chars().any(char::is_control)).then_some(query)
}

// Some browsers place an untitled presentation surface over the content
// window. Accept a direct, same-thread owner only for returning focus. Never
// use this relation for pixels, input, or crossing application boundaries.
pub(super) fn owned_surface(surface: &WindowInfo, owner: &WindowInfo) -> bool {
    let f = surface.hwnd as _;
    let w = owner.hwnd as _;
    surface.pid != 0
        && surface.pid == owner.pid
        && surface.process_name == owner.process_name
        && surface.title.is_empty()
        && !owner.title.is_empty()
        && !surface.is_minimized
        && !owner.is_minimized
        && !surface.is_elevated
        && !owner.is_elevated
        && surface.left.abs_diff(owner.left) <= 24
        && surface.top.abs_diff(owner.top) <= 24
        && surface.right.abs_diff(owner.right) <= 24
        && surface.bottom.abs_diff(owner.bottom) <= 24
        && unsafe {
            GetWindow(f, GW_OWNER) == w
                && IsWindowVisible(f) != 0
                && IsWindowVisible(w) != 0
                && GetWindowThreadProcessId(f, std::ptr::null_mut())
                    == GetWindowThreadProcessId(w, std::ptr::null_mut())
        }
}

pub(crate) struct Visit {
    handler: Option<String>,
    query: Option<String>,
    origin: Option<(WindowInfo, u32)>,
    activated: Option<(isize, u32)>,
    previous: isize,
}

impl Visit {
    pub(crate) fn begin(url: &str, gate: &ActionGate) -> Self {
        let handler = url.split_once(':').and_then(|(scheme, _)| handler(scheme));
        let previous = foreground();
        let origin = input_tick().and_then(|tick| {
            first_origin(get_window_info(Some(previous)), gate).map(|w| (w, tick))
        });
        Self {
            handler,
            query: term(url),
            origin,
            activated: None,
            previous,
        }
    }
    pub(crate) fn origin(&self) -> Option<WindowInfo> {
        self.origin.as_ref().map(|(window, _)| window.clone())
    }

    fn browser(&self, w: &WindowInfo) -> bool {
        !w.is_elevated
            && !w.is_minimized
            && self
                .handler
                .as_ref()
                .is_some_and(|path| query_process_path(w.pid).0.eq_ignore_ascii_case(path))
    }
    // Only a foreground transition adjacent to this dispatch may authorize a
    // return. Never wait for the network, or adopt a later unrelated switch.
    pub(crate) fn dispatched(&mut self, cancel: &AtomicBool) -> &'static str {
        let Some((old, tick)) = &self.origin else {
            return "no_eligible_origin";
        };
        let start = Instant::now();
        // A browser may activate a transient window before its actual tab.
        // Bind only to the window with the requested title, while unchanged.
        while start.elapsed() < Duration::from_millis(1500) {
            if cancel.load(Ordering::Acquire) || input_tick() != Some(*tick) {
                return "interrupted";
            }
            let fg = foreground();
            if fg != 0 && fg != self.previous && fg != old.hwnd {
                if let Some(w) = get_window_info(Some(fg)) {
                    if !self.browser(&w) {
                        self.activated = None;
                        return "unrelated_foreground";
                    }
                    self.activated = Some((w.hwnd, w.pid));
                    if self.matches_query(&w) {
                        return "matched_title";
                    }
                    // A maximized browser may expose only its owned surface as foreground.
                    let owner = unsafe { GetWindow(w.hwnd as _, GW_OWNER) } as isize;
                    if owner != 0
                        && get_window_info(Some(owner))
                            .is_some_and(|o| owned_surface(&w, &o) && self.matches_query(&o))
                    {
                        return "matched_owner";
                    }
                }
            } else {
                self.activated = None;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        if self.activated.is_some() {
            "browser_activated"
        } else {
            "no_activation"
        }
    }
    pub(crate) fn matches_result(&self, w: &WindowInfo) -> bool {
        self.matches_query(w) && self.browser(w)
    }
    fn matches_query(&self, w: &WindowInfo) -> bool {
        self.query
            .as_ref()
            .is_some_and(|term| w.title.to_lowercase().contains(term))
    }
    pub(crate) fn observe(&mut self, w: &WindowInfo, gate: &ActionGate) -> bool {
        if !self.matches_query(w) || !self.browser(w) || !matches_now(w) {
            return false;
        }
        if let Some(surface) = get_window_info(None).filter(|s| {
            (self.activated == Some((s.hwnd, s.pid)) || self.activated == Some((w.hwnd, w.pid)))
                && settled(s)
                && eligible(s, gate)
                && eligible(w, gate)
                && (identity(s, w) || owned_surface(s, w))
        }) {
            if let Some((old, tick)) = self.origin.take().filter(|(old, tick)| {
                old.hwnd != w.hwnd
                    && old.hwnd != surface.hwnd
                    && input_tick() == Some(*tick)
                    && eligible(old, gate)
                    && matches_now(old)
            }) {
                let owner = (surface.hwnd != w.hwnd).then(|| w.clone());
                BACK.with(|b| {
                    b.replace(Some(ReturnPoint {
                        old,
                        target: surface,
                        tick,
                        restored_minimized: false,
                        browser_owner: owner,
                    }))
                });
            }
        }
        true
    }
}

#[test]
fn search_term_decoding_is_bounded_to_one_query() {
    assert_eq!(
        term("https://example.org/?q=%E6%9F%A5+test%2B&flag=1#next").as_deref(),
        Some("查 test+")
    );
    assert_eq!(term("https://example.org/?wd=abc").as_deref(), Some("abc"));
    for u in [
        "https://example.org/#?q=test",
        "?q=%",
        "?q=%xx",
        "?q=+",
        "?q=%ff",
        "?ref=q=bad",
    ] {
        assert!(term(u).is_none());
    }
}
