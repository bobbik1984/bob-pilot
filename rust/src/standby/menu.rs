use super::*;
use std::collections::VecDeque;
use windows_sys::Win32::Foundation::POINT;

struct Job {
    id: u32,
    mode: Mode,
    c: Arc<Control>,
}
static JOBS: Mutex<Vec<Job>> = Mutex::new(vec![]);
static NEXT: AtomicU32 = AtomicU32::new(1);
static NOTICES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static SELECTING: AtomicBool = AtomicBool::new(false);
pub(crate) fn active() -> bool {
    im::active() || JOBS.lock().is_ok_and(|j| !j.is_empty())
}
pub(crate) fn pop() -> Option<String> {
    NOTICES.lock().ok()?.pop_front()
}
pub(super) fn notify(text: String) {
    if let Ok(mut q) = NOTICES.lock() {
        if q.len() >= 8 {
            q.pop_front();
        }
        q.push_back(text);
    }
}
pub(super) fn watch_count() -> usize {
    JOBS.lock().map(|j| j.len()).unwrap_or(0)
}
pub(super) fn pause_watches() -> bool {
    let Ok(jobs) = JOBS.lock() else { return false };
    for j in jobs.iter() {
        j.c.paused.store(true, Ordering::Release)
    }
    !jobs.is_empty()
}
static CANCEL_REVIEW: AtomicBool = AtomicBool::new(false);
fn inspect_once(en: bool, ks: KillSwitch) {
    if ks.is_triggered() || SELECTING.swap(true, Ordering::AcqRel) {
        return;
    }
    CANCEL_REVIEW.store(false, Ordering::Release);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(160));
        let result = (|| {
            let (point, area) = crate::guidance::pick(true, &CANCEL_REVIEW, &ks)?;
            if ks.is_triggered() || CANCEL_REVIEW.load(Ordering::Acquire) || !interactive() {
                return Err("cancelled");
            }
            let area = area.ok_or("invalid_region")?;
            let frozen = crate::guidance::freeze(point, Some(area), &ks.input_gate())?;
            let text = crate::guidance::im_text(frozen, &ks.input_gate())?;
            if text.trim().is_empty() {
                return Err("no_text");
            }
            im::hint(&text).ok_or("unknown")
        })();
        if !ks.is_triggered() && !CANCEL_REVIEW.load(Ordering::Acquire) && interactive() {
            let tr = |zh: &str, eng: &str| if en { eng.to_owned() } else { zh.to_owned() };
            let msg = match result {
                Ok(c) if en => format!(
                    "Possible request · {}. Sender unverified. No action taken.",
                    c.label(en)
                ),
                Ok(c) => format!("可能的请求 · {}。无法核验发送者，未执行。", c.label(en)),
                Err("cancelled") => {
                    SELECTING.store(false, Ordering::Release);
                    return;
                }
                Err("no_text") => tr(
                    "未看清文字，请重新框选。未执行。",
                    "No text. Select the line again. No action taken.",
                ),
                Err("unknown") => tr(
                    "请只框一条请求，例如 BOB STATUS。未执行。",
                    "Select only one request, such as BOB STATUS. No action taken.",
                ),
                Err("uia_not_verified") => tr(
                    "无法核验控件隐私，已停止识别。",
                    "Cannot verify control privacy. Preview stopped.",
                ),
                Err("private_region" | "private_window" | "region_not_verified") => tr(
                    "选区受保护或无法核验，已停止识别。",
                    "Protected or unverifiable selection. Preview stopped.",
                ),
                Err(_) => tr(
                    "请确认选区完整可见后重新框选。未执行。",
                    "Select an unobscured region again. No action taken.",
                ),
            };
            notify(msg)
        }
        SELECTING.store(false, Ordering::Release)
    });
}
pub(crate) fn stop() {
    CANCEL_REVIEW.store(true, Ordering::Release);
    im::close();
    if let Ok(mut jobs) = JOBS.lock() {
        for job in jobs.drain(..) {
            job.c.stop.store(true, Ordering::Release)
        }
    }
    if let Ok(mut q) = NOTICES.lock() {
        q.clear()
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn label(en: bool, event: &str) -> &'static str {
    let (zh, english) = match event {
        "ready" => ("已待命 · 仅本机核查", "Watching locally"),
        "paused" => ("已暂停", "Paused"),
        "resumed" => ("已重新校准", "Recalibrated"),
        "expired" => ("已到期", "Expired"),
        "closed" => (
            "对象已关闭或移除，结束待命",
            "Closed or removed. Watch ended.",
        ),
        "changed" => ("检测到变化，请查看", "Change detected. Check the target."),
        "hidden" => (
            "暂不可见或无法核实，等待恢复",
            "Waiting for a readable target",
        ),
        "invalid" => ("目标已变化，停止待命", "Target changed. Watch stopped."),
        _ => (
            "未启动，请选取可见的小范围，避开受限应用",
            "Select a smaller visible area in a permitted app.",
        ),
    };
    if en {
        english
    } else {
        zh
    }
}
fn launch(mode: Mode, en: bool, ks: KillSwitch, path: Option<PathBuf>) {
    if ks.is_triggered() || SELECTING.swap(true, Ordering::AcqRel) {
        return;
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let c = Arc::new(Control::default());
    let Ok(mut jobs) = JOBS.lock() else {
        SELECTING.store(false, Ordering::Release);
        return;
    };
    if jobs.len() >= 4 {
        SELECTING.store(false, Ordering::Release);
        return;
    }
    jobs.push(Job {
        id,
        mode,
        c: c.clone(),
    });
    drop(jobs);
    std::thread::spawn(move || {
        let target = if let Some(path) = path {
            Some(Target {
                mode,
                source: Source::Path(path),
            })
        } else {
            std::thread::sleep(Duration::from_millis(160));
            crate::guidance::pick(mode != Mode::Window, &c.stop, &ks)
                .ok()
                .and_then(|(p, area)| {
                    let w = desk::get_window_at_point(p.0, p.1)?;
                    Target::bind(mode, w, area, &ks.input_gate())
                })
        };
        SELECTING.store(false, Ordering::Release);
        let send = |event: &'static str| {
            if !c.stop.load(Ordering::Acquire) && !ks.is_triggered() {
                notify(format!("#{} {} · {}", id, mode.name(en), label(en, event)))
            }
        };
        if let Some(t) = target {
            watch(send, t, &ks, &c, Duration::from_secs(8 * 3600))
        } else {
            send("failed")
        }
        if let Ok(mut jobs) = JOBS.lock() {
            jobs.retain(|j| j.id != id)
        }
    });
}
unsafe fn file(owner: HWND, folder: bool, en: bool) -> Option<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut p = [0u16; 4096];
    let title = wide(match (folder, en) {
        (true, true) => "Pick a file inside the folder to watch",
        (true, false) => "选取目录中的一个文件以关注该目录",
        (_, true) => "Select a local file to watch",
        _ => "选择要关注的本地文件",
    });
    let mut o: OPENFILENAMEW = std::mem::zeroed();
    o.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    o.hwndOwner = owner;
    o.lpstrFile = p.as_mut_ptr();
    o.nMaxFile = p.len() as u32;
    o.lpstrTitle = title.as_ptr();
    o.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT | OFN_PATHMUSTEXIST;
    if GetOpenFileNameW(&mut o) == 0 {
        return None;
    }
    let s = String::from_utf16(&p[..p.iter().position(|v| *v == 0)?]).ok()?;
    if s.starts_with('\\') || s.to_lowercase().contains(".env") {
        return None;
    }
    let mut path = PathBuf::from(s);
    if folder {
        path.pop();
    }
    Some(path)
}
pub unsafe fn menu(
    owner: HWND,
    en: bool,
    ks: KillSwitch,
    number: Option<i32>,
    root: &std::path::Path,
) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let item = |id: usize, label: &str, disable: bool| {
        AppendMenuW(
            menu,
            if disable { MF_GRAYED } else { MF_STRING },
            id,
            wide(label).as_ptr(),
        );
    };
    let tr = |zh: &'static str, eng: &'static str| if en { eng } else { zh };
    let Ok(jobs) = JOBS.lock() else {
        DestroyMenu(menu);
        return;
    };
    let disabled = jobs.len() >= 4 || ks.is_triggered() || SELECTING.load(Ordering::Acquire);
    item(
        0,
        tr(
            "本机待命 · 8 小时 · 无模型调用",
            "Local only · 8 h · no model calls",
        ),
        true,
    );
    item(1, tr("框选变化区域", "Watch a region"), disabled);
    item(
        2,
        tr("框选任务栏图标或角标", "Watch an icon or badge"),
        disabled,
    );
    item(
        3,
        tr("框选由其他颜色转绿的区域", "Watch for green"),
        disabled,
    );
    let n = number.unwrap_or(100);
    item(
        4,
        &format!("{} > {n}  (OCR)", tr("框选数值", "Watch number")),
        disabled,
    );
    item(
        5,
        tr(
            "点选窗口 · 标题、弹窗或关闭",
            "Pick window · title, dialog or close",
        ),
        disabled,
    );
    item(6, tr("选择本地文件 · 更新", "Local file update"), disabled);
    item(
        7,
        tr(
            "选择目录内文件 · 目录变化",
            "Folder change · pick a file inside",
        ),
        disabled,
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    let mut ids = vec![];
    let paused = !jobs.is_empty() && jobs.iter().all(|j| j.c.paused.load(Ordering::Acquire));
    for j in jobs.iter() {
        ids.push(j.id);
        item(
            10 + ids.len(),
            &format!(
                "{} #{} · {} · {} {}",
                tr("移除", "Remove"),
                j.id,
                j.mode.name(en),
                j.c.hits.load(Ordering::Relaxed),
                tr("次", "alerts")
            ),
            false,
        );
    }
    item(
        8,
        if paused {
            tr("恢复待命", "Resume")
        } else {
            tr("暂停待命", "Pause")
        },
        jobs.is_empty(),
    );
    item(
        9,
        tr("停止全部待命", "Stop all"),
        jobs.is_empty() && !im::active() && !SELECTING.load(Ordering::Acquire),
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    item(
        20,
        tr("框选 IM 请求 · 只识别", "Select IM request · preview only"),
        ks.is_triggered() || SELECTING.load(Ordering::Acquire),
    );
    item(
        21,
        if im::active() {
            tr("关闭可信 IM 接收", "Disable trusted IM")
        } else {
            tr("开启可信 IM 接收…", "Enable trusted IM…")
        },
        ks.is_triggered() && !im::active(),
    );
    drop(jobs);
    let mut p = POINT { x: 0, y: 0 };
    GetCursorPos(&mut p);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
        p.x,
        p.y,
        0,
        owner,
        std::ptr::null(),
    );
    DestroyMenu(menu);
    match cmd {
        20 => inspect_once(en, ks),
        21 => im::toggle(owner, en, root, ks),
        1..=5 => launch(
            [
                Mode::Change,
                Mode::Icon,
                Mode::Green,
                Mode::Number(n),
                Mode::Window,
            ][cmd as usize - 1],
            en,
            ks,
            None,
        ),
        6 | 7 => {
            if let Some(p) = file(owner, cmd == 7, en) {
                launch(
                    if cmd == 7 { Mode::Folder } else { Mode::File },
                    en,
                    ks,
                    Some(p),
                )
            }
        }
        8 => {
            if !paused {
                im::close()
            }
            if let Ok(jobs) = JOBS.lock() {
                for j in jobs.iter() {
                    j.c.paused.store(!paused, Ordering::Release)
                }
                notify(label(en, if paused { "resumed" } else { "paused" }).into())
            }
        }
        9 => {
            stop();
            notify(tr("已停止全部待命", "All watches stopped").into())
        }
        11..=14 => {
            if let Some(id) = ids.get((cmd - 11) as usize) {
                if let Ok(mut jobs) = JOBS.lock() {
                    jobs.retain(|j| {
                        if j.id == *id {
                            j.c.stop.store(true, Ordering::Release);
                            false
                        } else {
                            true
                        }
                    })
                }
            }
        }
        _ => {}
    }
}
