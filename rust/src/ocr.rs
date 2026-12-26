//! Optional Windows OCR for an already privacy-checked crop. No file, cloud
//! service, UIA traversal or extra screen read. OCR text is untrusted data.
use serde_json::{json, Value};

#[cfg(windows)]
fn on_worker(work: impl FnOnce() -> Value + Send + 'static) -> Value {
    use std::sync::{mpsc, OnceLock};
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

    // Keep one MTA alive for the lifetime of OCR. Tearing down the last
    // apartment between requests can leave cached WinRT factories invalid.
    type Job = (Box<dyn FnOnce() -> Value + Send>, mpsc::SyncSender<Value>);
    static WORKER: OnceLock<Option<mpsc::SyncSender<Job>>> = OnceLock::new();
    let Some(worker) = WORKER.get_or_init(|| {
        let (tx, jobs) = mpsc::sync_channel::<Job>(1);
        std::thread::Builder::new()
            .name("local-ocr".into())
            .spawn(move || {
                if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
                    return;
                }
                for (job, reply) in jobs {
                    let _ = reply.send(job());
                }
                unsafe { RoUninitialize() };
            })
            .ok()
            .map(|_| tx)
    }) else {
        return json!({"status":"ocr_unavailable"});
    };

    // A timed-out request still owns the worker until its native call ends.
    // Never queue a second screenshot behind it.
    use std::sync::atomic::{AtomicBool, Ordering};
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return json!({"status":"ocr_busy"});
    }
    let (tx, rx) = mpsc::sync_channel(1);
    let job = move || {
        let result = work();
        BUSY.store(false, Ordering::Release);
        result
    };
    if worker.try_send((Box::new(job), tx)).is_err() {
        BUSY.store(false, Ordering::Release);
        return json!({"status":"ocr_unavailable"});
    }
    match rx.recv_timeout(std::time::Duration::from_millis(2000)) {
        Ok(value) => value,
        Err(mpsc::RecvTimeoutError::Timeout) => json!({"status":"ocr_timeout"}),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            BUSY.store(false, Ordering::Release);
            json!({"status":"ocr_unavailable"})
        }
    }
}

#[cfg(windows)]
fn engine() -> Option<windows::Media::Ocr::OcrEngine> {
    use windows::{Globalization::Language, Media::Ocr::OcrEngine};
    for tag in ["zh-Hans-CN", "zh-CN"] {
        if let Ok(lang) = Language::CreateLanguage(&tag.into()) {
            if let Ok(e) = OcrEngine::TryCreateFromLanguage(&lang) {
                return Some(e);
            }
        }
    }
    OcrEngine::TryCreateFromUserProfileLanguages().ok()
}

#[cfg(windows)]
fn capability(engine: Option<&windows::Media::Ocr::OcrEngine>) -> Value {
    let language = engine
        .and_then(|e| e.RecognizerLanguage().ok())
        .and_then(|l| l.LanguageTag().ok())
        .map(|t| t.to_string_lossy());
    let zh = language.as_deref().is_some_and(|l| l.starts_with("zh-"));
    let mut info = json!({"status":if language.is_some(){"ready"}else{"ocr_unavailable"},"language":language,"chinese":zh});
    if !zh {
        info["hint"]=json!("Windows Settings > Time & language > Language & region > Chinese (Simplified) > Language options > Optical character recognition");
    }
    info
}

pub fn probe() -> Value {
    #[cfg(windows)]
    {
        on_worker(|| capability(engine().as_ref()))
    }
    #[cfg(not(windows))]
    {
        json!({"status":"unsupported"})
    }
}

#[cfg(windows)]
pub fn recognize(w: u32, h: u32, rgb: &[u8]) -> Value {
    recognize_layout(w,h,rgb,false)
}
#[cfg(windows)]
pub(crate) fn recognize_layout(w:u32,h:u32,rgb:&[u8],local_geometry:bool)->Value {
    layout_pass(w,h,rgb,local_geometry,false)
}
#[cfg(windows)]
pub(crate) fn layout_pass(w:u32,h:u32,rgb:&[u8],local_geometry:bool,english:bool)->Value {
    layout_inner(w,h,rgb,local_geometry,english,false)
}

