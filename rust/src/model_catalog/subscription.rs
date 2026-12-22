//! Anonymous, bounded catalog GET, independent of the authenticated model client.
use super::*;
use std::sync::{mpsc, Condvar};
use std::thread;

const LIMIT: Duration = Duration::from_millis(3800);
#[derive(Default)]
struct State {
    running: bool,
    failed: Option<Instant>,
}
type Flight = Arc<(Mutex<State>, Condvar)>;

pub(super) fn refresh(root: &Path, url: &str, wait: bool, fetch: Fetch, manual: bool) -> bool {
    static FLIGHTS: OnceLock<Mutex<BTreeMap<(PathBuf, String), Flight>>> = OnceLock::new();
    let root = root.to_owned();
    let url = url.to_owned();
    let flight = FLIGHTS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry((root.clone(), url.clone()))
        .or_default()
        .clone();
    let mut state = flight.0.lock().unwrap_or_else(|e| e.into_inner());
    if !manual
        && state
            .failed
            .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
    {
        return false;
    }
    if !state.running {
        let done = flight.clone();
        state.running = true;
        let spawn = thread::Builder::new()
            .name("catalog-refresh".into())
            .spawn(move || {
                let (tx, rx) = mpsc::sync_channel(1);
                let addr = url.clone();
                // Enforce one wall-clock budget including DNS, TLS and body transfer.
                // An overdue transport has no access to the cache.
                let _ = thread::Builder::new()
                    .name("catalog-get".into())
                    .spawn(move || {
                        let _ = tx.send(fetch(&addr));
                    });
                let result = rx
                    .recv_timeout(LIMIT)
                    .map_err(|_| "deadline".to_string())
                    .and_then(|r| r)
                    .and_then(|bytes| {
                        decode(&bytes)
                            .and_then(|v| Catalog::parse(v, &root, "cache"))
                            .ok_or_else(|| "invalid JSON or schema".into())
                    })
                    .and_then(|cat| {
                        save_cache(&root, &url, &cat).map_err(|_| "cache write".to_string())
                    });
                let success = result.is_ok();
                if let Err(reason) = result {
                    log(
                        &root,
                        &format!("catalog refresh failed: {reason}; keeping previous cache"),
                    )
                }
                let mut s = done.0.lock().unwrap_or_else(|e| e.into_inner());
                s.failed = (!success).then(Instant::now);
                s.running = false;
                done.1.notify_all();
            });
        if spawn.is_err() {
            state.running = false;
            state.failed = Some(Instant::now());
            return false;
        }
    }
    if wait {
        let result = flight
            .1
            .wait_timeout_while(state, LIMIT, |state| state.running);
        return result.is_ok_and(|(s, _)| !s.running && s.failed.is_none());
    }
    false
}

#[cfg(windows)]
pub(super) fn get(url: &str) -> Result<Vec<u8>, String> {
    let mut status = 0;
    request(url, &mut status).ok_or_else(|| match status {
        0 => "WinHTTP transport".into(),
        200 => "body size or transfer".into(),
        code => format!("HTTP {code}"),
    })
}

#[cfg(windows)]
fn request(url: &str, code: &mut u32) -> Option<Vec<u8>> {
    use std::{ffi::c_void, ptr::null};
    use windows_sys::Win32::Networking::WinHttp::*;
    struct Handle(*mut c_void);
    impl Handle {
        fn new(h: *mut c_void) -> Option<Self> {
            if h.is_null() {
                None
            } else {
                Some(Self(h))
            }
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
    let p = crate::brain::parse_http_url(url).ok()?;
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let start = Instant::now();
    unsafe {
        let session = Handle::new(WinHttpOpen(
            wide("BobPilot/1.0 (model catalog)").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 1500, 2500, 2000, 3500) == 0 {
            return None;
        }
        let conn = Handle::new(WinHttpConnect(session.0, wide(&p.host).as_ptr(), p.port, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            conn.0,
            wide("GET").as_ptr(),
            wide(&p.path).as_ptr(),
            null(),
            null(),
            null(),
            if p.is_https { WINHTTP_FLAG_SECURE } else { 0 },
        ))?;
        let disabled: u32 =
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            &disabled as *const _ as _,
            4,
        ) == 0
            || WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0
        {
            return None;
        }
        let mut status = 0u32;
        let mut n = 4u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            &mut status as *mut _ as _,
            &mut n,
            std::ptr::null_mut(),
        ) == 0
        {
            return None;
        }
        *code = status;
        if status != 200 {
            return None;
        }
        let mut out = Vec::new();
        let mut chunk = [0u8; 8192];
        while start.elapsed() < LIMIT {
            if WinHttpReadData(req.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut n) == 0 {
                return None;
            }
            if n == 0 {
                return Some(out);
            }
            if out.len() + n as usize > MAX_BYTES {
                return None;
            }
            out.extend_from_slice(&chunk[..n as usize]);
        }
        None
    }
}

#[cfg(not(windows))]
pub(super) fn get(_: &str) -> Result<Vec<u8>, String> {
    Err("transport not available".into())
}
