use super::super::route::{self, Click, Hit, Mode, Progress};
use super::*;
use crate::{hitl, safety::ActionRequest, uia_html};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON;

type ResultOf<T> = Result<T, &'static str>;
struct Walk {
    root: desk::WindowInfo,
    path: Vec<String>,
    english: bool,
    epoch: u64,
    ks: KillSwitch,
}
impl Walk {
    fn live(&self) -> bool {
        EPOCH.load(Ordering::Acquire) == self.epoch
            && !crate::input_guard::INPUT.closing()
            && hitl::blocked().is_none()
            && !unsafe { escaped() }
    }
    fn check(&self, gate: &ActionGate) -> ResultOf<desk::WindowInfo> {
        if !self.live() || self.ks.is_triggered() || gate.control_mode != "tutor" {
            return Err("guide_cancelled");
        }
        desk::get_window_info(Some(self.root.hwnd))
            .filter(|w| {
                w.pid == self.root.pid
                    && w.title == self.root.title
                    && w.process_name == self.root.process_name
                    && front(w)
                    && allowed(w, gate)
                    && !sensitive(&w.title)
                    && !uia_html::is_uia_forbidden_process(&w.process_name)
                    && !uia_html::modal(w.hwnd)
            })
            .ok_or("guide_target_changed")
    }
    fn snapshot(
        &self,
        i: usize,
        gate: &ActionGate,
        strip: Option<HWND>,
    ) -> ResultOf<(Option<Hit>, Option<Hit>)> {
        let w = self.check(gate)?;
        let mut windows = vec![w.hwnd];
        // Native Win32 menus live in separate popup windows on the owner's UI thread.
        unsafe {
            let tid = GetWindowThreadProcessId(w.hwnd as HWND, null_mut());
            if tid == 0 {
                return Err("guide_target_changed");
            }
            EnumThreadWindows(
                tid,
                Some(menu_window),
                (&mut windows as *mut Vec<isize>) as LPARAM,
            );
        }
        let mut groups = Vec::new();
        for id in windows {
            let owner = desk::get_window_info(Some(id))
                .filter(|v| v.pid == w.pid && allowed(v, gate) && !sensitive(&v.title))
                .ok_or("guide_target_changed")?;
            if !self.live() {
                return Err("guide_cancelled");
            }
            let nodes = uia_html::guide_nodes(id, w.pid, gate).ok_or("uia_not_verified")?;
            // A truncated tree cannot establish uniqueness.
            if nodes.len() >= uia_html::MAX_DESCENDANTS_FETCH {
                return Err("guide_truncated");
            }
            groups.push((id, Area::from(owner.bbox()), nodes))
        }
        if self.check(gate)?.bbox() != w.bbox() {
            return Err("guide_target_changed");
        }
        let find = |label: &str, successor: bool| {
            route::resolve(label, &groups, |h| {
                let (x, y) = h.center();
                desk::get_window_at_point(x, y).is_some_and(|p| {
                    (p.hwnd == h.window && p.pid == w.pid)
                        // A newly opened submenu can lie below our strip. It must pass
                        // the full hit test again after the old strip has gone.
                        || (successor && strip==Some(p.hwnd as HWND))
                })
            })
        };
        let current = find(&self.path[i], false)?;
        let next = if let Some(s) = self.path.get(i + 1) {
            find(s, true)?
        } else {
            None
        };
        Ok((current, next))
    }

    fn assist(&self, i: usize, hit: Hit, expires: Instant) -> ResultOf<()> {
        let gate = self.ks.input_gate();
        let w = self.check(&gate)?;
        if !w.is_foreground
            || !assistable(&self.path[i], hit.kind)
            || desk::is_window_elevated(w.hwnd)
            || desk::is_window_elevated(hit.window)
        {
            return Err("guide_manual_only");
        }
        let lock = self.ks.writer();
        let _lease = lock
            .try_acquire("desktop_click")
            .map_err(|_| "desktop_busy")?;
        let r = hit.frame;
        let args = json!({"hwnd":w.hwnd,"x":r.0,"y":r.1});
        if hitl::current()
            .and_then(|t| t.before("desktop_click", &args))
            .is_some()
            || hitl::native_guard(w.hwnd, &gate).is_some()
        {
            return Err("guide_manual_only");
        }
        let recheck = || {
            let gate = self.ks.input_gate();
            let Ok(now) = self.check(&gate) else {
                return false;
            };
            let dec = gate.evaluate(
                &ActionRequest {
                    channel: "desktop".into(),
                    action: "desktop_click".into(),
                    origin_or_process: now.process_name.clone(),
                    window_title: now.title.clone(),
                    target: self.path[i].clone(),
                    ..Default::default()
                },
                false,
            );
            now.is_foreground
                && now.bbox() == w.bbox()
                && dec.allowed
                && !dec.requires_human_confirm
                && self
                    .snapshot(i, &gate, None)
                    .is_ok_and(|(a, _)| a == Some(hit))
                && self
                    .check(&self.ks.input_gate())
                    .is_ok_and(|w| w.is_foreground)
                && Instant::now() < expires
        };
        let result = desk::checked_click(
            w.hwnd,
            (r.0, r.1, r.2, r.3),
            500.,
            500.,
            "left",
            false,
            &self.ks,
            None,
            Some(&recheck),
        );
        if result["ok"] == true {
            Ok(())
        } else {
            Err("guide_assist_interrupted")
        }
    }
}

