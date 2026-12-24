//! P27. The connector vouches for platform identities. No arbitrary text goes to the agent.
mod cng;
mod desktop;
use base64::{engine::general_purpose::STANDARD, Engine};
pub(crate) use desktop::{active, close, expire, toggle};
pub(crate) use desktop::{cli, receive};
use serde::Deserialize;
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

const LIMIT: usize = 4096;
const LIFETIME: u64 = 3600;
const DOMAIN: &[u8] = b"BobPilot.IM.v1\n";
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Command {
    Status,
    Remind,
    PauseWatch,
}
impl Command {
    pub(super) fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Status, true) => "Local watch status",
            (Self::Status, false) => "本机待命状态",
            (Self::Remind, true) => "Local reminder",
            (Self::Remind, false) => "本机提醒",
            (Self::PauseWatch, true) => "Pause all watches",
            (Self::PauseWatch, false) => "暂停所有观察",
        }
    }
}
pub(super) fn hint(s: &str) -> Option<Command> {
    if s.trim().contains(['\r', '\n']) {
        return None;
    }
    // Windows OCR can insert spaces inside English words or between Chinese
    // characters. This normalization is for the untrusted preview only.
    let compact = s.trim().replace([' ', '\t', '　'], "").to_ascii_uppercase();
    match compact.as_str() {
        "BOBSTATUS" | "BOB状态" => Some(Command::Status),
        "BOBREMIND" | "BOB提醒" => Some(Command::Remind),
        "BOBPAUSE" | "BOB暂停" => Some(Command::PauseWatch),
        _ => None,
    }
}
#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Route {
    provider: String,
    tenant: String,
    account: String,
    chat: String,
    sender: String,
}
fn valid_id(s: &str) -> bool {
    (1..=96).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:@".contains(&b))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    version: u8,
    route: Route,
    allow: Vec<Command>,
    public_key: String,
}
impl Profile {
    fn parse(data: &[u8]) -> Option<(Self, cng::PublicKey, String)> {
        let p: Self = serde_json::from_slice(data).ok()?;
        let r = &p.route;
        if p.version != 1
            || ![&r.provider, &r.tenant, &r.account, &r.chat, &r.sender]
                .iter()
                .all(|s| valid_id(s))
            || p.allow.is_empty()
            || p.allow.len() > 3
            || p.allow
                .iter()
                .enumerate()
                .any(|(i, c)| p.allow[..i].contains(c))
        {
            return None;
        }
        let key = STANDARD.decode(&p.public_key).ok()?;
        let fp = cng::hex(&cng::digest(&key)?);
        Some((p, cng::PublicKey::import(&key)?, fp))
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    body: String,
    signature: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    version: u8,
    route: Route,
    session: String,
    event_id: String,
    issued_at: u64,
    kind: String,
    command: Command,
}
#[derive(Default)]
struct History {
    ids: HashSet<String>,
    last: Option<Instant>,
}
impl History {
    fn accept(
        &mut self,
        profile: &Profile,
        session: &str,
        started: u64,
        now: u64,
        e: Event,
    ) -> Result<Command, Code> {
        if e.version != 1
            || e.route != profile.route
            || e.session != session
            || e.kind != "direct_text"
            || !valid_id(&e.event_id)
        {
            return Err(Code::Origin);
        }
        if !(started..=now).contains(&e.issued_at) || now - e.issued_at > 60 {
            return Err(Code::Stale);
        }
        if !profile.allow.contains(&e.command) {
            return Err(Code::Scope);
        }
        if self.ids.contains(&e.event_id) {
            return Err(Code::Replay);
        }
        if self.ids.len() >= 512
            || self
                .last
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return Err(Code::Rate);
        }
        self.ids.insert(e.event_id);
        self.last = Some(Instant::now());
        Ok(e.command)
    }
}
#[repr(usize)]
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Code {
    Off = 1,
    Invalid,
    Signature,
    Origin,
    Stale,
    Scope,
    Replay,
    Rate,
    Blocked,
    Empty,
    Queued,
    Paused,
    Busy,
    Unknown,
    Status = 100,
}
impl Code {
    fn receipt(value: usize) -> serde_json::Value {
        use Code::*;
        let status = match value {
            1 => "inactive",
            2 => "invalid_envelope",
            3 => "unverified_signature",
            4 => "wrong_origin_or_kind",
            5 => "stale_or_future",
            6 => "outside_scope",
            7 => "duplicate",
            8 => "rate_limited",
            9 => "blocked",
            10 => "no_active_watch",
            11 => "reminder_queued",
            12 => "pause_requested",
            13 => "busy",
            100..=104 => "watch_count",
            _ => "delivery_unknown",
        };
        let mut r = serde_json::json!({"ok":matches!(value,11|12|100..=104),"status":status,
            "execution_status":match value {11|12=>"dispatched",100..=104=>"confirmed",1..=10|13=>"not_executed",_=>"failed"}});
        if (100..=104).contains(&value) {
            r["watch_count"] = (value - Status as usize).into()
        }
        r
    }
}
fn authenticate(data: &[u8], key: &cng::PublicKey) -> Result<Event, Code> {
    if data.len() > LIMIT {
        return Err(Code::Invalid);
    }
    let env: Envelope = serde_json::from_slice(data).map_err(|_| Code::Invalid)?;
    let bytes = STANDARD.decode(env.body).map_err(|_| Code::Invalid)?;
    let sig = STANDARD.decode(env.signature).map_err(|_| Code::Invalid)?;
    if !key.verifies(&[DOMAIN, bytes.as_slice()].concat(), &sig) {
        return Err(Code::Signature);
    }
    serde_json::from_slice(&bytes).map_err(|_| Code::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn route() -> Route {
        Route {
            provider: "fixture".into(),
            tenant: "t".into(),
            account: "a".into(),
            chat: "c".into(),
            sender: "s".into(),
        }
    }
    fn event() -> Event {
        Event {
            version: 1,
            route: route(),
            session: "one".into(),
            event_id: "id".into(),
            issued_at: 100,
            kind: "direct_text".into(),
            command: Command::Status,
        }
    }
    fn profile() -> Profile {
        Profile {
            version: 1,
            route: route(),
            public_key: String::new(),
            allow: vec![Command::Status],
        }
    }
    #[test]
    fn untrusted_screen_never_parses_freeform() {
        for text in [
            "> BOB STATUS",
            "转发 BOB 提醒",
            "BOB PAUSE\nBOB STATUS",
            "BOB STATUS; open",
            "BOB",
            "BOB STATUS extra",
        ] {
            assert!(hint(text).is_none())
        }
        assert_eq!(hint("bob status"), Some(Command::Status));
        assert_eq!(hint("BOB STATU S"), Some(Command::Status));
        assert_eq!(hint("BOB 暂 停"), Some(Command::PauseWatch));
    }
    #[test]
    fn checks_every_route_dimension() {
        let p = profile();
        for i in 0..7 {
            let mut e = event();
            let r = &mut e.route;
            [
                &mut r.provider,
                &mut r.tenant,
                &mut r.account,
                &mut r.chat,
                &mut r.sender,
                &mut e.session,
                &mut e.kind,
            ][i]
                .push('x');
            assert_eq!(
                History::default().accept(&p, "one", 90, 110, e),
                Err(Code::Origin)
            );
        }
    }
    #[test]
    fn replay_freshness_limits_and_scope() {
        let p = profile();
        let mut h = History::default();
        for t in [99, 101, 162] {
            assert_eq!(
                h.accept(&p, "one", if t == 101 { 101 } else { 90 }, t, event()),
                Err(Code::Stale)
            )
        }
        let mut e = event();
        e.command = Command::PauseWatch;
        assert_eq!(h.accept(&p, "one", 90, 120, e), Err(Code::Scope));
        assert_eq!(h.accept(&p, "one", 90, 120, event()), Ok(Command::Status));
        assert_eq!(h.accept(&p, "one", 90, 120, event()), Err(Code::Replay));
        let mut e = event();
        e.event_id = "two".into();
        assert_eq!(h.accept(&p, "one", 90, 120, e), Err(Code::Rate));
    }
    #[test]
    fn strict_event_schema() {
        assert!(!valid_id("*"));
        assert!(!valid_id("name\n"));
        assert!(!valid_id(""));
        assert!(
            serde_json::from_str::<Envelope>(r#"{"body":"x","body":"y","signature":"z"}"#).is_err()
        );
        assert!(serde_json::from_str::<Command>(r#""execute""#).is_err());
        assert_eq!(Code::receipt(7)["execution_status"], "not_executed");
        assert_eq!(Code::receipt(104)["watch_count"], 4);
    }
}
