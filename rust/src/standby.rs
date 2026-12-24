//! Session-only observers. No agent, network, input or durable screenshot path.
use crate::{
    guidance::Area,
    safety::{ActionGate, KillSwitch},
    win32_desktop as desk,
};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
pub(crate) mod im;
mod menu;
pub use menu::menu;
pub(crate) use menu::{active, pop, stop};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Change,
    Icon,
    Green,
    Number(i32),
    Window,
    File,
    Folder,
}
impl Mode {
    fn name(self, en: bool) -> &'static str {
        let pair = match self {
            Self::Change => ("区域变化", "Region change"),
            Self::Green => ("变为绿色", "Turns green"),
            Self::Number(_) => ("数值超限", "Above limit"),
            Self::Icon => ("图标提醒", "Icon alert"),
            Self::Window => ("窗口状态", "Window state"),
            Self::File => ("文件更新", "File update"),
            Self::Folder => ("目录变化", "Folder change"),
        };
        if en {
            pair.1
        } else {
            pair.0
        }
    }
    fn delay(self) -> u64 {
        match self {
            Self::Icon => 320,
            Self::Number(_) => 1000,
            Self::File | Self::Folder => 1200,
            _ => 400,
        }
    }
}

#[derive(Debug)]
enum Source {
    Window {
        hwnd: isize,
        pid: u32,
        exe: String,
        size: (i32, i32),
        offset: Area,
    },
    Path(PathBuf),
}
struct Target {
    mode: Mode,
    source: Source,
}
enum Sample {
    Pixels(Vec<u8>),
    Value(u64),
    Hidden,
    Closed,
    Invalid,
}
fn safe_window(w: &desk::WindowInfo, gate: &ActionGate) -> bool {
    w.pid != 0
        && w.pid != std::process::id()
        && !w.process_name.is_empty()
        && !w.is_elevated
        && !crate::uia_html::is_uia_forbidden_process(&w.process_name)
        && !crate::guidance::sensitive(&w.title)
        && gate
            .is_privacy_blacklisted(&w.process_name, &w.title)
            .is_none()
}
fn interactive() -> bool {
    use windows_sys::Win32::System::StationsAndDesktops::*;
    unsafe {
        let d = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if d.is_null() {
            return false;
        }
        let mut name = [0u16; 64];
        let mut used = 0;
        let ok = GetUserObjectInformationW(d, UOI_NAME, name.as_mut_ptr().cast(), 128, &mut used);
        CloseDesktop(d);
        ok != 0
            && String::from_utf16_lossy(&name[..name.iter().position(|x| *x == 0).unwrap_or(64)])
                .eq_ignore_ascii_case("default")
    }
}
fn class(hwnd: isize) -> String {
    let mut buf = [0u16; 96];
    let n = unsafe { GetClassNameW(hwnd as HWND, buf.as_mut_ptr(), 96) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}
fn local(path: &std::path::Path) -> bool {
    use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
    let mut units = path.as_os_str().encode_wide();
    let drive = [units.next().unwrap_or(0), 58, 92, 0];
    if units.next() != Some(58) || units.next() != Some(92) {
        return false;
    }
    // DRIVE_REMOVABLE or DRIVE_FIXED. No network drives or reparse points.
    if !matches!(
        unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(drive.as_ptr()) },
        2 | 3
    ) {
        return false;
    }
    let mut current = PathBuf::new();
    for part in path.components() {
        current.push(part);
        if current.is_absolute()
            && std::fs::symlink_metadata(&current).is_ok_and(|m| m.file_attributes() & 0x400 != 0)
        {
            return false;
        }
    }
    true
}
impl Target {
    fn bind(mode: Mode, w: desk::WindowInfo, r: Option<Area>, g: &ActionGate) -> Option<Self> {
        if !safe_window(&w, g) || w.is_minimized {
            return None;
        }
        let size = (w.right - w.left, w.bottom - w.top);
        let offset = if mode == Mode::Window {
            Area(0, 0, 0, 0)
        } else {
            let Area(l, t, r, b) = r?;
            if l < w.left
                || t < w.top
                || r > w.right
                || b > w.bottom
                || !(8..=768).contains(&(r - l))
                || !(8..=512).contains(&(b - t))
                || (r - l) * (b - t) > 160000
            {
                return None;
            }
            let taskbar = matches!(
                class(w.hwnd).as_str(),
                "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            );
            if taskbar
                && (!w.process_name.eq_ignore_ascii_case("explorer.exe") || mode != Mode::Icon)
            {
                return None;
            }
            if mode == Mode::Icon && ((r - l) > 192 || (b - t) > 192) {
                return None;
            }
            Area(l - w.left, t - w.top, r - w.left, b - w.top)
        };
        Some(Self {
            mode,
            source: Source::Window {
                hwnd: w.hwnd,
                pid: w.pid,
                exe: w.process_name,
                size,
                offset,
            },
        })
    }
    fn read(&self, g: &ActionGate, number: &mut Option<(u64, u64)>, c: &Control) -> Sample {
        let (hwnd, pid, exe, size, off) = match &self.source {
            Source::Path(path) => {
                if !local(path) {
                    return Sample::Invalid;
                }
                return match std::fs::symlink_metadata(path) {
                    Ok(m) if !m.is_symlink() => {
                        Sample::Value(crate::hitl::hash((m.modified().ok(), m.len())))
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Sample::Closed,
                    _ => Sample::Invalid,
                };
            }
            Source::Window {
                hwnd,
                pid,
                exe,
                size,
                offset,
            } => (*hwnd, *pid, exe, size, *offset),
        };
        let Some(w) = desk::get_window_info(Some(hwnd)) else {
            return Sample::Closed;
        };
        if w.pid != pid || *exe != w.process_name || !safe_window(&w, g) {
            return Sample::Invalid;
        }
        if self.mode == Mode::Window {
            return Sample::Value(crate::hitl::hash((&w.title, w.is_minimized, unsafe {
                GetLastActivePopup(hwnd as HWND)
            }
                as isize)));
        }
        if w.is_minimized || unsafe { IsWindowVisible(hwnd as HWND) } == 0 {
            return Sample::Hidden;
        }
        if (w.right - w.left, w.bottom - w.top) != *size {
            return Sample::Invalid;
        }
        let area = Area(w.left + off.0, w.top + off.1, w.left + off.2, w.top + off.3);
        if self.mode == Mode::Icon {
            let mut pos = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
            if unsafe { GetCursorPos(&mut pos) } == 0
                || (area.0..area.2).contains(&pos.x) && (area.1..area.3).contains(&pos.y)
            {
                return Sample::Hidden;
            }
        }
        let check = || {
            crate::guidance::uncovered(hwnd, area)
                && desk::get_window_at_point((area.0 + area.2) / 2, (area.1 + area.3) / 2)
                    .is_some_and(|other| {
                        other.hwnd == hwnd
                            && other.pid == pid
                            && other.bbox() == w.bbox()
                            && safe_window(&other, g)
                    })
        };
        if !check() {
            return Sample::Hidden;
        }
        let Ok((width, height, rgb)) =
            desk::capture_rect_rgb(area.0, area.1, off.2 - off.0, off.3 - off.1)
        else {
            return Sample::Hidden;
        };
        if !check() {
            return Sample::Hidden;
        }
        if let Mode::Number(n) = self.mode {
            // Cache the threshold decision, never the recognized number or text.
            let stamp = crate::hitl::hash(&rgb);
            if let Some((prev, v)) = *number {
                if prev == stamp {
                    return Sample::Value(v);
                }
            }
            c.ocr_calls.fetch_add(1, Ordering::Relaxed);
            let o = crate::ocr::recognize(width, height, &rgb);
            let s = o["text"].as_str().unwrap_or("").trim();
            if o["truncated"] == true || crate::guidance::sensitive(s) {
                return Sample::Hidden;
            }
            return match s.parse::<f64>() {
                Ok(v) if v.is_finite() => {
                    let hit = (v > n as f64) as u64;
                    *number = Some((stamp, hit));
                    Sample::Value(hit)
                }
                _ => Sample::Hidden,
            };
        }
        if self.mode == Mode::Green {
            return Sample::Value(green(&rgb) as u64);
        }
        Sample::Pixels(rgb)
    }
}
fn green(p: &[u8]) -> bool {
    p.chunks_exact(3)
        .filter(|c| c[1] > 90 && c[1].saturating_sub(c[0].max(c[2])) >= 35)
        .count()
        * 30
        > p.len()
}
fn changed(a: &Sample, b: &Sample, icon: bool) -> bool {
    match (a, b) {
        (Sample::Pixels(x), Sample::Pixels(y)) if x.len() == y.len() => {
            let n = x
                .chunks_exact(3)
                .zip(y.chunks_exact(3))
                .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) >= 38))
                .count();
            n >= 4 && n * if icon { 300 } else { 100 } >= x.len()
        }
        (Sample::Value(a), Sample::Value(b)) => a != b,
        _ => true,
    }
}
#[derive(Default)]
struct Filter {
    base: Option<Sample>,
    pending: Option<Sample>,
    flash: Option<Duration>,
    last: Option<Duration>,
    last_delta: Option<Duration>,
    flash_running: bool,
}
impl Filter {
    fn observe(&mut self, mode: Mode, s: Sample, t: Duration) -> bool {
        let icon = mode == Mode::Icon;
        if matches!(s, Sample::Hidden | Sample::Invalid | Sample::Closed) {
            self.pending = None;
            self.flash = None;
            return false;
        }
        let Some(old) = self.base.as_ref() else {
            self.base = Some(s);
            return false;
        };
        if !changed(old, &s, icon) {
            if icon && self.pending.is_some() {
                self.flash = Some(t)
            }
            self.pending = None;
            return false;
        }
        // Coalesce the entire flash train, even if it continues past the cooldown.
        let continuing = icon
            && self
                .last_delta
                .is_some_and(|d| t.saturating_sub(d) < Duration::from_secs(3));
        if !continuing {
            self.flash_running = false;
        }
        self.last_delta = Some(t);
        let blink = icon
            && self
                .flash
                .is_some_and(|a| t.saturating_sub(a) <= Duration::from_secs(2));
        if !blink && !self.pending.as_ref().is_some_and(|p| !changed(p, &s, icon)) {
            self.pending = Some(s);
            return false;
        }
        let rising =
            !matches!(mode, Mode::Number(_) | Mode::Green) || matches!(s, Sample::Value(1));
        self.pending = None;
        self.flash = None;
        self.base = Some(s);
        if !rising
            || (continuing && icon && self.last.is_some() && self.flash_running)
            || self.last.is_some_and(|prev| {
                t.saturating_sub(prev) < Duration::from_secs(if icon { 10 } else { 2 })
            })
        {
            return false;
        }
        self.flash_running = icon;
        self.last = Some(t);
        true
    }
}
#[derive(Default)]
struct Control {
    stop: AtomicBool,
    paused: AtomicBool,
    hits: AtomicU32,
    reads: AtomicU32,
    skips: AtomicU32,
    ocr_calls: AtomicU32,
}
fn watch(
    mut send: impl FnMut(&'static str),
    target: Target,
    ks: &KillSwitch,
    c: &Control,
    limit: Duration,
) {
    let start = Instant::now();
    let mut filter = Filter::default();
    let mut paused = false;
    let gate = ks.input_gate();
    let mut number = None;
    let mut hidden = 0;
    while start.elapsed() < limit && !c.stop.load(Ordering::Acquire) && !ks.is_triggered() {
        if c.paused.load(Ordering::Acquire) || !interactive() {
            if !paused {
                send("paused");
                paused = true
            }
            std::thread::sleep(Duration::from_millis(300));
            continue;
        }
        if paused {
            filter = Filter::default();
            paused = false;
            send("resumed")
        }
        // Only immutable program-level privacy filters apply to local observation.
        let sample = target.read(&gate, &mut number, c);
        if c.stop.load(Ordering::Acquire) || ks.is_triggered() {
            return;
        }
        if !interactive() || c.paused.load(Ordering::Acquire) {
            paused = true;
            continue;
        }
        match sample {
            Sample::Closed => {
                send("closed");
                return;
            }
            Sample::Invalid => {
                send("invalid");
                return;
            }
            Sample::Hidden => {
                hidden += 1;
                c.skips.fetch_add(1, Ordering::Relaxed);
                if hidden == 5 {
                    send("hidden")
                }
            }
            _ => {
                hidden = 0;
                c.reads.fetch_add(1, Ordering::Relaxed);
            }
        }
        let first = filter.base.is_none();
        if filter.observe(target.mode, sample, start.elapsed()) {
            c.hits.fetch_add(1, Ordering::Relaxed);
            send("changed")
        } else if first && filter.base.is_some() {
            send("ready")
        }
        std::thread::sleep(Duration::from_millis(target.mode.delay()));
    }
    if start.elapsed() >= limit {
        send("expired")
    }
}

// One bounded, read-only invocation for a host Agent. Offsets are physical pixels.
pub fn cli(root: &std::path::Path, args: &[String]) -> Result<(), String> {
    desk::ensure_dpi_aware();
    let usage="standby <5..3600 seconds> <change|icon|green|number=N|window> <hwnd> [left top right bottom]";
    if args.len() < 3 {
        return Err(usage.into());
    }
    let seconds = args[0]
        .parse::<u64>()
        .ok()
        .filter(|n| (5..=3600).contains(n))
        .ok_or(usage)?;
    let mode = match args[1].as_str() {
        "change" => Mode::Change,
        "icon" => Mode::Icon,
        "green" => Mode::Green,
        "window" => Mode::Window,
        s => Mode::Number(
            s.strip_prefix("number=")
                .and_then(|x| x.parse().ok())
                .ok_or(usage)?,
        ),
    };
    let id = args[2]
        .parse::<isize>()
        .ok()
        .filter(|h| *h > 0)
        .ok_or(usage)?;
    let w = desk::get_window_info(Some(id)).ok_or("window_not_found")?;
    let area = if mode == Mode::Window && args.len() == 3 {
        None
    } else if mode != Mode::Window && args.len() == 7 {
        let arg = |n: usize| {
            args[n]
                .parse::<i32>()
                .ok()
                .filter(|v| (0..=65535).contains(v))
                .ok_or(usage)
        };
        Some(Area(
            w.left + arg(3)?,
            w.top + arg(4)?,
            w.left + arg(5)?,
            w.top + arg(6)?,
        ))
    } else {
        return Err(usage.into());
    };
    let ks = KillSwitch::new(root);
    let target = Target::bind(mode, w, area, &ks.input_gate()).ok_or("target_not_allowed")?;
    let c = Control::default();
    let start = Instant::now();
    watch(
        |event| {
            println!(
                "{}",
                serde_json::json!({"event":event,"ms":start.elapsed().as_millis()})
            )
        },
        target,
        &ks,
        &c,
        Duration::from_secs(seconds),
    );
    let reads = c.reads.load(Ordering::Relaxed);
    println!(
        "{}",
        serde_json::json!({"ocr_calls":c.ocr_calls.load(Ordering::Relaxed),"reads":reads,"skips":c.skips.load(Ordering::Relaxed),"events":c.hits.load(Ordering::Relaxed)})
    );
    if reads == 0 {
        Err("no_valid_observations".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pix(n: u8) -> Sample {
        Sample::Pixels(vec![n; 300])
    }
    #[test]
    fn flashes_are_coalesced_and_hover_is_not_an_alert() {
        let mut f = Filter::default();
        for (t, v) in [11, 100, 11].into_iter().enumerate() {
            assert!(!f.observe(Mode::Icon, pix(v), Duration::from_millis(t as u64 * 200)))
        }
        assert!(f.observe(Mode::Icon, pix(110), Duration::from_millis(600)));
        for t in 4..95 {
            assert!(!f.observe(
                Mode::Icon,
                pix(if t % 2 == 0 { 11 } else { 110 }),
                Duration::from_millis(200 * t)
            ))
        }
    }
    #[test]
    fn threshold_requires_a_fresh_stable_crossing() {
        assert!(green(&[20, 220, 30]));
        assert!(!green(&[250, 240, 80]));
        let mut f = Filter::default();
        for (t, v) in [1, 1, 0, 0, 1, 1, 1].into_iter().enumerate() {
            assert_eq!(
                f.observe(Mode::Green, Sample::Value(v), Duration::from_secs(t as u64)),
                t == 5
            );
        }
    }
    #[test]
    fn hidden_frame_revokes_pending_evidence() {
        let mut f = Filter::default();
        for v in [pix(0), pix(99), Sample::Hidden, pix(99)] {
            assert!(!f.observe(Mode::Change, v, Duration::ZERO))
        }
        assert!(f.observe(Mode::Change, pix(99), Duration::from_secs(2)));
    }
}

#[test]
fn local_file_metadata_only() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("report.txt");
    std::fs::write(&p, b"demo").unwrap();
    let target = Target {
        mode: Mode::File,
        source: Source::Path(p.clone()),
    };
    let g = ActionGate::new();
    let c = Control::default();
    let first = target.read(&g, &mut None, &c);
    assert!(matches!(first, Sample::Value(_)));
    std::fs::write(&p, b"updated").unwrap();
    assert!(changed(&first, &target.read(&g, &mut None, &c), false));
    assert!(!local(std::path::Path::new(r"\\host\share\report.txt")));
}