fn assistable(label: &str, kind: i32) -> bool {
    let low = route::name(label);
    matches!(kind, 50000 | 50011 | 50019 | 50024 | 50031)
        && !sensitive(label)
        && !sensitive(&low)
        && low != "ok"
        && ![
            "提交",
            "确认",
            "确定",
            "允许",
            "发送",
            "发布",
            "保存",
            "删除",
            "移除",
            "付款",
            "支付",
            "购买",
            "安装",
            "执行",
            "清空",
            "重置",
            "授权",
            "登录",
            "退出",
            "submit",
            "confirm",
            "allow",
            "send",
            "publish",
            "save",
            "delete",
            "remove",
            "pay",
            "buy",
            "install",
            "run",
            "clear",
            "reset",
            "authorize",
            "sign in",
            "exit",
            "overwrite",
            "覆盖",
        ]
        .iter()
        .any(|k| low.contains(k))
}

unsafe extern "system" fn menu_window(h: HWND, data: LPARAM) -> BOOL {
    let list = &mut *(data as *mut Vec<isize>);
    let mut class = [0u16; 32];
    if IsWindowVisible(h) != 0
        && GetClassNameW(h, class.as_mut_ptr(), 32) == 6
        && class[..6].iter().copied().eq("#32768".encode_utf16())
        && !list.contains(&(h as isize))
    {
        list.push(h as isize);
    }
    (list.len() < 13) as BOOL
}

pub(super) fn start(
    args: &Value,
    h: isize,
    gate: &ActionGate,
    ks: &KillSwitch,
    english: bool,
) -> Value {
    let path = match route::plan(args) {
        Ok(v) => v,
        Err(e) => return reject(e),
    };
    let Some(root) = desk::get_window_info(Some(h)) else {
        return reject("window_not_found");
    };
    if h != args["hwnd"].as_i64().unwrap() as isize
        || !allowed(&root, gate)
        || !front(&root)
        || gate.control_mode != "tutor"
    {
        return reject("guide_target_changed");
    }
    let epoch = EPOCH.fetch_add(1, Ordering::AcqRel) + 1;
    let walk = Walk {
        root,
        path,
        english,
        epoch,
        ks: ks.clone(),
    };
    let task = hitl::current();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        if let Some(task) = task {
            hitl::install(task)
        }
        let mut progress = Progress::default();
        let mut receipt = None;
        let outcome = unsafe { walk.run(&mut progress, &mut receipt, &tx) };
        let state = outcome.err().unwrap_or("guide_ended");
        route::report(
            epoch,
            progress.index + 1,
            walk.path.len(),
            state,
            Mode::Tutor,
            false,
            receipt,
        );
        let _ = tx.try_send(reject(state));
    });
    rx.recv_timeout(Duration::from_secs(3)).unwrap_or_else(|_| {
        let _ = EPOCH.compare_exchange(epoch, epoch + 1, Ordering::AcqRel, Ordering::Acquire);
        reject("guide_unavailable")
    })
}

