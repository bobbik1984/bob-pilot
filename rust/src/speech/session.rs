//! One exclusive idle socket per HUD. Never park audio or a partial transcript.
use super::*;
use std::sync::Mutex;

// Keep below the WinHTTP read timeout. No heartbeats or synthetic silence.
const IDLE: Duration = Duration::from_secs(8);
const MAX_AGE: Duration = Duration::from_secs(90);
const MAX_TURNS: usize = 8;
type Event = Result<Value, String>;
pub(super) struct Session {
    pub socket: Arc<socket::Socket>,
    pub events: mpsc::Receiver<Event>,
    born: Instant,
    turns: usize,
    previous: Vec<String>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.socket.shutdown()
    }
}
impl Session {
    fn open(route: &Route, stats: &mut Stats) -> Result<Self, String> {
        Self::open_with(route, stats, route.setup())
    }
    pub(super) fn open_with(route: &Route, stats: &mut Stats, setup: Value) -> Result<Self, String> {
        let born = Instant::now();
        let socket = Arc::new(socket::Socket::open(route)?);
        stats.connect_ms = born.elapsed().as_millis();
        socket.send(setup)?;
        for _ in 0..6 {
            let event = socket.recv()?;
            Transcript::default().event(route.google(), &event)?;
            if (route.google() && event.get("setupComplete").is_some())
                || (!route.google() && event["type"] == "session.updated")
            {
                stats.ready_ms = born.elapsed().as_millis().max(1);
                let (tx, events) = mpsc::sync_channel(128);
                let reader = socket.clone();
                thread::spawn(move || loop {
                    let msg = reader.recv();
                    let terminal = msg.is_err();
                    if tx.send(msg).is_err() || terminal {
                        break;
                    }
                });
                return Ok(Self {
                    socket,
                    events,
                    born,
                    turns: 0,
                    previous: Vec::new(),
                });
            }
        }
        Err("voice_setup".into())
    }
    fn clean(&self) -> bool {
        if self.turns >= MAX_TURNS || self.born.elapsed() >= MAX_AGE {
            return false;
        }
        loop {
            match self.events.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return true,
                Ok(Ok(e)) if e["type"] == "rate_limits.updated" => continue,
                Ok(Ok(e)) if empty_trailer(&e) => continue,
                _ => return false,
            }
        }
    }
    pub fn stale(&self, event: &Value) -> bool {
        stale_item(&self.previous, event)
    }
    pub fn park(mut self, route: &Route, text: &Transcript) {
        if !reusable(route.google(), text) {
            return;
        }
        self.turns += 1;
        if let Some(id) = &text.id {
            self.previous.push(id.clone());
        }
        if !self.clean() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let _ = tx.send(Ok(self));
        reserve(route, rx);
    }
}
fn empty_trailer(e: &Value) -> bool {
    // Gemini can send an empty serverContent with metadata after generationComplete.
    // Never drain a final, transcript, error or goAway as a harmless trailer.
    e.get("error").is_none()
        && e.get("goAway").is_none()
        && e.get("type").is_none()
        && e["serverContent"]
            .as_object()
            .is_some_and(|fields| fields.is_empty())
}
fn reusable(google: bool, text: &Transcript) -> bool {
    text.done
        && !text.final_text.trim().is_empty()
        && (if google {
            text.generation_complete
        } else {
            text.committed && text.id.is_some()
        })
}
fn stale_item(previous: &[String], e: &Value) -> bool {
    e["item_id"]
        .as_str()
        .is_some_and(|id| previous.iter().any(|old| old == id))
}

type Pending = mpsc::Receiver<Result<Session, String>>;
struct Slot {
    route: Route,
    since: Instant,
    rx: Pending,
}
impl Slot {
    fn matches(&self, route: &Route) -> bool {
        self.route == *route && self.since.elapsed() < IDLE
    }
}
static IDLE_SLOT: Mutex<Option<Slot>> = Mutex::new(None);

