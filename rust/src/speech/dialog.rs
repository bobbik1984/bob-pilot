//! Opt-in, single turn. No microphone, browser, agent, transcript or tool authority.
//! A host supplies signed LE mono PCM, closes stdin, and owns the playback device.
use super::*;
use std::io::{IsTerminal, Read, Write};

const IN_LIMIT: usize = 16_000 * 2 * 15;
const OUT_LIMIT: usize = 24_000 * 2 * 15;

fn setup(model: &str) -> Result<Value, String> {
    if !model.starts_with("gemini-")
        || !model.contains("live")
        || model.contains("transcribe")
        || model.len() > 80
        || !model
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-".contains(&b))
    {
        return Err("voice_dialog_model".into());
    }
    Ok(json!({"setup":{"model":format!("models/{model}"),
        "generationConfig":{"responseModalities":["AUDIO"],"maxOutputTokens":512},
        "systemInstruction":{"parts":[{"text":"Reply in one short sentence in the language spoken. You cannot take actions."}]},
        "realtimeInputConfig":{"automaticActivityDetection":{"disabled":true}}
    }}))
}

#[derive(Default)]
struct Reply {
    bytes: Vec<u8>,
    cancelled: bool,
    generated: bool,
    busy: bool,
    frames: usize,
}
impl Reply {
    fn event(&mut self, e: &Value) -> Result<bool, String> {
        let sc = &e["serverContent"];
        if self.cancelled
            || sc["interrupted"] == true
            || e.get("error").is_some()
            || e.get("toolCall").is_some()
        {
            self.cancelled = true;
            self.bytes.clear();
            return Err("voice_dialog_interrupted".into());
        }
        if let Some(parts) = sc["modelTurn"]["parts"].as_array() {
            for part in parts {
                let Some(data) = part.get("inlineData") else {
                    continue;
                };
                if data["mimeType"] != "audio/pcm;rate=24000" {
                    return Err("voice_dialog_format".into());
                }
                let raw = B64
                    .decode(data["data"].as_str().ok_or("voice_protocol")?)
                    .map_err(|_| "voice_protocol")?;
                if raw.len() % 2 != 0 || raw.len() + self.bytes.len() > OUT_LIMIT {
                    return Err("voice_dialog_limit".into());
                }
                self.bytes.extend(raw);
                self.frames += 1;
            }
        }
        self.generated |= sc["generationComplete"] == true;
        // v1beta sometimes omits interactionStatus on the final usage event.
        // A prior IN_PROGRESS still requires a positive IDLE; never reuse this session.
        if let Some(status) = sc.get("interactionStatus") {
            self.busy = status != "IDLE";
        }
        Ok(sc["turnComplete"] == true
            && !self.busy
            && (sc["interactionStatus"] == "IDLE"
                || (sc.get("interactionStatus").is_none()
                    && self.generated
                    && e["usageMetadata"].is_object())))
    }
}

fn pcm(raw: &[u8]) -> Result<Vec<i16>, String> {
    if !(3200..=IN_LIMIT).contains(&raw.len()) || raw.len() % 2 != 0 || raw.starts_with(b"RIFF") {
        return Err("expected_pcm16le_mono_16000".into());
    }
    let samples: Vec<_> = raw
        .chunks_exact(2)
        .map(|x| i16::from_le_bytes([x[0], x[1]]))
        .collect();
    if !samples
        .chunks(320)
        .any(|chunk| crate::voice::compute_pcm16_rms(chunk) >= 380.)
    {
        return Err("voice_silence".into());
    }
    Ok(samples)
}