#[derive(Default)]
struct Handoff {
    armed: Option<(Hit, Instant)>,
    pending: Option<(Instant, (i32, i32))>,
}
impl Handoff {
    fn mode(&self) -> Mode {
        if self.armed.is_some() {
            Mode::Copilot
        } else {
            Mode::Tutor
        }
    }
    fn select(&mut self, m: Mode, hit: Hit) {
        self.pending = None;
        self.armed = (m == Mode::Copilot).then(|| (hit, Instant::now()));
    }
    fn valid(&self, hit: Option<Hit>) -> bool {
        self.armed
            .is_some_and(|(h, t)| Some(h) == hit && t.elapsed() < Duration::from_secs(12))
    }
    fn confirm(&mut self, hit: Hit, pt: (i32, i32)) {
        if self.valid(Some(hit)) && self.pending.is_none() {
            self.pending = Some((Instant::now(), pt))
        }
    }
    // Take a one-use permit only after a quiet period. A fresh movement, key
    // press or second click cancels the countdown instead of postponing it.
    fn ready(&mut self, now: Instant, pt: (i32, i32), down: bool, idle_ms: u32) -> Option<Instant> {
        let (since, origin) = self.pending?;
        let elapsed = now.saturating_duration_since(since).as_millis();
        if pt != origin || down || elapsed > 3000 || elapsed > u128::from(idle_ms) + 80 {
            *self = Self::default();
        } else if elapsed >= 1500 && idle_ms >= 1500 {
            *self = Self::default();
            return Some(since + Duration::from_secs(4));
        }
        None
    }
}
impl Walk {
    unsafe fn run(
        &self,
        progress: &mut Progress,
        receipt: &mut Option<&'static str>,
        tx: &std::sync::mpsc::SyncSender<Value>,
    ) -> ResultOf<()> {
        let mut buttons = Buttons::default();
        let mut handoff = Handoff::default();
        let mut view = None;
        let mut last = None;
        let mut old_label = String::new();
        let mut started = false;
        let mut click = Click::default();
        let mut poll = Instant::now();
        let mut timer = poll;
        let mut visible = None;
        let total = self.path.len();
        let h = self.root.hwnd;
        let mut was_down = true;
        let manual: Vec<_> = self.path.iter().map(|s| !assistable(s, 50011)).collect();
        while self.live() {
            if timer.elapsed() > Duration::from_secs(120) {
                return Err("guide_timeout");
            }

            pump(|m| {
                if m.message == WM_PAINT {
                    last = None
                }
            });
            let mut action = buttons.take();
            if action == Some(Action::Close) {
                return Err("guide_cancelled");
            }
            if Instant::now() >= poll {
                let gate = self.ks.input_gate();
                let i = progress.index;
                let (cur, next) = self.snapshot(i, &gate, buttons.hwnd())?;
                if !started && cur.is_none() {
                    return Err("guide_target_missing");
                }
                if progress.observe(cur, next, i + 1 == total) {
                    return Ok(());
                }
                if i != progress.index {
                    view = None;
                    buttons.clear();
                    last = None;
                    visible = None;
                    click = Click::default();
                    was_down = true;
                    handoff = Handoff::default();
                    timer = Instant::now();
                    continue;
                }
                let cur = cur.filter(|_| !progress.clicked);
                if visible != cur {
                    action = None;
                    buttons.clear();
                    click = Click::default();
                    was_down = true
                }
                visible = cur;
                if !handoff.valid(visible) {
                    handoff = Handoff::default()
                }
                poll = Instant::now() + Duration::from_millis(260);
            }
            let state = if visible.is_some() {
                "guiding"
            } else {
                "waiting_for_target"
            };
            let fg = GetForegroundWindow() as isize == h;
            let can_assist = !manual[progress.index]
                && fg
                && visible.is_some_and(|h| matches!(h.kind, 50000 | 50011 | 50019 | 50024 | 50031));
            let request = route::report(
                self.epoch,
                progress.index + 1,
                total,
                state,
                handoff.mode(),
                can_assist,
                *receipt,
            );
            let Some(hit) = visible else {
                if let Some(previous) = progress.shown {
                    let (x, y) = previous.center();
                    let label = if self.english {
                        "Waiting for next step"
                    } else {
                        "等待下一步"
                    };
                    if old_label != label {
                        old_label = label.into();
                        last = None
                    }
                    draw(
                        &mut view,
                        &mut last,
                        h,
                        POINT { x, y },
                        previous.frame,
                        label,
                        &mut buttons,
                        ButtonState::Waiting,
                        self.english,
                    )
                    .ok_or("guide_unavailable")?;
                }
                std::thread::sleep(Duration::from_millis(35));
                continue;
            };
            let down = GetAsyncKeyState(VK_LBUTTON as i32) < 0;
            let pt = pointer()?;
            if !handoff.valid(Some(hit)) || !can_assist {
                handoff = Handoff::default()
            }
            if let Some(mode) = request.filter(|_| can_assist) {
                handoff.select(mode, hit)
            }
            if (down && !was_down) || click.active() {
                if click.sample(
                    down,
                    fg && hit.frame.contains(pt)
                        && desk::get_window_at_point(pt.0, pt.1)
                            .is_some_and(|w| w.hwnd == hit.window),
                ) {
                    progress.clicked = true;
                    handoff = Handoff::default();
                    view = None;
                    buttons.clear();
                    last = None;
                    visible = None;
                    if progress.index + 1 == total {
                        return Ok(());
                    }
                    poll = Instant::now();
                    continue;
                }
            }
            was_down = down;
            if can_assist {
                match action {
                    Some(Action::Assist) if handoff.pending.is_none() && request.is_none() => {
                        handoff.select(Mode::Copilot, hit);
                        handoff.confirm(hit, pt)
                    }
                    Some(Action::Cancel) => handoff = Handoff::default(),
                    _ => {}
                }
                if handoff.pending.is_some() {
                    if let Some(expires) =
                        handoff.ready(Instant::now(), pt, down, desk::idle_clock().1)
                    {
                        buttons.clear();
                        drop(view.take());
                        let result = self.assist(progress.index, hit, expires);
                        *receipt = Some(match result {
                            Ok(()) => "dispatched",
                            Err("guide_assist_interrupted") => "failed",
                            Err(_) => "not_executed",
                        });
                        result?;
                        progress.clicked = true;
                        if progress.index + 1 == total {
                            return Ok(());
                        }
                        last = None;
                        visible = None;
                        handoff = Handoff::default();
                        poll = Instant::now();
                        continue;
                    }
                }
            }
            let state = if !can_assist {
                ButtonState::Manual
            } else if handoff.pending.is_some() {
                ButtonState::Pending
            } else if handoff.mode() == Mode::Copilot {
                ButtonState::Confirm
            } else {
                ButtonState::Offer
            };
            let mut label_text = self.path[progress.index].clone();
            if label_text.chars().count() > 11 {
                label_text = label_text.chars().take(10).chain(['…']).collect()
            }
            let label = format!("{}/{}  {}", progress.index + 1, total, label_text);
            if label != old_label {
                last = None;
                old_label = label
            }
            let (x, y) = hit.center();
            draw(
                &mut view,
                &mut last,
                hit.window,
                POINT { x, y },
                hit.frame,
                &old_label,
                &mut buttons,
                state,
                self.english,
            )
            .ok_or("guide_unavailable")?;
            if !started {
                started = true;
                tx.send(json!({"ok":true,"status":"tutor_guided","execution_status":"not_executed","source":"uia_path",
                    "step":1,"total":total,"local_shortcuts":false,"mouse_assist":can_assist,"waiting_for_user":true,
                    "guided_px":[x,y],"target_px":[hit.frame.0,hit.frame.1,hit.frame.2,hit.frame.3]})).map_err(|_|"guide_cancelled")?;
            }
            std::thread::sleep(Duration::from_millis(18));
        }
        Err("guide_cancelled")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Exercise the production resolver, state machine and GDI renderer on a
    // private desktop. No input, foreground request or test bypass in the EXE.
    #[test]
    fn three_frames_on_private_desktop() {
        #[link(name = "user32")]
        extern "system" {
            fn CreateDesktopW(
                name: *const u16,
                device: *const u16,
                mode: *const std::ffi::c_void,
                flags: u32,
                access: u32,
                sa: *const std::ffi::c_void,
            ) -> HANDLE;
            fn SetThreadDesktop(d: HANDLE) -> BOOL;
            fn CloseDesktop(d: HANDLE) -> BOOL;
        }
        unsafe {
            let name: Vec<_> = format!(
                "BobPilotGuideTest-{}-{}",
                std::process::id(),
                desk::idle_clock().0
            )
            .encode_utf16()
            .chain([0])
            .collect();
            let d = CreateDesktopW(
                name.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                0x1ff,
                std::ptr::null(),
            );
            assert!(!d.is_null());
            let id = d as usize;
            let result = std::thread::spawn(move || {
                assert_ne!(SetThreadDesktop(id as HANDLE), 0);
                let labels = ["View", "Panels", "Layers"];
                let mut g = Progress::default();
                let mut view = None;
                let mut last = None;
                let mut frames = Vec::new();
                let mut buttons = Buttons::default();
                let win = GetDesktopWindow();
                let before = GetForegroundWindow();
                for level in 0..3 {
                    let nodes = labels[..=level]
                        .iter()
                        .enumerate()
                        .map(|(j, s)| {
                            let (x, y) = (100 + j as i32 * 115, 110 + j as i32 * 90);
                            uia_html::RawUiaNode {
                                control_type_id: 50011,
                                name: s.to_string(),
                                rect: (x, y, x + 104, y + 35),
                                is_offscreen: false,
                                is_password: false,
                            }
                        })
                        .collect();
                    let groups = vec![(win as isize, screen(), nodes)];
                    let lookup = |j: usize| {
                        route::resolve(labels[j], &groups, |_| true)
                            .unwrap()
                            .unwrap()
                    };
                    if level > 0 {
                        for _ in 0..2 {
                            g.observe(Some(lookup(level - 1)), Some(lookup(level)), false);
                        }
                    }
                    assert_eq!(g.index, level);
                    let hit = lookup(level);
                    g.observe(Some(hit), None, level == 2);
                    let (x, y) = hit.center();
                    draw(
                        &mut view,
                        &mut last,
                        hit.window,
                        POINT { x, y },
                        hit.frame,
                        labels[level],
                        &mut buttons,
                        ButtonState::Offer,
                        true,
                    )
                    .unwrap();
                    let mut bounds = std::mem::zeroed();
                    assert_ne!(GetWindowRect(view.as_ref().unwrap().0, &mut bounds), 0);
                    let strip = buttons.hwnd().unwrap();
                    let mut bar = std::mem::zeroed();
                    assert_ne!(GetWindowRect(strip, &mut bar), 0);
                    let bar = from_rect(bar);
                    assert_eq!(bar.clip(hit.frame), None);
                    let style = GetWindowLongW(strip, GWL_EXSTYLE) as u32;
                    assert_eq!(style & WS_EX_TRANSPARENT, 0);
                    assert_ne!(style & WS_EX_NOACTIVATE, 0);
                    assert_eq!(
                        SendMessageW(strip, WM_MOUSEACTIVATE, 0, 0),
                        MA_NOACTIVATE as isize
                    );
                    // Synthetic window messages on this private desktop cannot grant consent.
                    for message in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                        SendMessageW(strip, message, 0, 0x00050005);
                    }
                    assert!(buttons.take().is_none());
                    assert_eq!(GetForegroundWindow(), before);
                    let r = from_rect(bounds);
                    assert!(r.contains(hit.center()));
                    assert!(!frames.contains(&r));
                    frames.push(r);
                }
                assert_eq!(frames.len(), 3);
            })
            .join();
            CloseDesktop(d);
            result.unwrap();
        }
    }

