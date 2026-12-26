//! Task-local WinHTTP handles. No headers, payloads or keys are cached.
use super::ParsedUrl;
use std::{cell::RefCell, ffi::c_void};
use windows_sys::Win32::Networking::WinHttp::*;

struct Handles {
    origin: (String, u16, bool),
    session: *mut c_void,
    connection: *mut c_void,
}

impl Drop for Handles {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.connection);
            WinHttpCloseHandle(self.session);
        }
    }
}

#[derive(Default)]
struct Pool {
    slot: Option<Handles>,
    remaining: i32,
    hits: usize,
}
thread_local! {static POOL:RefCell<Option<Pool>>=const{RefCell::new(None)};}

pub(super) struct Task(Option<Pool>);
impl Task {
    pub fn begin() -> Self {
        Self(POOL.with(|p| p.replace(Some(Pool::default()))))
    }
    pub fn budget(&self, remaining: std::time::Duration) {
        POOL.with(|p| {
            if let Some(pool) = p.borrow_mut().as_mut() {
                pool.remaining = remaining.as_millis().clamp(1, 90000) as i32;
            }
        });
    }
    pub fn hits(&self) -> usize {
        POOL.with(|p| p.borrow().as_ref().map_or(0, |p| p.hits))
    }
}
impl Drop for Task {
    fn drop(&mut self) {
        POOL.with(|p| p.replace(self.0.take()));
    }
}

pub(super) struct Request(Handles, bool);
impl Request {
    pub fn acquire(url: &ParsedUrl, timeout: i32, chat: bool) -> Result<Self, String> {
        let origin = (url.host.clone(), url.port, url.is_https);
        let (cached, timeout) = POOL.with(|p| {
            let mut state = p.borrow_mut();
            let Some(pool) = state.as_mut().filter(|_| chat) else {
                return (None, timeout);
            };
            let hit = pool.slot.take().filter(|h| h.origin == origin);
            pool.hits += usize::from(hit.is_some());
            (
                hit,
                if pool.remaining > 0 {
                    timeout.min(pool.remaining)
                } else {
                    timeout
                },
            )
        });
        let handles = if let Some(hit) = cached {
            hit
        } else {
            let agent: Vec<u16> = "BobPilot/0.2".encode_utf16().chain([0]).collect();
            let host: Vec<u16> = url.host.encode_utf16().chain([0]).collect();
            unsafe {
                let session = WinHttpOpen(
                    agent.as_ptr(),
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                );
                if session.is_null() {
                    return Err("WinHttpOpen failed".into());
                }
                let connection = WinHttpConnect(session, host.as_ptr(), url.port, 0);
                if connection.is_null() {
                    WinHttpCloseHandle(session);
                    return Err("WinHttpConnect failed".into());
                }
                Handles {
                    origin,
                    session,
                    connection,
                }
            }
        };
        if unsafe {
            WinHttpSetTimeouts(
                handles.session,
                timeout.min(15000),
                timeout.min(15000),
                timeout,
                timeout,
            )
        } == 0
        {
            return Err("winhttp_timeout_setup_failed".into());
        }
        Ok(Self(handles, chat))
    }
    pub fn handle(&self) -> *mut c_void {
        self.0.connection
    }
    pub fn recycle(self) {
        if self.1 {
            POOL.with(|p| {
                if let Some(pool) = p.borrow_mut().as_mut() {
                    pool.slot = Some(self.0)
                }
            });
        }
    }
}
