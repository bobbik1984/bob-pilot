//! One in-memory frame. Never substitute the covering window for a background target.
use super::{get_window_info, WindowInfo};
use crate::safety::ActionGate;
use std::time::{Duration, Instant};
use windows::{
    core::{factory, Interface},
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::HWND,
        Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::IDXGIDevice},
        System::WinRT::{
            Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop, RoInitialize,
            RoUninitialize, RO_INIT_MULTITHREADED,
        },
    },
};

type Frame = (u32, u32, Vec<u8>, &'static str);
fn same(before: &WindowInfo, after: &WindowInfo) -> bool {
    before.hwnd == after.hwnd
        && before.pid == after.pid
        && before.process_name == after.process_name
        && before.title == after.title
        && before.bbox() == after.bbox()
        && !after.is_minimized
}
fn retry_read(stage: &str, repeated: bool, left: Duration) -> bool {
    stage == "interrupted" && !repeated && left >= Duration::from_millis(900)
}

#[test]
fn only_one_interrupted_read_within_deadline() {
    let enough = Duration::from_millis(901);
    assert!(retry_read("interrupted", false, enough));
    assert!(!retry_read("interrupted", true, enough));
    assert!(!retry_read("denied", false, enough));
    assert!(!retry_read("interrupted", false, Duration::from_millis(899)));
}

pub(crate) fn read(
    win: &WindowInfo,
    gate: &ActionGate,
    roi: (i32, i32, i32, i32),
) -> Result<Frame, String> {
    let check = || {
        let current = get_window_info(Some(win.hwnd)).ok_or("window_not_found")?;
        if !same(win, &current) {
            return Err("window_changed_or_minimized");
        }
        if current.pid == 0
            || current.process_name.is_empty()
            || gate
                .is_privacy_blacklisted(&current.process_name, &current.title)
                .is_some()
        {
            return Err("denied");
        }
        Ok(current)
    };
    check()?;
    let (x, y, w, h) = roi;
    let (l, t, r, b) = win.bbox();
    if w <= 0 || h <= 0 || x < l || y < t || x.saturating_add(w) > r || y.saturating_add(h) > b {
        return Err("invalid_window_crop".into());
    }
    // Only window-bound pixels are admissible. Point samples miss small overlays.
    let deadline = Instant::now() + Duration::from_millis(1800);

    // A bounded queue keeps callers responsive even if the driver stalls.
    struct Request {
        target: WindowInfo,
        deadline: Instant,
        roi: (i32, i32, i32, i32),
        reply: std::sync::mpsc::SyncSender<Result<Vec<u8>, &'static str>>,
    }
    static WORKER: std::sync::OnceLock<std::sync::mpsc::SyncSender<Request>> =
        std::sync::OnceLock::new();
    let worker = WORKER.get_or_init(|| {
        let (jobs, queue) = std::sync::mpsc::sync_channel::<Request>(1);
        let _ = std::thread::Builder::new()
            .name("frame-pipe".into())
            .spawn(move || {
                let mut worker = None;
                loop {
                    let job = match queue.recv_timeout(Duration::from_secs(3)) {
                        Ok(j) => j,
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                            worker = None;
                            continue;
                        }
                        Err(_) => break,
                    };
                    if Instant::now() >= job.deadline {
                        continue;
                    }
                    if worker.is_none() {
                        worker = Worker::start().ok()
                    }
                    let result = worker
                        .as_mut()
                        .ok_or("unavailable")
                        .and_then(|w| w.request(&job.target, job.roi).map_err(|_| "interrupted"));
                    if result.is_err() || worker.as_ref().is_some_and(|w| w.left == 0) {
                        worker = None;
                    }
                    let _ = job.reply.send(result);
                }
            });
        jobs
    });
    // A WGC worker can disappear while changing monitors. One more read
    // may use the original deadline only. A new worker rechecks the gate and stop.
    let mut repeated = false;
    let data = loop {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        worker
            .try_send(Request {
                target: win.clone(),
                deadline,
                roi: (x - l, y - t, w, h),
                reply: tx,
            })
            .map_err(|e| match e {
                std::sync::mpsc::TrySendError::Full(_) => "window_capture_busy",
                std::sync::mpsc::TrySendError::Disconnected(_) => "window_capture_unavailable",
            })?;
        let response = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|e| match e {
                std::sync::mpsc::RecvTimeoutError::Timeout => "window_capture_timeout",
                std::sync::mpsc::RecvTimeoutError::Disconnected => "window_capture_unavailable",
            })?;
        match response {
            Ok(data) => break data,
            Err(stage) if retry_read(stage, repeated, deadline.saturating_duration_since(Instant::now())) => {
                check()?;
                repeated = true;
            }
            Err(stage) => return Err(format!("window_capture_{stage}")),
        }
    };
    check()?;
    Ok((w as u32, h as u32, data, "windows_graphics_capture"))
}

