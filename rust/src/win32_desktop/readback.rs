//! Prove one local edit. No enumeration, clipboard, selection changes or exposed text.
use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(PartialEq, Eq, Debug, Clone, Copy)]
struct Field {
    child: isize,
    pid: u32,
    rect: (i32, i32, i32, i32),
    channel: &'static str,
}
struct Sample {
    field: Field,
    value: Vec<u16>,
    selection: Option<(usize, usize)>,
}
pub(super) struct Expectation {
    field: Field,
    digest: u64,
    y: f64,
}
impl Sample {
    fn expect(mut self, input: &str, w: &WindowInfo) -> Option<Expectation> {
        let (a, b) = self
            .selection
            .or_else(|| self.value.is_empty().then_some((0, 0)))?;
        if a > b || b > self.value.len() || input.is_empty() {
            return None;
        }
        let old = crate::hitl::hash(&self.value);
        self.value.splice(a..b, input.encode_utf16());
        let digest = crate::hitl::hash(&self.value);
        if old == digest || self.value.len() > 8192 {
            return None;
        }
        let (_, t, _, b) = self.field.rect;
        let y = ((t - w.top) as f64 + (b - w.top) as f64) * 500. / (w.bottom - w.top) as f64;
        (0.0..=1000.).contains(&y).then_some(Expectation {
            field: self.field,
            digest,
            y,
        })
    }
}
impl Expectation {
    fn matches(&self, now: &Sample) -> bool {
        self.field == now.field && self.digest == crate::hitl::hash(&now.value)
    }
    pub(super) fn check(
        &self,
        w: &WindowInfo,
        g: &ActionGate,
        ks: &KillSwitch,
        cancel: Option<&AtomicBool>,
        r: &mut Value,
    ) {
        r["readback_verified"] = json!(false);
        let Some(tick) = navigation::own_tick() else {
            return;
        };
        let valid = || {
            navigation::own_tick() == Some(tick)
                && !ks.is_triggered()
                && !cancel.is_some_and(|f| f.load(Ordering::Acquire))
                && crate::hitl::blocked().is_none()
                && document_current(w)
        };
        for delay in [45, 80] {
            std::thread::sleep(std::time::Duration::from_millis(delay));
            if !valid() || !sample(w, g).is_some_and(|s| self.matches(&s)) || !valid() {
                return;
            }
        }
        r["readback_verified"] = json!(true);
        r["field_proof"] = json!({"channel":self.field.channel,"scope":"field_only","samples":2,"center_y":self.y});
    }
}

pub(super) fn prepare(w: &WindowInfo, input: &str, g: &ActionGate) -> Option<Expectation> {
    sample(w, g)?.expect(input, w)
}

fn sample(w: &WindowInfo, g: &ActionGate) -> Option<Sample> {
    let hwnd = w.hwnd;
    if !w.is_foreground
        || w.is_minimized
        || w.is_elevated
        || w.process_name.is_empty()
        || crate::uia_html::is_uia_forbidden_process(&w.process_name)
        || crate::uia_html::secret_hint(&w.title)
        || crate::hitl::login_title(&w.process_name, &w.title)
        || g.is_privacy_blacklisted(&w.process_name, &w.title)
            .is_some()
        || !document_current(w)
    {
        return None;
    }
    unsafe {
        let mut gui: GUITHREADINFO = std::mem::zeroed();
        gui.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(0, &mut gui) == 0 || gui.hwndFocus.is_null() {
            return None;
        }
        let focus = gui.hwndFocus;
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(focus, &mut pid);
        if thread == 0
            || pid != w.pid
            || GetAncestor(focus, GA_ROOT) as isize != hwnd
            || GetForegroundWindow() as isize != hwnd
            || IsWindowVisible(focus) == 0
        {
            return None;
        }
        let mut r = std::mem::zeroed();
        if GetWindowRect(focus, &mut r) == 0
            || r.right <= r.left
            || r.bottom <= r.top
            || r.left < w.left
            || r.top < w.top
            || r.right > w.right
            || r.bottom > w.bottom
        {
            return None;
        }
        let mut field = Field {
            child: focus as isize,
            pid,
            rect: (r.left, r.top, r.right, r.bottom),
            channel: "win32_edit",
        };
        let mut class = [0u16; 128];
        let n = GetClassNameW(focus, class.as_mut_ptr(), class.len() as i32);
        if n <= 0 {
            return None;
        }
        let native = String::from_utf16_lossy(&class[..n as usize]).eq_ignore_ascii_case("edit");
        if native && GetWindowLongW(focus, GWL_STYLE) & ES_PASSWORD != 0 {
            return None;
        }
        let (value, selection) = if native {
            let query = |msg, wparam, lparam| {
                let mut result = 0;
                (SendMessageTimeoutW(
                    focus,
                    msg,
                    wparam,
                    lparam,
                    SMTO_ABORTIFHUNG | SMTO_BLOCK,
                    60,
                    &mut result,
                ) != 0)
                    .then_some(result)
            };
            if query(0x00d2, 0, 0)? != 0 {
                return None;
            } // EM_GETPASSWORDCHAR
            let sel = query(0x00b0, 0, 0)?; // EM_GETSEL, packed offsets only, no cross-process pointers
            let length = query(WM_GETTEXTLENGTH, 0, 0)?;
            if length > 8192 {
                return None;
            }
            let mut buf = vec![0u16; length + 1];
            if query(WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize)? != length
                || query(WM_GETTEXTLENGTH, 0, 0)? != length
                || query(0x00b0, 0, 0)? != sel
            {
                return None;
            }
            buf.truncate(length);
            (buf, Some((sel & 65535, (sel >> 16) & 65535)))
        } else {
            field.channel = "uia_value";
            (
                crate::uia_html::focused_value(hwnd, w.pid, field.child)?,
                None,
            )
        };
        if GetGUIThreadInfo(0, &mut gui) == 0
            || gui.hwndFocus != focus
            || GetForegroundWindow() as isize != hwnd
        {
            return None;
        }
        Some(Sample {
            field,
            value,
            selection,
        })
    }
}

#[test]
fn rc4_exact_edit_checks_selection_identity_and_entire_value() {
    let w = WindowInfo {
        hwnd: 1,
        pid: 7,
        process_name: "fixture".into(),
        title: "".into(),
        left: 0,
        top: 0,
        right: 200,
        bottom: 100,
        is_foreground: true,
        is_minimized: false,
        is_elevated: false,
    };
    let field = Field {
        child: 3,
        pid: 7,
        rect: (10, 20, 80, 40),
        channel: "test",
    };
    let sample = |s: &str, selection| Sample {
        field,
        value: s.encode_utf16().collect(),
        selection,
    };
    let proof = sample("A😀B", Some((1, 3))).expect("C", &w).unwrap();
    assert!(proof.matches(&sample("ACB", None)));
    assert!(!proof.matches(&sample("ACBx", None)));
    assert!(!proof.matches(&Sample {
        field: Field { child: 4, ..field },
        ..sample("ACB", None)
    }));
    assert!(sample("A", Some((0, 1))).expect("A", &w).is_none());
    assert!(sample("A", None).expect("B", &w).is_none());
    assert!(sample("", None).expect("B", &w).is_some());
}
