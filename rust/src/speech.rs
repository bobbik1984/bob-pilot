//! A single push-to-talk utterance. Interim text has no authority to run commands.
use crate::brain;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde_json::{json, Value};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};
#[cfg(test)]
mod bench;
pub(crate) mod dialog;
mod session;
mod socket;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Route {
    zh_hint: bool,
    delay: Option<&'static str>,
    pid: &'static str,
    origin: String,
    model: String,
    key: String,
}
impl Route {
    pub fn select(root: &Path, preference: &str) -> Option<Self> {
        let order: &[&'static str] = match preference {
            "auto" => &["openai", "gemini"],
            "gemini" => &["gemini"],
            "openai" => &["openai"],
            _ => &[],
        };
        order.iter().find_map(|&pid| {
            let (origin, model, key) = brain::speech_route(root, pid)?;
            Some(Self {
                zh_hint: pid == "openai" && crate::state::load_prefs(root).lang == "zh",
                delay: (pid == "openai").then_some("minimal"),
                pid,
                origin,
                model,
                key,
            })
        })
    }
    pub fn provider(&self) -> &'static str {
        self.pid
    }
    fn google(&self) -> bool {
        self.pid == "gemini"
    }
    fn setup(&self) -> Value {
        if self.google() {
            json!({"setup":{"model":format!("models/{}",self.model),
 "generationConfig":{"responseModalities":["TEXT"]},
 "realtimeInputConfig":{"automaticActivityDetection":{"disabled":true}},
 "inputAudioTranscription":{}}})
        } else {
            let mut setup = json!({"type":"session.update","session":{"type":"transcription","audio":{"input":{
 "format":{"type":"audio/pcm","rate":24000},"transcription":{"model":self.model},"turn_detection":null}}}});
            if let Some(delay) = self.delay {
                let config = &mut setup["session"]["audio"]["input"]["transcription"];
                config["delay"] = json!(delay);
                if self.zh_hint {
                    config["languages"] = json!(["zh", "en"]);
                }
            }
            setup
        }
    }
    fn frame(&self, pcm: &[i16]) -> Value {
        if self.google() {
            json!({"realtimeInput":{"audio":{"data":encode(pcm),"mimeType":"audio/pcm;rate=16000"}}})
        } else {
            json!({"type":"input_audio_buffer.append","audio":encode(&resample(pcm,16000,24000))})
        }
    }
    fn end(&self) -> Value {
        if self.google() {
            json!({"realtimeInput":{"activityEnd":{}}})
        } else {
            json!({"type":"input_audio_buffer.commit"})
        }
    }
}
fn encode(pcm: &[i16]) -> String {
    B64.encode(pcm.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>())
}
fn resample(pcm: &[i16], from: usize, to: usize) -> Vec<i16> {
    (0..pcm.len() * to / from)
        .map(|n| {
            let pos = n * from;
            let i = pos / to;
            let r = (pos % to) as i64;
            let left = pcm[i] as i64;
            let right = pcm.get(i + 1).copied().unwrap_or(pcm[i]) as i64;
            (left + (right - left) * r / to as i64) as i16
        })
        .collect()
}
#[derive(Default)]
struct Transcript {
    id: Option<String>,
    committed: bool,
    generation_complete: bool,
    partial: String,
    final_text: String,
    done: bool,
    input_tokens: u64,
    output_tokens: u64,
}
impl Transcript {
    fn event(&mut self, google: bool, e: &Value) -> Result<Option<String>, String> {
        if e.get("error").is_some() || e["type"] == "error" {
            let err = e["error"]["code"].as_str().unwrap_or("rejected");
            let safe = match err {
                "model_not_found"
                | "invalid_api_key"
                | "insufficient_quota"
                | "rate_limit_exceeded"
                | "invalid_value"
                | "invalid_request_error" => err,
                _ => "rejected",
            };
            return Err(format!("voice_{safe}"));
        }
        if google {
            let usage = &e["usageMetadata"];
            if let Some(n) = usage["promptTokenCount"].as_u64() {
                self.input_tokens = n
            }
            if let Some(n) = usage["responseTokenCount"]
                .as_u64()
                .or(usage["candidatesTokenCount"].as_u64())
            {
                self.output_tokens = n
            }
            let sc = &e["serverContent"];
            if let Some(s) = sc["inputTranscription"]["text"].as_str() {
                self.final_text.push_str(s);
                self.partial.clear()
            }
            self.generation_complete = sc["generationComplete"] == true;
            self.done = self.generation_complete || sc["turnComplete"] == true;
            if let Some(s) = sc["interimInputTranscription"]["text"].as_str() {
                self.partial = s.into();
                return Ok(Some(format!("{}{}", self.final_text, s)));
            }
            if !self.done && !self.final_text.is_empty() {
                return Ok(Some(self.final_text.clone()));
            }
        } else {
            let ty = e["type"].as_str().unwrap_or("");
            if ty == "input_audio_buffer.committed"
                || ty.starts_with("conversation.item.input_audio_transcription.")
            {
                let id = e["item_id"]
                    .as_str()
                    .filter(|x| !x.is_empty())
                    .ok_or("voice_item")?;
                if self.id.as_deref().is_some_and(|old| old != id) {
                    return Err("voice_item".into());
                }
                self.id = Some(id.into());
                match ty {
                    "input_audio_buffer.committed" => self.committed = true,
                    "conversation.item.input_audio_transcription.delta" => {
                        self.partial.push_str(e["delta"].as_str().unwrap_or(""));
                        return Ok(Some(self.partial.clone()));
                    }
                    "conversation.item.input_audio_transcription.completed" => {
                        self.final_text = e["transcript"].as_str().unwrap_or("").to_owned()
                    }
                    "conversation.item.input_audio_transcription.failed" => {
                        return Err("voice_failed".into())
                    }
                    _ => {}
                }
                self.done = self.committed && !self.final_text.is_empty();
            }
        }
        Ok(None)
    }
}
#[derive(Default)]
pub(crate) struct Stats {
    pub path: &'static str,
    pub connect_ms: u128,
    pub ready_ms: u128,
    pub first_ms: Option<u128>,
    pub finish_ms: u128,
    pub samples: usize,
    pub cost: f64,
    pub metered: bool,
}
impl Stats {
    fn price(&mut self, google: bool, t: &Transcript) {
        let minutes = self.samples as f64 / 16000. / 60.;
        self.metered = google && t.input_tokens > 0 && t.output_tokens > 0;
        self.cost = if self.metered {
            (t.input_tokens as f64 * 2.5 + t.output_tokens as f64 * 15.) / 1e6
        } else {
            minutes * if google { 0.0064 } else { 0.017 }
        };
    }
}
enum Input {
    Audio(Vec<i16>),
    Finish,
}
pub(crate) struct Stream {
    tx: mpsc::SyncSender<Input>,
    result: mpsc::Receiver<(Result<String, String>, Stats)>,
    abort: Arc<AtomicBool>,
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.abort.store(true, Ordering::Release)
    }
}
impl Stream {
    pub fn start(
        route: Route,
        cancel: Arc<AtomicBool>,
        on_preview: impl Fn(String) + Send + 'static,
        root: Option<std::path::PathBuf>,
    ) -> Self {
        let (tx, rx) = mpsc::sync_channel(270);
        let (out, result) = mpsc::channel();
        let abort = Arc::new(AtomicBool::new(false));
        let closed = abort.clone();
        let start = Instant::now();
        thread::spawn(move || {
            let mut stats = Stats::default();
            let mut text = Transcript::default();
            let stopping = || closed.load(Ordering::Acquire) || cancel.load(Ordering::Acquire);
            let mut run = || -> Result<String, String> {
                if stopping() {
                    return Err("cancelled".into());
                }
                let opening = session::take(&route, &mut stats, &stopping);
                if opening.is_err() {
                    stats.ready_ms = start.elapsed().as_millis();
                }
                let connection = opening?;
                if stopping() {
                    return Err("cancelled".into());
                }
                let ws = &connection.socket;
                if route.google() {
                    ws.send(json!({"realtimeInput":{"activityStart":{}}}))?
                }
                let mut committed = None;
                loop {
                    if stopping() {
                        return Err("cancelled".into());
                    }
                    if start.elapsed() > Duration::from_secs(40)
                        || committed.is_some_and(|t: Instant| t.elapsed() > Duration::from_secs(9))
                    {
                        return Err("voice_timeout".into());
                    }
                    for e in connection.events.try_iter() {
                        let e = e?;
                        if connection.stale(&e) {
                            continue;
                        }
                        if stats.samples == 0 && carries_transcript(&e) {
                            return Err("voice_early_end".into());
                        }
                        if e.get("goAway").is_some() {
                            return Err("voice_expired".into());
                        }
                        if let Some(preview) = text.event(route.google(), &e)? {
                            if !preview.trim().is_empty() {
                                stats.first_ms.get_or_insert(start.elapsed().as_millis());
                                on_preview(preview);
                            }
                        }
                        if text.done {
                            if committed.is_none() {
                                return Err("voice_early_end".into());
                            }
                            stats.finish_ms = start.elapsed().as_millis();
                            let answer = text.final_text.trim();
                            return if answer.is_empty() {
                                Err("voice_empty".into())
                            } else {
                                if stopping() {
                                    return Err("cancelled".into());
                                }
                                connection.park(&route, &text);
                                Ok(answer.into())
                            };
                        }
                    }
                    if committed.is_some() {
                        thread::sleep(Duration::from_millis(8));
                        continue;
                    }
                    if stopping() {
                        return Err("cancelled".into());
                    }
                    match rx.recv_timeout(Duration::from_millis(10)) {
                        Ok(Input::Audio(chunk)) => {
                            if stopping() {
                                return Err("cancelled".into());
                            }
                            ws.send(route.frame(&chunk))?;
                            stats.samples += chunk.len()
                        }
                        Ok(Input::Finish) => {
                            if stopping() || stats.samples == 0 {
                                return Err("cancelled".into());
                            }
                            ws.send(route.end())?;
                            committed = Some(Instant::now())
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(_) => return Err("cancelled".into()),
                    }
                }
            };
            let response = run();
            stats.price(route.google(), &text);
            if let Some(root) = root {
                if stats.cost > 0. {
                    brain::record_budget_spend(&root, stats.cost)
                }
                crate::state::AuditLogger::new(&root).record("realtime_transcription",json!({"provider":route.pid,"ok":response.is_ok(),"audio_ms":stats.samples/16,"session":stats.path,"ready_ms":stats.ready_ms,"connect_ms":stats.connect_ms,"first_ms":stats.first_ms,"total_ms":stats.finish_ms,"estimated_usd":stats.cost}));
            }
            let _ = out.send((response, stats));
        });
        Self { tx, result, abort }
    }
    pub fn audio(&self, pcm: &[i16]) {
        // Fail closed on backpressure. Never recognize a phrase with a missing chunk.
        if self.tx.try_send(Input::Audio(pcm.to_vec())).is_err() {
            self.abort.store(true, Ordering::Release)
        }
    }
    pub fn finish(self) -> (Result<String, String>, Stats) {
        if self.tx.try_send(Input::Finish).is_err() {
            self.abort.store(true, Ordering::Release)
        }
        self.result
            .recv_timeout(Duration::from_secs(18))
            .unwrap_or_else(|_| (Err("voice_timeout".into()), Stats::default()))
    }
}

// The hover path does no capture. Read settings and enforce local gates off the UI thread.
pub(crate) fn prewarm(root: std::path::PathBuf) {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let Ok(mut last) = LAST.lock() else { return };
    if last.is_some_and(|t| t.elapsed() < Duration::from_secs(8)) {
        return;
    }
    *last = Some(Instant::now());
    thread::spawn(move || {
        let pref = crate::state::load_prefs(&root).voice_route;
        if let Some(r) = Route::select(&root, &pref) {
            if brain::check_budget_allowed(&root, 0.02).is_ok()
                && !crate::safety::KillSwitch::new(&root).is_triggered()
            {
                session::warm(r);
            }
        }
    });
}

// Audio capture stays on the WinMM thread. Network setup and receiving never
// delay buffer recycling or final key release.
pub(crate) fn listen(
    root: &Path,
    stop: &Arc<AtomicBool>,
    cancel: &Arc<AtomicBool>,
    hold: &AtomicBool,
    level: impl FnMut(u8, bool),
    preview: impl Fn(String) + Send + 'static,
    transcribing: impl FnOnce(),
) -> Result<String, String> {
    let preference = crate::state::load_prefs(root).voice_route;
    let mut route = Route::select(root, &preference);
    if route.is_none() && !matches!(preference.as_str(), "auto" | "batch") {
        return Err("voice_unconfigured".into());
    }
    if brain::check_budget_allowed(root, 0.02).is_err() {
        return Err("voice_budget".into());
    }
    let ks = crate::safety::KillSwitch::new(root);
    if ks.is_triggered() {
        return Err("cancelled".into());
    }
    if let Some(r) = &route {
        session::warm(r.clone());
    }
    let mut stream = None;
    let mut preview = Some(preview);
    let wav = crate::voice::record_voice_wav(stop, cancel, 25, level, hold, |chunk| {
        if cancel.load(Ordering::Acquire) {
            return;
        }
        if let Some(r) = route.take() {
            stream = Some(Stream::start(
                r,
                cancel.clone(),
                preview.take().unwrap(),
                Some(root.into()),
            ));
        }
        if let Some(s) = &stream {
            s.audio(chunk)
        }
    })?;
    if cancel.load(Ordering::Acquire) || ks.is_triggered() {
        return Err("cancelled".into());
    }
    transcribing();
    let result = match stream {
        Some(s) => s.finish().0,
        None => crate::voice::transcribe_wav(root, &wav),
    };
    if cancel.load(Ordering::Acquire) || ks.is_triggered() {
        return Err("cancelled".into());
    }
    result
}

fn carries_transcript(e: &Value) -> bool {
    let s = &e["serverContent"];
    s.get("inputTranscription").is_some()
        || s.get("interimInputTranscription").is_some()
        || s["turnComplete"] == true
        || s["generationComplete"] == true
        || e["type"].as_str().is_some_and(|ty| {
            ty.starts_with("conversation.item.input_audio_transcription.")
                || ty == "input_audio_buffer.committed"
        })
}
pub(crate) fn release_sends(key: bool, millis: u128) -> bool {
    key || millis >= 350
}
// A two-character mistranscription can turn a stop into an ordinary instruction.
// Keep short ambiguous text out of the task dispatcher. Questions are read-only.
pub(crate) fn ambiguous(text: &str) -> bool {
    intent(text) == Intent::Other
        && text.chars().filter(|c| c.is_alphanumeric()).take(3).count() < 3
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Intent {
    Stop,
    Pause,
    Resume,
    Other,
}
pub(crate) fn intent(text: &str) -> Intent {
    let clean = text.to_ascii_lowercase();
    let s = clean.trim_matches(|c: char| c.is_whitespace() || "。.!！?？，,、".contains(c));
    let first = s
        .split(['，', ',', '。', '！', '!', '、'])
        .next()
        .unwrap_or("")
        .trim();
    if matches!(
        first,
        "停" | "停止"
            | "停下"
            | "停止任务"
            | "取消任务"
            | "取消"
            | "算了"
            | "stop"
            | "cancel"
            | "别发送"
            | "不要发送"
            | "别发"
            | "不要发"
    ) || ["停一下别", "停别", "停不要", "停下别"]
        .iter()
        .any(|p| s.starts_with(p))
    {
        Intent::Stop
    } else if [
        "别发送",
        "不要发送",
        "先别发",
        "别发出去",
        "別發送",
        "不要發送",
        "先别提交",
        "不要提交",
        "不要点击",
        "不要删除",
        "不要付款",
    ]
    .iter()
    .any(|w| s.contains(w))
    {
        Intent::Pause
    } else if matches!(
        first,
        "等一下"
            | "暂停"
            | "稍等"
            | "先暂停"
            | "先暂停一下"
            | "停一下"
            | "先停一下"
            | "pause"
            | "wait"
    ) || s.starts_with("换目标")
        || s.starts_with("改成另一个")
        || s.starts_with("等一下")
        || s.starts_with("先暂停")
        || s.starts_with("不要发送")
        || s.starts_with("别发送")
    {
        Intent::Pause
    } else if matches!(s, "继续" | "恢复执行" | "resume" | "continue") {
        Intent::Resume
    } else {
        Intent::Other
    }
}

// Native voice controls cannot start actions from partial text or implicitly resume.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    Stop,
    Hold,
    Resume,
    Submit,
    Discard,
}
// On an idle desktop "read my unread messages, don't send anything" is a
// bounded new request. Never reinterpret an interrupt during a live task.
pub(crate) fn final_intent(text:&str, busy:bool)->Intent {
    let control=intent(text);
    if !busy && control==Intent::Pause && crate::brain::unread_guard(text) {
        let first=text.split(['，',',','。','！','!','、']).next().unwrap_or("");
        if intent(first)==Intent::Other && crate::brain::unread_guard(first) {
            return Intent::Other
        }
    }
    control
}
#[test]
fn negative_constraint_is_not_an_idle_interrupt(){
    let q="查看未读消息，不要发送";
    assert_eq!(final_intent(q,false),Intent::Other);
    assert_eq!(final_intent(q,true),Intent::Pause);
    assert_eq!(final_intent("暂停，查看未读",false),Intent::Pause);
    assert_eq!(final_intent("停，查看未读",false),Intent::Stop);
}
pub(crate) fn decide(
    command: Intent,
    held: bool,
    paused: bool,
    was_running: bool,
    running: bool,
) -> Decision {
    match command {
        Intent::Stop => Decision::Stop,
        _ if held => Decision::Hold,
        Intent::Pause => Decision::Hold,
        Intent::Resume if paused => Decision::Resume,
        _ if paused => Decision::Hold,
        _ if was_running && !running => Decision::Discard,
        Intent::Resume => Decision::Discard,
        _ => Decision::Submit,
    }
}
pub(crate) fn freeze_preview(hotkey_speech: bool, text: &str) -> bool {
    hotkey_speech || matches!(intent(text), Intent::Stop | Intent::Pause)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hold_and_manual_release_never_commit_silence() {
        assert!(!release_sends(false, 349));
        assert!(release_sends(false, 350));
        assert!(release_sends(true, 150));
        let mut stats = Stats {
            samples: 16000,
            ..Default::default()
        };
        stats.price(false, &Transcript::default());
        assert_eq!(stats.cost, 0.017 / 60.);
        stats.price(
            true,
            &Transcript {
                input_tokens: 100,
                output_tokens: 10,
                ..Default::default()
            },
        );
        assert_eq!(stats.cost, 0.0004);
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(crate::state::load_prefs(tmp.path()).voice_route, "auto");
        let val = json!({"voice_route":"batch","push_key":"x"});
        let saved = crate::state::save_prefs_patch(tmp.path(), val.as_object().unwrap()).unwrap();
        assert_eq!(saved.voice_route, "batch");
        assert_eq!(saved.push_key, "X");
    }
    #[test]
    fn interruptions_are_latched_and_never_replayed() {
        use Decision::*;
        assert!(ambiguous("赞廷。"));
        assert!(!ambiguous("停止！"));
        assert!(!ambiguous("查找文件"));
        assert!(freeze_preview(true, ""));
        assert!(freeze_preview(false, "听，别发送！"));
        assert!(!freeze_preview(false, "继续"));
        assert_eq!(decide(intent("继续"), true, true, true, false), Hold);
        assert_eq!(decide(intent("继续"), false, true, false, false), Resume);
        assert_eq!(decide(intent("停，别发送"), true, true, true, false), Stop);
        assert_eq!(
            decide(intent("只改第二行"), false, false, true, true),
            Submit
        );
        assert_eq!(
            decide(intent("只改第二行"), false, false, true, false),
            Discard
        );
        assert_eq!(
            decide(intent("只改第二行"), false, true, false, false),
            Hold
        );
    }

    #[test]
    fn turn_boundaries_and_interim_text() {
        let mut t = Transcript::default();
        for word in ["你", "你好"] {
            assert_eq!(
                t.event(
                    true,
                    &json!({"serverContent":{"interimInputTranscription":{"text":word}}})
                )
                .unwrap()
                .unwrap(),
                word
            );
            assert!(!t.done && t.final_text.is_empty());
        }
        t.event(
            true,
            &json!({"serverContent":{"inputTranscription":{"text":"你好"}}}),
        )
        .unwrap();
        assert!(!t.done);
        t.event(true, &json!({"serverContent":{"generationComplete":true}}))
            .unwrap();
        assert!(t.done);
        assert_eq!(t.final_text, "你好");
        let mut t = Transcript::default();
        for word in ["你", "好"] {
            t.event(false,&json!({"type":"conversation.item.input_audio_transcription.delta","item_id":"a","delta":word})).unwrap();
        }
        assert_eq!(t.partial, "你好");
        assert!(!t.done);
        assert!(t
            .event(
                false,
                &json!({"type":"input_audio_buffer.committed","item_id":"b"})
            )
            .is_err());
        t.event(
            false,
            &json!({"type":"input_audio_buffer.committed","item_id":"a"}),
        )
        .unwrap();
        assert!(!t.done);
        t.event(false,&json!({"type":"conversation.item.input_audio_transcription.completed","item_id":"a","transcript":"您好"})).unwrap();
        assert!(t.done);
        assert_eq!(t.final_text, "您好");
    }
    #[test]
    fn route_respects_origin_and_manual_disable() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let path = root.join("brain_config.json");
        crate::state::atomic_write_json(
            &path,
            &json!({"provider":"openai","base_url":"https://example.invalid","api_key":"mock"}),
        )
        .unwrap();
        assert!(Route::select(root, "auto").is_none());
        let mut slots = serde_json::Map::new();
        for pid in ["gemini", "openai"] {
            let origin = brain::origin_of(crate::model_catalog::Catalog::builtin().preset(pid).1);
            slots.insert(format!("{pid}@{origin}"), json!("mock"));
            crate::state::atomic_write_json(&path, &json!({"provider_keys":slots})).unwrap();
            assert_eq!(Route::select(root, "auto").unwrap().pid, pid);
        }
        let gpt = Route::select(root, "openai").unwrap();
        assert_eq!(gpt.pid, "openai");
        assert_eq!(
            gpt.setup()["session"]["audio"]["input"]["transcription"]["delay"],
            "minimal"
        );
        let config = gpt.setup();
        assert_eq!(
            config["session"]["audio"]["input"]["transcription"]["languages"],
            json!(["zh", "en"])
        );
        assert!(config["session"]["audio"]["input"]["turn_detection"].is_null());
        assert!(!config.to_string().contains("mock"));
        let gm = Route::select(root, "gemini").unwrap();
        assert!(gm.google() && gm.setup().get("session").is_none());
        assert!(Route::select(root, "batch").is_none());
        assert_eq!(resample(&[100; 1600], 16000, 24000), vec![100; 2400]);
    }
    #[test]
    fn speech_controls_are_not_substrings() {
        for s in ["停！别发送！", "STOP.", "停止任务", "不要发送"] {
            assert_eq!(intent(s), Intent::Stop)
        }
        for s in ["等一下，只改第二行", "暂停", "先暂停一下，不要发送"] {
            assert_eq!(intent(s), Intent::Pause)
        }
        for s in [
            "找到停止任务的按钮",
            "不要暂停",
            "继续按钮在哪里",
            "取消筛选",
        ] {
            assert_eq!(intent(s), Intent::Other)
        }
        assert_eq!(intent("继续。"), Intent::Resume);
    }
}

#[test]
fn control_and_late_frames() {
    assert_eq!(intent("取消。"), Intent::Stop);
    assert_eq!(intent("换目标，查看另一项"), Intent::Pause);
    assert_eq!(intent("停一下"), Intent::Pause);
    assert!(carries_transcript(
        &json!({"serverContent":{"inputTranscription":{"text":"fixture"}}})
    ));
    assert!(carries_transcript(
        &json!({"type":"conversation.item.input_audio_transcription.completed"})
    ));
    assert!(!carries_transcript(&json!({"type":"rate_limits.updated"})));
}