#[cfg(windows)]
pub(crate) fn local_words(w:u32,h:u32,rgb:&[u8],english:bool)->Value {
    layout_inner(w,h,rgb,true,english,true)
}

#[cfg(windows)]
fn layout_inner(w:u32,h:u32,rgb:&[u8],local_geometry:bool,english:bool,extent:bool)->Value {
    use windows::{
        Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
        Storage::Streams::DataWriter,
    };
    let edge=if local_geometry {2880} else {1280};
    if w == 0 || h == 0 || w > edge || h > edge || rgb.len() != w as usize * h as usize * 3 {
        return json!({"status":"invalid_dimensions"});
    }
    let rgb = rgb.to_vec();
    on_worker(move || {
        let engine = if english {
            windows::Globalization::Language::CreateLanguage(&"en-US".into()).ok()
                .and_then(|lang|windows::Media::Ocr::OcrEngine::TryCreateFromLanguage(&lang).ok())
        }else{engine()};
        let mut info = capability(engine.as_ref());
        let Some(engine) = engine else {
            return info;
        };
        let mut boxes=Vec::new();
        let mut recognize = || -> windows::core::Result<String> {
            let pixels: Vec<u8> = rgb
                .chunks_exact(3)
                .flat_map(|p| [p[2], p[1], p[0], 255])
                .collect();
            let writer = DataWriter::new()?;
            writer.WriteBytes(&pixels)?;
            let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
                &writer.DetachBuffer()?,
                BitmapPixelFormat::Bgra8,
                w as i32,
                h as i32,
            )?;
            let result = engine.RecognizeAsync(&bitmap)?.get()?;
            // Keep line boundaries for per-line redaction in the local history.
            let lines=result.Lines()?;
            let mut text=String::new();
            for idx in 0..lines.Size()? {
                if !text.is_empty() {text.push('\n');}
                let line=lines.GetAt(idx)?;
                text.push_str(&line.Text()?.to_string_lossy());
                if local_geometry {
                    let words=line.Words()?;
                    for k in 0..words.Size()? {
                        let word=words.GetAt(k)?;
                        let r=word.BoundingRect()?;
                        if boxes.len()<5000 {
                            let mut box_data=json!([word.Text()?.to_string_lossy(),1000.*r.X/w as f32,1000.*(r.Y+r.Height/2.)/h as f32]);
                            if extent {
                                if let Some(a)=box_data.as_array_mut(){a.extend([json!(1000.*r.Width/w as f32),json!(1000.*r.Height/h as f32)]);}
                            }
                            boxes.push(box_data);
                        }
                    }
                }
            }
            Ok(text)
        };
        match recognize() {
            Ok(text) => {
                if local_geometry {return json!({"words":boxes})}
                let safe = crate::state::sanitize_text(&text);
                info["status"] = json!(if safe.trim().is_empty() {
                    "empty"
                } else {
                    "ok"
                });
                info["text"] = json!(safe.chars().take(3000).collect::<String>());
                info["truncated"] = json!(safe.chars().count() > 3000);
            }
            Err(_) => info["status"] = json!("ocr_failed"),
        }
        info
    })
}

#[cfg(all(test, windows))]
#[test]
fn synthetic_crop_has_bounded_local_result() {
    assert_eq!(recognize(50, 100, &[0; 3])["status"], "invalid_dimensions");
    let result = recognize(320, 80, &vec![255; 320 * 80 * 3]);
    assert!(
        matches!(
            result["status"].as_str(),
            Some("empty" | "ocr_busy" | "ocr_unavailable" | "ocr_timeout")
        ),
        "{:?}",
        result["status"]
    );
    assert!(result["text"].as_str().unwrap_or_default().is_empty());
}

#[cfg(all(test, windows))]
#[test]
fn repeated_capability_probes_share_one_ocr_apartment() {
    // Never require an installed OCR language pack on a test machine.
    for _ in 0..5 {
        let result = probe();
        assert!(matches!(
            result["status"].as_str(),
            Some("ready" | "ocr_busy" | "ocr_unavailable" | "ocr_timeout")
        ));
    }
}
