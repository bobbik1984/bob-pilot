use super::*;
use crate::{
    safety::KillSwitch,
    standby::{interactive, menu},
    state,
};
use std::{
    cell::RefCell,
    io::Read,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::HWND, System::DataExchange::COPYDATASTRUCT, UI::WindowsAndMessaging::*,
};

const CONTACT: &str = "im-session.json";
const TAG: usize = 0x42504931;
struct Session {
    profile: Profile,
    key: cng::PublicKey,
    id: String,
    started: u64,
    since: Instant,
    history: History,
    root: PathBuf,
    ks: KillSwitch,
    en: bool,
    profile_hash: [u8; 32],
}
thread_local! {static LIVE:RefCell<Option<Session>>=const{RefCell::new(None)};}
fn now() -> u64 {
    state::now_unix_secs() as u64
}
pub(crate) fn active() -> bool {
    LIVE.with(|s| s.try_borrow().is_ok_and(|v| v.is_some()))
}
pub(crate) fn close() {
    LIVE.with(|s| {
        if let Ok(mut current) = s.try_borrow_mut() {
            if let Some(live) = current.take() {
                let _ = std::fs::remove_file(live.root.join(CONTACT));
            }
        }
    })
}
fn read_file(p: &Path) -> Option<Vec<u8>> {
    let m = std::fs::symlink_metadata(p).ok()?;
    if !m.is_file() || m.len() > LIMIT as u64 || !crate::standby::local(p) {
        return None;
    }
    let mut data = vec![];
    std::fs::File::open(p)
        .ok()?
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() <= LIMIT).then_some(data)
}
impl Session {
    fn allowed(&self) -> bool {
        self.since.elapsed().as_secs() < LIFETIME
            && (self.started..self.started + LIFETIME).contains(&now())
            && !self.ks.is_triggered()
            && interactive()
            && read_file(&self.root.join("im-trust.json")).and_then(|d| cng::digest(&d))
                == Some(self.profile_hash)
    }
    fn dispatch(&mut self, data: &[u8]) -> Result<usize, Code> {
        if !self.allowed() {
            return Err(Code::Blocked);
        }
        let event = authenticate(data, &self.key)?;
        let command = self
            .history
            .accept(&self.profile, &self.id, self.started, now(), event)?;
        if !self.allowed() {
            return Err(Code::Blocked);
        }
        let msg = |zh: &str, en: &str| {
            menu::notify(if self.en {
                en.to_owned()
            } else {
                zh.to_owned()
            })
        };
        match command {
            Command::Status => {
                let count = menu::watch_count();
                msg(
                    &format!("IM · 本机有 {count} 个观察任务（含暂停）"),
                    &format!("IM · {count} watches including paused"),
                );
                Ok(Code::Status as usize + count)
            }
            Command::Remind => {
                msg(
                    "IM · 已核验来源，请查看指定会话",
                    "IM · Verified reminder. Check the paired chat.",
                );
                Ok(Code::Queued as usize)
            }
            Command::PauseWatch => {
                if !menu::pause_watches() {
                    return Err(Code::Empty);
                }
                msg(
                    "IM · 已请求暂停观察，请在本机恢复",
                    "IM · Pause requested. Resume watches locally.",
                );
                Ok(Code::Paused as usize)
            }
        }
    }
}
pub(crate) fn expire() {
    let expired = LIVE.with(|s| {
        s.try_borrow()
            .is_ok_and(|v| v.as_ref().is_some_and(|l| !l.allowed()))
    });
    if expired {
        close()
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub(crate) unsafe fn toggle(owner: HWND, en: bool, root: &Path, ks: KillSwitch) {
    let tr = |zh: &'static str, eng: &'static str| if en { eng } else { zh };
    if active() {
        close();
        menu::notify(tr("IM 接收已关闭", "IM receiver off").into());
        return;
    }
    let result = (|| {
        let data = read_file(&root.join("im-trust.json"))?;
        let (profile, key, fp) = Profile::parse(&data)?;
        let profile_hash = cng::digest(&data)?;
        let r = &profile.route;
        let permissions = profile
            .allow
            .iter()
            .map(|c| c.label(en))
            .collect::<Vec<_>>()
            .join(" / ");
        let title = tr("启用可信 IM 接收？", "Enable trusted IM?");
        let header = tr(
            "请从独立渠道核对组织公钥指纹与下列 ID。授权一小时，锁屏或退出即关闭。",
            "Check the fingerprint and IDs independently. One hour, until lock or exit.",
        );
        let fields = if en {
            ["Provider", "Tenant", "Account", "Chat", "Sender", "Allowed"]
        } else {
            ["平台", "组织", "本机账号", "会话", "发送者", "权限"]
        };
        let mut body = format!("{header}\n\nSHA-256\n{fp}\n");
        for (field, value) in fields.iter().zip([
            &r.provider,
            &r.tenant,
            &r.account,
            &r.chat,
            &r.sender,
            &permissions,
        ]) {
            body.push_str(&format!("\n{field}   {value}"));
        }
        if MessageBoxW(
            owner,
            wide(&body).as_ptr(),
            wide(title).as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
        ) != IDYES
        {
            return Some(());
        }
        let id = cng::random_id()?;
        let started = now();
        let live = Session {
            profile,
            key,
            id,
            started,
            since: Instant::now(),
            history: History::default(),
            root: root.into(),
            ks,
            en,
            profile_hash,
        };
        if !live.allowed() {
            return None;
        }
        let metadata = serde_json::json!({"hwnd":owner as isize,"pid":std::process::id(),"session":live.id,"expires":started+LIFETIME});
        state::atomic_write_json(&root.join(CONTACT), &metadata).ok()?;
        LIVE.with(|s| *s.borrow_mut() = Some(live));
        menu::notify(
            tr(
                "IM · 接收已开启，最长一小时",
                "IM · Receiver active for up to one hour",
            )
            .into(),
        );
        Some(())
    })();
    if result.is_none() {
        MessageBoxW(
            owner,
            wide(tr(
                "未开启。请检查本机 im-trust.json 与急停状态。接入说明见 bob-pilot.exe im guide。",
                "Inactive. Check im-trust.json and emergency stop. See bob-pilot.exe im guide.",
            ))
            .as_ptr(),
            wide("BobPilot IM").as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

// Only process the OS-marshalled WM_COPYDATA buffer synchronously, on the HUD thread.
pub(crate) unsafe fn receive(param: isize) -> isize {
    if !active() {
        return Code::Off as isize;
    }
    if param == 0 || InSendMessageEx(std::ptr::null()) & ISMEX_SEND == 0 {
        return Code::Invalid as isize;
    }
    let packet = &*(param as *const COPYDATASTRUCT);
    if packet.dwData != TAG
        || packet.cbData == 0
        || packet.cbData as usize > LIMIT
        || packet.lpData.is_null()
    {
        return Code::Invalid as isize;
    }
    let data = std::slice::from_raw_parts(packet.lpData.cast::<u8>(), packet.cbData as usize);
    let result = LIVE.with(|s| {
        let mut current = s.try_borrow_mut().map_err(|_| Code::Busy)?;
        let live = current.as_mut().ok_or(Code::Off)?;
        live.dispatch(data)
    });
    if result == Err(Code::Blocked) {
        close()
    }
    result.unwrap_or_else(|c| c as usize) as isize
}

#[derive(Deserialize)]
struct Contact {
    hwnd: isize,
    pid: u32,
    session: String,
    expires: u64,
}
fn contact(root: &Path) -> Option<Contact> {
    let c: Contact = serde_json::from_slice(&read_file(&root.join(CONTACT))?).ok()?;
    if c.expires <= now()
        || c.session.len() != 32
        || !c.session.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let mut pid = 0;
    let mut class = [0; 64];
    let n = unsafe {
        GetWindowThreadProcessId(c.hwnd as HWND, &mut pid);
        GetClassNameW(c.hwnd as HWND, class.as_mut_ptr(), 64)
    };
    if pid == 0
        || pid != c.pid
        || String::from_utf16_lossy(&class[..n.max(0) as usize]) != "BobPilotOrbHudRs"
    {
        return None;
    }
    let (image, _) = crate::win32_desktop::query_process_path(pid);
    (Path::new(&image).canonicalize().ok()? == std::env::current_exe().ok()?.canonicalize().ok()?)
        .then_some(c)
}
fn submit(c: &Contact) -> usize {
    let mut data = vec![];
    if std::io::stdin()
        .lock()
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut data)
        .is_err()
        || data.is_empty()
        || data.len() > LIMIT
    {
        return Code::Invalid as usize;
    }
    let packet = COPYDATASTRUCT {
        dwData: TAG,
        cbData: data.len() as u32,
        lpData: data.as_mut_ptr().cast(),
    };
    let mut code = 0;
    if unsafe {
        SendMessageTimeoutW(
            c.hwnd as HWND,
            WM_COPYDATA,
            0,
            &packet as *const _ as isize,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            1800,
            &mut code,
        )
    } == 0
    {
        return Code::Unknown as usize;
    }
    code
}
pub(crate) fn cli(root: &Path, args: &[String]) -> Result<(), String> {
    let cmd = match args {
        [s] => s.as_str(),
        [] => "guide",
        _ => "",
    };
    if cmd == "guide" {
        println!("{}", include_str!("../../agent/im.md"));
        return Ok(());
    }
    if !matches!(cmd, "session" | "submit") {
        return Err("im guide | session | submit".into());
    }
    let result = match contact(root) {
        Some(c) if cmd == "session" => {
            serde_json::json!({"ok":true,"session":c.session,"expires":c.expires})
        }
        Some(c) => Code::receipt(submit(&c)),
        None => Code::receipt(Code::Off as usize),
    };
    println!("{result}");
    if result["ok"] != true {
        std::process::exit(2)
    }
    Ok(())
}