    #[test]
    fn mouse_countdown_cancels_or_dispatches_once() {
        let start = Instant::now();
        let pt = (100, 100);
        let hit = Hit {
            window: 1,
            kind: 50011,
            frame: Area(2, 5, 40, 42),
        };
        let armed = || Handoff {
            armed: Some((hit, start)),
            pending: Some((start, pt)),
        };
        for (p, down, idle) in [((101, 100), false, 1000), (pt, true, 1000), (pt, false, 10)] {
            let mut a = armed();
            assert!(a
                .ready(start + Duration::from_secs(1), p, down, idle)
                .is_none());
            assert_eq!(a.mode(), Mode::Tutor);
            assert!(a.pending.is_none());
        }
        let mut a = armed();
        assert!(a
            .ready(start + Duration::from_millis(1499), pt, false, 1500)
            .is_none());
        let after = start + Duration::from_millis(1500);
        assert!(a.ready(after, pt, false, 1500).is_some());
        assert!(a.ready(after, pt, false, 1500).is_none());
        assert_eq!(a.mode(), Mode::Tutor);
    }

    #[test]
    fn handoff_is_one_step_only() {
        let hit = Hit {
            kind: 50011,
            window: 9,
            frame: Area(1, 2, 90, 80),
        };
        let other = Hit { window: 10, ..hit };
        let mut a = Handoff::default();
        a.confirm(hit, (20, 10));
        assert!(a.pending.is_none());
        a.select(Mode::Copilot, hit);
        a.confirm(other, (20, 10));
        assert!(a.pending.is_none());
        a.confirm(hit, (20, 10));
        assert!(a.pending.is_some());
        a.select(Mode::Tutor, hit);
        assert!(a.pending.is_none() && !a.valid(Some(hit)));
        assert!(assistable("View", 50011));
        assert!(!assistable("Delete", 50011));
        assert!(!assistable("D&elete", 50011));
        assert!(!assistable("支付", 50000));
        assert!(!assistable("View", 50004));
    }
}