// On Windows 19045 even Close on frame/session/pool leaves two handles
// per WGC session. Bound driver state in a short-lived copy of this EXE.
// Private anonymous pipes only. No persistent capture and no file transport.
use std::io::{self, Read, Write};
const BURST: usize = 24;
struct Worker {
    child: std::process::Child,
    left: usize,
}
impl Worker {
    fn start() -> io::Result<Self> {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        let child = Command::new(std::env::current_exe()?)
            .arg("--frame-worker")
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self { child, left: BURST })
    }
    fn request(&mut self, w: &WindowInfo, roi: (i32, i32, i32, i32)) -> io::Result<Vec<u8>> {
        let len = rgb_len(roi).ok_or(io::ErrorKind::InvalidInput)?;
        let msg = serde_json::to_vec(&(w.hwnd, binding(w), roi))?;
        let pipe = self.child.stdin.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
        pipe.write_all(&(msg.len() as u32).to_le_bytes())?;
        pipe.write_all(&msg)?;
        self.left -= 1;
        let mut bytes = vec![0; len];
        self.child
            .stdout
            .as_mut()
            .ok_or(io::ErrorKind::BrokenPipe)?
            .read_exact(&mut bytes)?;
        Ok(bytes)
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}
fn binding(w: &WindowInfo) -> u64 {
    crate::hitl::hash((w.hwnd, w.pid, &w.process_name, &w.title, w.bbox()))
}
fn rgb_len((x, y, w, h): (i32, i32, i32, i32)) -> Option<usize> {
    if x < 0 || y < 0 || w <= 0 || h <= 0 || w as i64 * h as i64 > 16_777_216 {
        return None;
    }
    Some(w as usize * h as usize * 3)
}
pub(crate) fn serve() -> Option<()> {
    super::ensure_dpi_aware();
    let root=crate::state::default_state_root();
    let ks=crate::safety::KillSwitch::new(&root);
    let (beat, timer) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || loop {
        match timer.recv_timeout(Duration::from_secs(5)) {
            Ok(()) => (),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => std::process::exit(1),
            Err(_) => return,
        }
    });
    unsafe { RoInitialize(RO_INIT_MULTITHREADED).ok()? };
    let mut gpu = None;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let result = (|| {
        for _ in 0..BURST {
            let mut len = [0; 4];
            input.read_exact(&mut len).ok()?;
            let len = u32::from_le_bytes(len) as usize;
            if len > 256 {
                return None;
            }
            let mut msg = vec![0; len];
            input.read_exact(&mut msg).ok()?;
            let (hwnd, key, roi): (isize, u64, (i32, i32, i32, i32)) =
                serde_json::from_slice(&msg).ok()?;
            beat.send(()).ok()?;
            rgb_len(roi)?;
            let gate=ActionGate::from_state_root(&root);
            let w = get_window_info(Some(hwnd))?;
            if ks.is_triggered()||w.is_minimized
                || w.pid == 0
                || w.process_name.is_empty()
                || binding(&w) != key
                || gate
                    .is_privacy_blacklisted(&w.process_name, &w.title)
                    .is_some()
            {
                return None;
            }
            let (l, t, r, b) = w.bbox();
            let size = (r.checked_sub(l)?, b.checked_sub(t)?);
            if roi.0.checked_add(roi.2)? > size.0 || roi.1.checked_add(roi.3)? > size.1 {
                return None;
            }
            let mut stage = "init";
            let pixels = unsafe { capture(hwnd, size, roi, &mut stage, &mut gpu) }?;
            if ks.is_triggered()||!same(&w, &get_window_info(Some(hwnd))?) {
                return None;
            }
            output.write_all(&pixels).ok()?;
            output.flush().ok()?;
            beat.send(()).ok()?;
        }
        Some(())
    })();
    drop(gpu);
    unsafe { RoUninitialize() };
    drop(beat);
    result
}
type Gpu = (ID3D11Device, ID3D11DeviceContext, IDirect3DDevice);
unsafe fn create_device() -> Option<Gpu> {
    let (mut dev, mut ctx) = (None, None);
    D3D11CreateDevice(
        None,
        D3D_DRIVER_TYPE_HARDWARE,
        Default::default(),
        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        None,
        D3D11_SDK_VERSION,
        Some(&mut dev),
        None,
        Some(&mut ctx),
    )
    .ok()?;
    let (dev, ctx) = (dev?, ctx?);
    let dx: IDXGIDevice = dev.cast().ok()?;
    let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dx)
        .ok()?
        .cast()
        .ok()?;
    Some((dev, ctx, device))
}
unsafe fn capture(
    hwnd: isize,
    expected: (i32, i32),
    roi: (i32, i32, i32, i32),
    stage: &mut &'static str,
    gpu: &mut Option<Gpu>,
) -> Option<Vec<u8>> {
    *stage = "unsupported";
    if !GraphicsCaptureSession::IsSupported().ok()? {
        return None;
    }
    *stage = "interop";
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().ok()?;
    let item: GraphicsCaptureItem = interop.CreateForWindow(HWND(hwnd as _)).ok()?;
    *stage = "size";
    let size = item.Size().ok()?;
    let (fw, fh) = (size.Width, size.Height);
    let (ew, eh) = expected;
    if fw <= 0
        || fh <= 0
        || ew <= 0
        || eh <= 0
        || fw as i64 * fh as i64 > 16_777_216
        || ew as i64 * eh as i64 > 16_777_216
    {
        return None;
    }
    let size = windows::Graphics::SizeInt32 {
        Width: fw.max(ew),
        Height: fh.max(eh),
    };
    if size.Width as i64 * size.Height as i64 > 16_777_216 {
        return None;
    }
    *stage = "device";
    if gpu.is_none() {
        *gpu = create_device();
    }
    let (dev, ctx, device) = gpu.as_ref()?;
    *stage = "pool";
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        device,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        1,
        size,
    )
    .ok()?;
    *stage = "session";
    let Ok(session) = pool.CreateCaptureSession(&item) else {
        let _ = pool.Close();
        return None;
    };
    let result = (|| {
        let _ = session.SetIsCursorCaptureEnabled(false);
        *stage = "start";
        session.StartCapture().ok()?;
        let start = Instant::now();
        *stage = "no_frame";
        let frame = loop {
            if let Ok(f) = pool.TryGetNextFrame() {
                break f;
            }
            if start.elapsed() > Duration::from_millis(750) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(12));
        };
        let pixels = (|| {
            *stage = "resize";
            let content = frame.ContentSize().ok()?;
            let (fw, fh) = (content.Width, content.Height);
            if fw <= 0 || fh <= 0 || fw > size.Width || fh > size.Height {
                return None;
            }
            // Some non-client frames include resize borders in WGC but not DWM.
            let mut offset = (0, 0);
            if expected != (fw, fh) {
                use windows_sys::Win32::{
                    Foundation::RECT, UI::WindowsAndMessaging::GetWindowRect,
                };
                let mut outer: RECT = std::mem::zeroed();
                let win = get_window_info(Some(hwnd))?;
                if GetWindowRect(hwnd as _, &mut outer) != 0
                    && (outer.right - outer.left, outer.bottom - outer.top) == (fw, fh)
                    && win.left >= outer.left
                    && win.top >= outer.top
                    && win.left + ew <= outer.right
                    && win.top + eh <= outer.bottom
                {
                    offset = (win.left - outer.left, win.top - outer.top);
                } else if fw.abs_diff(ew) > 4 || fh.abs_diff(eh) > 4 {
                    return None;
                }
            }
            *stage = "surface";
            let access: IDirect3DDxgiInterfaceAccess = frame.Surface().ok()?.cast().ok()?;
            let src: ID3D11Texture2D = access.GetInterface().ok()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            src.GetDesc(&mut desc);
            *stage = "format";
            if desc.Width < fw as u32
                || desc.Height < fh as u32
                || desc.Format != windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM
            {
                return None;
            }
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            *stage = "staging";
            let mut staging = None;
            dev.CreateTexture2D(&desc, None, Some(&mut staging)).ok()?;
            let dst = staging?;
            ctx.CopyResource(&dst, &src);
            *stage = "map";
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&dst, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .ok()?;
            let (x, y, w, h) = roi;
            let pitch = mapped.RowPitch as usize;
            let mut data = Vec::with_capacity((w * h * 3) as usize);
            if !mapped.pData.is_null() && pitch >= desc.Width as usize * 4 {
                // Bound reads to the actual mapped frame including fractional-DPI edge rounding.
                for row in y..y + h {
                    let yy = (row + offset.1).min(fh - 1) as usize;
                    let ptr = mapped.pData.cast::<u8>().add(yy * pitch);
                    let line = std::slice::from_raw_parts(ptr, fw as usize * 4);
                    for col in x..x + w {
                        let xx = (col + offset.0).min(fw - 1) as usize * 4;
                        data.extend_from_slice(&[line[xx + 2], line[xx + 1], line[xx]]);
                    }
                }
            }
            ctx.Unmap(&dst, 0);

            *stage = "empty";
            data.iter().any(|v| *v != 0).then_some(data)
        })();
        let _ = frame.Close();
        pixels
    })();
    let _ = session.Close();
    let _ = pool.Close();
    result
}

