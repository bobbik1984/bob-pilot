//! Pure-Rust native Windows voice input (`winmm.dll` 16kHz PCM16 mono WAV capture
//! with RMS silence auto-endpointing + OpenAI Whisper / Gemini audio transcription).

use crate::brain::{resolve_voice_backend, winhttp_post_bytes, winhttp_post_json, VoiceBackend};
use crate::state::sanitize_text;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// Encodes mono 16-bit PCM samples into a standard RIFF/WAVE file in memory.
pub fn encode_wav_pcm16_mono(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let byte_rate = sample_rate * 2;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36u32.saturating_add(data_bytes)).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

pub fn compute_pcm16_rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
    (sum_sq / samples.len() as f64).sqrt() as f32
}

pub fn build_multipart_wav(boundary: &str, model: &str, wav_bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(wav_bytes.len() + 512);
    let push_field = |buf: &mut Vec<u8>, name: &str, value: &str| {
        buf.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    };
    push_field(&mut body, "model", model);
    push_field(&mut body, "language", "zh");
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"voice.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(wav_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// Input level and endpoint detection for the existing 100 ms WinMM buffers.
/// A tap or a single spike is not evidence that the user dictated anything.
#[derive(Default)]
struct SpeechGate {
    loud: u8,
    quiet: u8,
    heard: bool,
}

impl SpeechGate {
    fn observe(&mut self, rms: f32) -> u8 {
        if rms >= 380.0 {
            self.loud = self.loud.saturating_add(1);
            self.heard |= self.loud >= 2;
        } else {
            self.loud = 0;
        }
        self.quiet = if self.heard && rms < 220.0 {
            self.quiet.saturating_add(1)
        } else {
            0
        };
        match rms as u32 {
            0..=219 => 0,
            220..=379 => 1,
            380..=899 => 2,
            900..=1799 => 3,
            _ => 4,
        }
    }
    fn endpoint(&self, elapsed_secs: u64) -> bool {
        (!self.heard && elapsed_secs >= 5) || self.quiet >= 14
    }
    fn should_transcribe(&self, samples: usize, cancelled: bool) -> bool {
        !cancelled && self.heard && samples >= 4000
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MicAction {
    Start,
    Cancel,
    Finish,
}

pub fn mic_action(recording: bool, heard: bool, transcribing: bool) -> MicAction {
    if transcribing || recording && !heard {
        MicAction::Cancel
    } else if recording {
        MicAction::Finish
    } else {
        MicAction::Start
    }
}

pub fn cue(lang: &str, transcribing: bool, heard: bool) -> &'static str {
    match (lang.starts_with("en"), transcribing, heard) {
        (true, true, _) => "Transcribing · click to cancel",
        (true, false, true) => "Pause to send · Esc cancels",
        (true, false, false) => "Listening · click to cancel",
        (_, true, _) => "正在识别 · 再点取消",
        (_, false, true) => "停顿或再点发送 · Esc 取消",
        (_, false, false) => "正在聆听 · 再点取消",
    }
}

/// Keep raw service errors and possible transcript fragments off the HUD.
pub fn user_error(lang: &str, error: &str) -> String {
    if error.starts_with("voice_") {
        let en=lang.starts_with("en");
        let brief=match (error,en){
            ("voice_unconfigured",true)=>"Configure the selected voice provider or choose batch mode.",
            ("voice_unconfigured",false)=>"请配置所选语音通道，或切换到整段转写。",
            ("voice_timeout",true)=>"No final transcript. Type instead or start a new recording.",
            ("voice_timeout",false)=>"未收到转写终稿，未执行。可以打字或重新录音。",
            ("voice_expired"|"voice_early_end"|"voice_item",true)=>"Speech session ended. No command sent. Type or record again.",
            ("voice_expired"|"voice_early_end"|"voice_item",false)=>"转写会话已失效，未执行。可以打字或重新录音。",
            ("voice_budget",true)=>"Voice budget reached.",
            ("voice_budget",false)=>"已达到语音预算上限。",
            ("voice_limit",true)=>"Recording limit reached. Nothing submitted.",
            ("voice_limit",false)=>"录音达到时长上限，未提交指令。",
            (_,true)=>"Live transcription unavailable. No command sent. Check your connection or choose batch mode.",
            (_,false)=>"实时转写失败，未提交指令。请检查网络或改用整段转写。",
        };
        return brief.into();
    }
    let code = error
        .strip_prefix("WinHTTP request failed (code ")
        .and_then(|e| e.strip_suffix(')'))
        .and_then(|s| s.parse::<u32>().ok());
    let (cn, en) = match code {
        Some(12002) => (
            "语音识别超时，请稍后重试。",
            "Transcription timed out. Try again later.",
        ),
        Some(12007 | 12029 | 12030) => (
            "无法连接语音服务，请检查网络。",
            "Check your connection to the voice service.",
        ),
        Some(_) => (
            "语音服务连接失败，请检查网络。",
            "Could not connect to the voice service.",
        ),
        None if error.contains("HTTP 401") || error.contains("HTTP 403") => (
            "语音服务未授权，请检查模型设置。",
            "Check voice service access in settings.",
        ),
        None if error.contains("HTTP 429") => (
            "语音服务繁忙或额度不足，请稍后重试。",
            "Voice service is busy or out of quota.",
        ),
        None if error.contains("winmm") || error.contains("麦克风") => (
            "麦克风不可用，请检查设备和权限。",
            "Check your microphone and permissions.",
        ),
        None if error.contains("未识别出文字") => (
            "没听清，请再说一次。",
            "No speech recognized. Please try again.",
        ),
        None => (
            "语音识别失败，请稍后重试。",
            "Transcription failed. Please try again.",
        ),
    };
    let text = if lang.starts_with("en") { en } else { cn };
    match code {
        Some(n) => format!("{text} ({n})"),
        None => text.into(),
    }
}

#[cfg(windows)]
mod winmm_rec {
    use super::*;
    use std::ffi::c_void;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
    const WAVE_FORMAT_PCM: u16 = 1;
    const WHDR_DONE: u32 = 0x0000_0001;
    const CALLBACK_NULL: u32 = 0;

    #[repr(C)]
    struct WAVEFORMATEX {
        w_format_tag: u16,
        n_channels: u16,
        n_samples_per_sec: u32,
        n_avg_bytes_per_sec: u32,
        n_block_align: u16,
        w_bits_per_sample: u16,
        cb_size: u16,
    }

    #[repr(C)]
    struct WAVEHDR {
        lp_data: *mut u8,
        dw_buffer_length: u32,
        dw_bytes_recorded: u32,
        dw_user: usize,
        dw_flags: u32,
        dw_loops: u32,
        lp_next: *mut WAVEHDR,
        reserved: usize,
    }

    #[link(name = "winmm")]
    extern "system" {
        fn waveInOpen(
            phwi: *mut *mut c_void,
            u_device_id: u32,
            pwfx: *const WAVEFORMATEX,
            dw_callback: usize,
            dw_instance: usize,
            fdw_open: u32,
        ) -> u32;
        fn waveInPrepareHeader(hwi: *mut c_void, pwh: *mut WAVEHDR, cbwh: u32) -> u32;
        fn waveInUnprepareHeader(hwi: *mut c_void, pwh: *mut WAVEHDR, cbwh: u32) -> u32;
        fn waveInAddBuffer(hwi: *mut c_void, pwh: *mut WAVEHDR, cbwh: u32) -> u32;
        fn waveInStart(hwi: *mut c_void) -> u32;
        fn waveInStop(hwi: *mut c_void) -> u32;
        fn waveInReset(hwi: *mut c_void) -> u32;
        fn waveInClose(hwi: *mut c_void) -> u32;
    }

    /// Records 16kHz mono PCM16 audio from the default Windows microphone with RMS silence
    /// auto-endpointing (stops after 1.4s of silence following detected speech).
    pub fn record_voice_wav(
        stop_flag: &Arc<AtomicBool>,
        cancel_flag: &Arc<AtomicBool>,
        max_secs: u64,
        mut on_level: impl FnMut(u8, bool),
        hold: &AtomicBool,
        mut feed: impl FnMut(&[i16]),
    ) -> Result<Vec<u8>, String> {
        let sample_rate = 16_000u32;
        let chunk_samples = 1_600usize; // 100ms per chunk
        let chunk_bytes = chunk_samples * 2;
        let num_bufs = 4usize;

        let fmt = WAVEFORMATEX {
            w_format_tag: WAVE_FORMAT_PCM,
            n_channels: 1,
            n_samples_per_sec: sample_rate,
            n_avg_bytes_per_sec: sample_rate * 2,
            n_block_align: 2,
            w_bits_per_sample: 16,
            cb_size: 0,
        };

        let mut hwi: *mut c_void = std::ptr::null_mut();
        let open_rc = unsafe { waveInOpen(&mut hwi, WAVE_MAPPER, &fmt, 0, 0, CALLBACK_NULL) };
        if open_rc != 0 || hwi.is_null() {
            return Err(format!("无法打开麦克风 (winmm error {open_rc})"));
        }

        let mut raw_bufs: Vec<Vec<u8>> = (0..num_bufs).map(|_| vec![0u8; chunk_bytes]).collect();
        let mut hdrs: Vec<Box<WAVEHDR>> = raw_bufs
            .iter_mut()
            .map(|b| {
                Box::new(WAVEHDR {
                    lp_data: b.as_mut_ptr(),
                    dw_buffer_length: chunk_bytes as u32,
                    dw_bytes_recorded: 0,
                    dw_user: 0,
                    dw_flags: 0,
                    dw_loops: 0,
                    lp_next: std::ptr::null_mut(),
                    reserved: 0,
                })
            })
            .collect();
        let hdr_size = std::mem::size_of::<WAVEHDR>() as u32;

        unsafe {
            for h in hdrs.iter_mut() {
                waveInPrepareHeader(hwi, h.as_mut(), hdr_size);
                waveInAddBuffer(hwi, h.as_mut(), hdr_size);
            }
            let start_rc = waveInStart(hwi);
            if start_rc != 0 {
                waveInReset(hwi);
                for h in hdrs.iter_mut() {
                    waveInUnprepareHeader(hwi, h.as_mut(), hdr_size);
                }
                waveInClose(hwi);
                return Err(format!("麦克风启动失败 (winmm error {start_rc})"));
            }
        }

        let started = Instant::now();
        let max_dur = Duration::from_secs(max_secs.clamp(3, 60));
        let mut recorded: Vec<i16> = Vec::with_capacity(sample_rate as usize * 8);
        let mut gate = SpeechGate::default();
        let mut last_level = (0, false);
        let mut forwarded=0;
        let mut next_idx = 0usize;

        while started.elapsed() < max_dur {
            if cancel_flag.load(Ordering::Relaxed) {
                break;
            }
            if stop_flag.load(Ordering::Acquire) || (!hold.load(Ordering::Acquire) && gate.endpoint(started.elapsed().as_secs())) {
                break;
            }

            let done = (hdrs[next_idx].dw_flags & WHDR_DONE) != 0;
            if done {
                let nbytes = hdrs[next_idx].dw_bytes_recorded as usize;
                let nsamples = (nbytes / 2).min(chunk_samples);
                if nsamples > 0 {
                    let slice = &raw_bufs[next_idx][..nsamples * 2];
                    let mut chunk = Vec::with_capacity(nsamples);
                    for pair in slice.chunks_exact(2) {
                        chunk.push(i16::from_le_bytes([pair[0], pair[1]]));
                    }
                    let level = gate.observe(compute_pcm16_rms(&chunk));
                    if last_level != (level, gate.heard) {
                        last_level = (level, gate.heard);
                        on_level(level, gate.heard);
                    }
                    recorded.extend_from_slice(&chunk);
                    // No audio upload before actual speech. Retain a short pre-roll.
                    if gate.heard {
                        if forwarded==0 {forwarded=recorded.len().saturating_sub(chunk_samples*5);}
                        for block in recorded[forwarded..].chunks(chunk_samples) { feed(block); }
                        forwarded=recorded.len();
                    }
                }
                // Re-queue buffer for continuous capture.
                hdrs[next_idx].dw_bytes_recorded = 0;
                hdrs[next_idx].dw_flags &= !WHDR_DONE;
                unsafe {
                    waveInAddBuffer(hwi, hdrs[next_idx].as_mut(), hdr_size);
                }
                next_idx = (next_idx + 1) % num_bufs;
            } else {
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        unsafe {
            waveInStop(hwi);
            waveInReset(hwi);
            // Drain the last partial block on key-up before unpreparing the headers.
            if gate.heard && stop_flag.load(Ordering::Acquire) && !cancel_flag.load(Ordering::Acquire) {
                for offset in 0..num_bufs {
                    let i=(next_idx+offset)%num_bufs;
                    let bytes=(hdrs[i].dw_bytes_recorded as usize).min(chunk_bytes);
                    if bytes==0 {break}
                    let tail=raw_bufs[i][..bytes].chunks_exact(2).map(|x|i16::from_le_bytes([x[0],x[1]])).collect::<Vec<_>>();
                    recorded.extend_from_slice(&tail);
                    feed(&tail);
                }
            }
            for h in hdrs.iter_mut() {
                waveInUnprepareHeader(hwi, h.as_mut(), hdr_size);
            }
            waveInClose(hwi);
        }

        if started.elapsed()>=max_dur && hold.load(Ordering::Acquire) {return Err("voice_limit".into())}
        if !gate.should_transcribe(recorded.len(), cancel_flag.load(Ordering::Acquire)) {
            return Err("cancelled".into());
        }
        Ok(encode_wav_pcm16_mono(&recorded, sample_rate))
    }
}

#[cfg(windows)]
pub use winmm_rec::record_voice_wav;

#[cfg(not(windows))]
pub fn record_voice_wav(
    _stop_flag: &Arc<AtomicBool>,
    _cancel_flag: &Arc<AtomicBool>,
    _max_secs: u64,
    _on_level: impl FnMut(u8, bool),
) -> Result<Vec<u8>, String> {
    Err("Native voice capture is Windows-only".to_string())
}

/// Transcribes mono WAV bytes using user-configured OpenAI Whisper or Gemini audio chat endpoint.
pub fn transcribe_wav(state_root: &Path, wav_bytes: &[u8]) -> Result<String, String> {
    match resolve_voice_backend(state_root) {
        VoiceBackend::OpenAi { base_url, model, api_key } => {
            let endpoint = format!("{}/audio/transcriptions", base_url.trim_end_matches('/'));
            let boundary = "----BobPilotVoiceBoundary7f9a";
            let ct = format!("multipart/form-data; boundary={boundary}");
            let body = build_multipart_wav(boundary, &model, wav_bytes);
            let (status, raw) = winhttp_post_bytes(&endpoint, &api_key, &ct, &body, 45_000)?;
            if !(200..300).contains(&status) {
                let snippet: String = sanitize_text(&raw).chars().take(180).collect();
                return Err(format!("语音识别失败 (HTTP {status}): {snippet}"));
            }
            let val: Value =
                serde_json::from_str(&raw).map_err(|e| format!("解析转写结果失败: {e}"))?;
            let text = val
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                return Err("未识别出文字内容。".to_string());
            }
            Ok(text)
        }
        VoiceBackend::Gemini {
            base_url,
            model,
            api_key,
        } => {
            let endpoint = format!("{}/chat/completions", base_url.trim_end_matches('/'));
            let b64 = BASE64.encode(wav_bytes);
            let payload = json!({
                "model": model,
                "messages": [{
                    "role": "user",
                    "content": [
                        { "type": "text", "text": "请精确转写这段语音内容，只输出转写后的纯文本，不要添加任何解释。" },
                        { "type": "input_audio", "input_audio": { "data": b64, "format": "wav" } }
                    ]
                }]
            });
            let (status, raw) = winhttp_post_json(&endpoint, &api_key, &payload, 45_000)?;
            if !(200..300).contains(&status) {
                let snippet: String = sanitize_text(&raw).chars().take(180).collect();
                return Err(format!("Gemini 语音识别失败 (HTTP {status}): {snippet}"));
            }
            let val: Value =
                serde_json::from_str(&raw).map_err(|e| format!("解析转写结果失败: {e}"))?;
            let text = val
                .pointer("/choices/0/message/content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                return Err("未识别出文字内容。".to_string());
            }
            Ok(text)
        }
        VoiceBackend::SystemDictation => Err("system_dictation_only".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_tap_cancel_and_normal_speech_are_distinct() {
        let mut detector = SpeechGate::default();
        assert_eq!(mic_action(false, false, false), MicAction::Start);
        for _ in 0..50 {
            detector.observe(0.0);
        }
        assert!(detector.endpoint(5));
        assert!(!detector.should_transcribe(80_000, false));
        detector.observe(1500.0);
        detector.observe(0.0);
        assert_eq!(mic_action(true, detector.heard, false), MicAction::Cancel);
        assert!(!detector.should_transcribe(48_000, false));
        for _ in 0..3 {
            detector.observe(1300.0);
        }
        assert_eq!(mic_action(true, detector.heard, false), MicAction::Finish);
        assert!(!detector.endpoint(6));
        for _ in 0..14 {
            detector.observe(0.0);
        }
        assert!(detector.endpoint(7));
        assert!(detector.should_transcribe(48_000, false));
        assert!(!detector.should_transcribe(48_000, true));
        assert_eq!(mic_action(false, true, true), MicAction::Cancel);
    }

    #[test]
    fn friendly_voice_errors_hide_raw_responses() {
        let msg = user_error("zh", "WinHTTP request failed (code 12002)");
        assert!(msg.contains("超时") && msg.contains("12002"));
        assert!(!user_error("zh", "WinHTTP request failed (code 10002)").contains("超时"));
        assert!(!user_error("en", "HTTP 401 private sample").contains("private"));
    }

    #[test]
    fn wav_encoder_writes_valid_riff_header_and_size() {
        let samples = vec![0i16, 1000, -1000, 2000];
        let wav = encode_wav_pcm16_mono(&samples, 16_000);
        assert_eq!(wav.len(), 44 + samples.len() * 2);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(
            u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]),
            16_000
        );
    }

    #[test]
    fn pcm16_rms_distinguishes_silence_from_speech() {
        let silence = vec![0i16; 1600];
        let speech = vec![1200i16; 1600];
        assert!(compute_pcm16_rms(&silence) < 1.0);
        assert!(compute_pcm16_rms(&speech) > 1000.0);
    }

    #[test]
    fn multipart_wav_body_contains_fields_and_wav_magic() {
        let wav = encode_wav_pcm16_mono(&[10, 20], 16_000);
        let body = build_multipart_wav("BND123", "whisper-1", &wav);
        let txt = String::from_utf8_lossy(&body);
        assert!(txt.contains("name=\"model\""));
        assert!(txt.contains("whisper-1"));
        assert!(txt.contains("filename=\"voice.wav\""));
        assert!(body.windows(4).any(|w| w == b"RIFF"));
    }
}
