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
        let mut heard_speech = false;
        let mut silent_chunks = 0usize;
        let mut cancelled = false;
        let mut next_idx = 0usize;

        while started.elapsed() < max_dur {
            if cancel_flag.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            if stop_flag.load(Ordering::Relaxed) {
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
                    let rms = compute_pcm16_rms(&chunk);
                    if rms >= 380.0 {
                        heard_speech = true;
                        silent_chunks = 0;
                    } else if heard_speech && rms < 220.0 {
                        silent_chunks += 1;
                    }
                    recorded.extend_from_slice(&chunk);
                }
                // Re-queue buffer for continuous capture.
                hdrs[next_idx].dw_bytes_recorded = 0;
                hdrs[next_idx].dw_flags &= !WHDR_DONE;
                unsafe {
                    waveInAddBuffer(hwi, hdrs[next_idx].as_mut(), hdr_size);
                }
                next_idx = (next_idx + 1) % num_bufs;

                if heard_speech && silent_chunks >= 14 {
                    break;
                }
            } else {
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        unsafe {
            waveInStop(hwi);
            waveInReset(hwi);
            for h in hdrs.iter_mut() {
                waveInUnprepareHeader(hwi, h.as_mut(), hdr_size);
            }
            waveInClose(hwi);
        }

        if cancelled {
            return Err("cancelled".to_string());
        }
        // Require at least 0.25s of audio to avoid accidental empty clicks.
        if recorded.len() < 4_000 {
            return Err("未检测到有效语音，请靠近麦克风重试。".to_string());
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
) -> Result<Vec<u8>, String> {
    Err("Native voice capture is Windows-only".to_string())
}

/// Transcribes mono WAV bytes using user-configured OpenAI Whisper or Gemini audio chat endpoint.
pub fn transcribe_wav(state_root: &Path, wav_bytes: &[u8]) -> Result<String, String> {
    match resolve_voice_backend(state_root) {
        VoiceBackend::OpenAi { base_url, api_key } => {
            let endpoint = format!("{}/audio/transcriptions", base_url.trim_end_matches('/'));
            let boundary = "----BobPilotVoiceBoundary7f9a";
            let ct = format!("multipart/form-data; boundary={boundary}");
            let body = build_multipart_wav(boundary, "whisper-1", wav_bytes);
            let (status, raw) = winhttp_post_bytes(&endpoint, &api_key, &ct, &body, 45_000)?;
            if !(200..300).contains(&status) {
                let snippet: String = sanitize_text(&raw).chars().take(180).collect();
                return Err(format!("语音识别失败 (HTTP {status}): {snippet}"));
            }
            let val: Value = serde_json::from_str(&raw).map_err(|e| format!("解析转写结果失败: {e}"))?;
            let text = val.get("text").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            if text.is_empty() {
                return Err("未识别出文字内容。".to_string());
            }
            Ok(text)
        }
        VoiceBackend::Gemini { base_url, model, api_key } => {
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
            let val: Value = serde_json::from_str(&raw).map_err(|e| format!("解析转写结果失败: {e}"))?;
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
    fn wav_encoder_writes_valid_riff_header_and_size() {
        let samples = vec![0i16, 1000, -1000, 2000];
        let wav = encode_wav_pcm16_mono(&samples, 16_000);
        assert_eq!(wav.len(), 44 + samples.len() * 2);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]), 16_000);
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