#[test]
fn rejects_recycled_minimized_and_resized() {
    let w = WindowInfo {
        hwnd: 4,
        pid: 7,
        process_name: "fixture".into(),
        title: String::new(),
        left: -200,
        top: 0,
        right: 0,
        bottom: 80,
        is_minimized: false,
        is_foreground: false,
        is_elevated: false,
    };
    assert!(same(&w, &w));
    assert!(!same(
        &w,
        &WindowInfo {
            pid: 8,
            ..w.clone()
        }
    ));
    assert!(!same(
        &w,
        &WindowInfo {
            is_minimized: true,
            ..w.clone()
        }
    ));
    assert!(!same(
        &w,
        &WindowInfo {
            right: 1,
            ..w.clone()
        }
    ));
}

use serde_json::{json, Value};
fn recoverable(v: &Value) -> bool {
    matches!(
        v["status"].as_str(),
        Some("uia_timeout" | "uia_slow_blacklisted")
    ) || (v["ok"] == true
        && v["quality_score"].as_f64().is_some_and(|q| q < 0.35)
        && v["value_redacted"] != true)
}

pub(crate) fn recover(v: &mut Value, gate: &ActionGate, max_edge: u32) -> Option<Vec<u8>> {
    if !recoverable(v) {
        return None;
    }
    let win = get_window_info(Some(v["hwnd"].as_i64()? as isize))?;
    if v["pid"] != win.pid || crate::uia_html::is_uia_forbidden_process(&win.process_name) {
        return None;
    }
    let (w, h, rgb, source) = match read(
        &win,
        gate,
        (
            win.left,
            win.top,
            win.right - win.left,
            win.bottom - win.top,
        ),
    ) {
        Ok(f) => f,
        Err(e) => {
            v["capture_error"] = json!(e);
            return None;
        }
    };
    let (w, h, data) = super::downscale_rgb_bilinear(w, h, &rgb, max_edge.clamp(320, 2560));
    let png = super::encode_png_rgb(w, h, &data).ok()?;
    v["uia_status"] = v["status"].clone();
    v["ok"] = json!(true);
    v["status"] = json!("window_image");
    v["capture_source"] = json!(source);
    v["window"] = json!(win);
    v["width"] = json!(w);
    v["height"] = json!(h);
    v["message"]=json!("Use this window image for visible content only. Do not infer hidden messages or repeat writes.");
    Some(png)
}

#[test]
fn only_technical_gaps_can_use_images() {
    for status in [
        "denied",
        "privacy_blacklist",
        "uia_forbidden_process",
        "target_changed",
    ] {
        assert!(!recoverable(&json!({"ok":false,"status":status})))
    }
    assert!(recoverable(&json!({"ok":false,"status":"uia_timeout"})));
    assert!(recoverable(&json!({"ok":true,"quality_score":0.12})));
    assert!(!recoverable(
        &json!({"ok":true,"quality_score":0.12,"value_redacted":true})
    ));
}