// Mutex protects ownership transfer only. DNS, TLS, receive and shutdown run outside it.
fn reserve(route: &Route, rx: Pending) -> Option<Instant> {
    let since = Instant::now();
    let old = {
        let Ok(mut slot) = IDLE_SLOT.lock() else {
            return None;
        };
        if slot.as_ref().is_some_and(|s| s.matches(route)) {
            return None;
        }
        slot.replace(Slot {
            route: route.clone(),
            since,
            rx,
        })
    };
    drop(old);
    thread::spawn(move || {
        thread::sleep(IDLE);
        discard(since);
    });
    Some(since)
}

fn discard(since: Instant) {
    let expired = IDLE_SLOT
        .lock()
        .ok()
        .and_then(|mut s| s.take_if(|x| x.since == since));
    drop(expired);
}

pub(super) fn warm(route: Route) -> Option<thread::JoinHandle<Result<u128, String>>> {
    let (tx, rx) = mpsc::sync_channel(1);
    let since = reserve(&route, rx)?;
    Some(thread::spawn(move || {
        let mut stats = Stats::default();
        let opened = Session::open(&route, &mut stats);
        let status = opened
            .as_ref()
            .map(|_| stats.ready_ms)
            .map_err(Clone::clone);
        let _ = tx.send(opened);
        // A hover that failed before capture must not poison the next explicit press.
        if status.is_err() {
            discard(since);
        }
        status
    }))
}
// One deadline covers both a pending hover handshake and a possible replacement.
// Neither worker owns PCM. A late result is dropped and cannot send queued audio.
const SETUP: Duration = Duration::from_secs(8);
fn recoverable_setup(error: &str, elapsed: Duration) -> bool {
    elapsed < Duration::from_secs(2)
        && matches!(
            error,
            "voice_network_12029" | "voice_network_12030" | "voice_network_12031"
        )
}
pub(super) fn await_setup<T>(
    rx: &mpsc::Receiver<T>,
    until: Instant,
    stopping: &dyn Fn() -> bool,
) -> Result<T, String> {
    loop {
        if stopping() {
            return Err("cancelled".into());
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("voice_timeout".into());
        }
        match rx.recv_timeout(left.min(Duration::from_millis(40))) {
            Ok(v) => return Ok(v),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => return Err("voice_setup".into()),
        }
    }
}
pub(super) fn take(
    route: &Route,
    stats: &mut Stats,
    stopping: &dyn Fn() -> bool,
) -> Result<Session, String> {
    let start = Instant::now();
    let deadline = start + SETUP;
    let slot = IDLE_SLOT.lock().ok().and_then(|mut s| s.take());
    stats.path = "cold";
    if let Some(slot) = slot.filter(|s| s.matches(route)) {
        stats.path = "preparing";
        let pending = await_setup(&slot.rx, deadline, stopping)?;
        stats.ready_ms = start.elapsed().as_millis();
        match pending {
            Ok(session) if session.clean() => {
                stats.path = if session.turns == 0 { "warm" } else { "reuse" };
                return Ok(session);
            }
            Err(err) if !recoverable_setup(&err, start.elapsed()) => return Err(err),
            _ => stats.path = "reconnect",
        }
    }
    if stopping() {
        return Err("cancelled".into());
    }
    let (tx, rx) = mpsc::sync_channel(1);
    let route = route.clone();
    thread::spawn(move || {
        let mut s = Stats::default();
        let opened = Session::open(&route, &mut s);
        let _ = tx.send((opened, s.connect_ms));
    });
    let result = await_setup(&rx, deadline, stopping);
    stats.ready_ms = start.elapsed().as_millis();
    let (opened, connect_ms) = result?;
    stats.connect_ms = connect_ms;
    opened
}
#[test]
fn reconnect_only_before_audio_on_transient_setup_failure() {
    assert!(recoverable_setup(
        "voice_network_12029",
        Duration::from_millis(10)
    ));
    assert!(!recoverable_setup(
        "voice_network_12029",
        Duration::from_secs(2)
    ));
    for code in [
        "voice_timeout",
        "voice_network_12002",
        "voice_http_401",
        "voice_rejected",
        "voice_send_12029",
        "cancelled",
        "voice_protocol",
    ] {
        assert!(!recoverable_setup(code, Duration::ZERO));
    }
    let (tx, rx) = mpsc::channel();
    tx.send(1).unwrap();
    assert_eq!(
        await_setup(&rx, Instant::now(), &|| false).unwrap_err(),
        "voice_timeout"
    );
    assert_eq!(
        await_setup(&rx, Instant::now() + SETUP, &|| true).unwrap_err(),
        "cancelled"
    );
    assert_eq!(
        await_setup(&rx, Instant::now() + SETUP, &|| false).unwrap(),
        1
    );
}
#[cfg(test)]
pub(super) fn clear() {
    let old = IDLE_SLOT.lock().unwrap().take();
    drop(old)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolate_and_expire() {
        let route = Route {
            zh_hint: false,
            pid: "openai",
            origin: "https://example.invalid".into(),
            model: "test".into(),
            key: "fixture".into(),
            delay: Some("minimal"),
        };
        let (_, rx) = mpsc::sync_channel(1);
        let mut slot = Slot {
            route: route.clone(),
            since: Instant::now(),
            rx,
        };
        assert!(slot.matches(&route));
        for k in 0..6 {
            let mut other = route.clone();
            match k {
                0 => other.pid = "gemini",
                1 => other.model.push('2'),
                2 => other.key.push('2'),
                3 => other.origin.push('2'),
                4 => other.zh_hint = true,
                _ => other.delay = None,
            }
            assert!(!slot.matches(&other));
        }
        slot.since -= IDLE;
        assert!(!slot.matches(&route));
    }
    #[test]
    fn prewarm_is_exclusive_and_rejection_does_not_retry() {
        let route = Route {
            zh_hint: false,
            pid: "openai",
            origin: "https://example.invalid".into(),
            model: "test".into(),
            key: "fixture".into(),
            delay: None,
        };
        let (tx, rx) = mpsc::sync_channel(1);
        let ticket = reserve(&route, rx).unwrap();
        discard(ticket - IDLE);
        assert!(reserve(&route, mpsc::sync_channel(1).1).is_none());
        assert!(tx.send(Err("voice_rejected".into())).is_ok());
        let mut stats = Stats::default();
        assert!(matches!(take(&route,&mut stats,&||false),Err(msg) if msg=="voice_rejected"));
        assert_eq!(stats.samples, 0);
        assert!(IDLE_SLOT.lock().unwrap().is_none());
    }
    #[test]
    fn require_closed_turn_and_reject_old_items() {
        let mut text = Transcript {
            final_text: "ok".into(),
            id: Some("a".into()),
            ..Default::default()
        };
        assert!(!reusable(false, &text));
        text.done = true;
        assert!(!reusable(false, &text));
        assert!(!reusable(true, &text));
        text.committed = true;
        assert!(reusable(false, &text));
        text.generation_complete = true;
        assert!(reusable(true, &text));
        assert!(empty_trailer(&json!({"serverContent":{},"metadata":{}})));
        for event in [
            json!({"serverContent":{},"goAway":{}}),
            json!({"serverContent":{},"error":{}}),
            json!({"serverContent":{"turnComplete":true}}),
            json!({"serverContent":{"inputTranscription":{"text":"a"}}}),
        ] {
            assert!(!empty_trailer(&event));
        }
        let previous = vec!["a".into(), "b".into()];
        assert!(stale_item(&previous, &json!({"item_id":"a"})));
        assert!(!stale_item(&previous, &json!({"item_id":"c"})));
    }
}