fn turn(root: &Path, model: &str, input: &[i16]) -> Result<Reply, String> {
    let config = setup(model)?;
    let ks = crate::safety::KillSwitch::new(root);
    let until = Instant::now() + Duration::from_secs(45);
    let guard = || -> Result<(), String> {
        if ks.is_triggered() {
            return Err("cancelled".into());
        }
        if Instant::now() >= until {
            return Err("voice_timeout".into());
        }
        Ok(())
    };
    guard()?;
    let mut route = Route::select(root, "gemini").ok_or("voice_unconfigured")?;
    route.model = model.to_owned();
    // Reserve conservatively for one bounded audio turn. Never retry sent audio.
    brain::check_budget_allowed(root, 0.02).map_err(|_| "voice_budget")?;
    let (tx, rx) = mpsc::sync_channel(1);
    let handshake = route.clone();
    thread::spawn(move || {
        let _ = tx.send(session::Session::open_with(
            &handshake,
            &mut Stats::default(),
            config,
        ));
    });
    let conn = session::await_setup(&rx, Instant::now() + Duration::from_secs(12), &|| {
        ks.is_triggered()
    })??;
    guard()?;
    conn.socket
        .send(json!({"realtimeInput":{"activityStart":{}}}))?;
    let mut reply = Reply::default();
    let sent = Instant::now();
    for block in input.chunks(1600) {
        guard()?;
        conn.socket.send(route.frame(block))?;
    }
    guard()?;
    conn.socket.send(route.end())?;
    let mut first = None;
    let result = loop {
        if let Err(e) = guard() {
            break Err(e);
        }
        let ev = match conn.events.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(ev)) => ev,
            Ok(Err(e)) => break Err(e),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break Err("voice_network".into()),
        };
        let done = match reply.event(&ev) {
            Ok(done) => done,
            Err(e) => break Err(e),
        };
        if !reply.bytes.is_empty() && first.is_none() {
            first = Some(sent.elapsed().as_millis());
        }
        if done {
            if first.is_none() {
                break Err("voice_dialog_no_audio".into());
            }
            break Ok(());
        }
    };
    let estimate =
        input.len() as f64 / 960000. * 0.005 + reply.bytes.len() as f64 / 2880000. * 0.018;
    brain::record_budget_spend(root, estimate);
    result?;
    guard()?;
    eprintln!(
        "input_samples={} output_samples={} frames={} first_ms={} turn_ms={} audio_usd_est={:.7}",
        input.len(),
        reply.bytes.len() / 2,
        reply.frames,
        first.unwrap_or_default(),
        sent.elapsed().as_millis(),
        estimate
    );
    Ok(reply)
}

pub(crate) fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let [flag, model, channel] = args else {
        return Err("voice_dialog_args".into());
    };
    if flag != "--model"
        || channel != "--pcm-stdio"
        || std::io::stdin().is_terminal()
        || std::io::stdout().is_terminal()
    {
        return Err("voice_dialog_requires_pipes".into());
    }
    setup(model)?;
    let mut input = Vec::new();
    std::io::stdin()
        .take(IN_LIMIT as u64 + 1)
        .read_to_end(&mut input)
        .map_err(|_| "voice_dialog_input")?;
    let reply = turn(root, model, &pcm(&input)?)?;
    std::io::stdout()
        .write_all(&reply.bytes)
        .map_err(|_| "voice_dialog_output".into())
}

#[test]
fn ordered_audio_and_latched_cancel() {
    let mut out = Reply::default();
    let frame = json!({"serverContent":{"modelTurn":{"parts":[{"inlineData":{"mimeType":"audio/pcm;rate=24000","data":"AQI="}}]},"turnComplete":true,"interactionStatus":"IN_PROGRESS"}});
    assert!(!out.event(&frame).unwrap());
    assert!(!out.event(&frame).unwrap());
    assert_eq!(out.bytes, [1, 2, 1, 2]);
    let finish = json!({"serverContent":{"turnComplete":true},"usageMetadata":{}});
    let generation = json!({"serverContent":{"generationComplete":true}});
    let mut legacy = Reply::default();
    assert!(!legacy.event(&finish).unwrap());
    assert!(!legacy.event(&generation).unwrap());
    assert!(legacy.event(&finish).unwrap());
    assert!(!out.event(&generation).unwrap() && !out.event(&finish).unwrap());
    assert!(out
        .event(&json!({"serverContent":{"turnComplete":true,"interactionStatus":"IDLE"}}))
        .unwrap());
    assert!(out
        .event(&json!({"serverContent":{"interrupted":true}}))
        .is_err());
    assert!(out.event(&frame).is_err() && out.bytes.is_empty());
    assert!(setup("gemini-live/../x").is_err() && setup("gemini-transcribe-live").is_err());
    assert!(pcm(&[0; 3200]).is_err() && pcm(&[1; 3201]).is_err());
    assert!(Reply::default().event(&json!({"serverContent":{"modelTurn":{"parts":[{"inlineData":{"mimeType":"video/jpeg"}}]}}})).is_err());
}

#[test]
#[ignore = "paid official synthetic speech only"]
fn paid_dialog() {
    let model = std::env::var("BP_SYNTHETIC_LIVE_MODEL").unwrap();
    setup(&model).unwrap();
    let root = crate::state::default_state_root();
    let data = bench::sample(&root, "请用中文说一声你好").unwrap();
    let reply = turn(&root, &model, &data).unwrap();
    assert!(reply.frames > 0 && reply.bytes.len() > 4800 && pcm(&reply.bytes).is_ok());
}
