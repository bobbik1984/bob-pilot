//! One TLS WebSocket to a pinned provider. No automatic redirects or retries.
use super::Route;
use serde_json::Value;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{Foundation::GetLastError, Networking::WinHttp::*};

struct Handle(usize);
impl Handle {
    fn ptr(&self) -> *mut c_void {
        self.0 as *mut _
    }
    fn checked(p: *mut c_void) -> Result<Self, String> {
        if p.is_null() {
            Err(error())
        } else {
            Ok(Self(p as usize))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.ptr());
        }
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn error() -> String {
    format!("voice_network_{}", unsafe { GetLastError() })
}
pub(super) struct Socket {
    socket: Handle,
    _connection: Handle,
    _session: Handle,
}

impl Socket {
    pub fn open(route: &Route) -> Result<Self, String> {
        unsafe {
            let host = route
                .origin
                .strip_prefix("https://")
                .ok_or("voice_origin")?;
            let path = if route.google() {
                "/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent"
            } else {
                "/v1/realtime?intent=transcription"
            };
            let header = if route.google() {
                format!("x-goog-api-key: {}\r\n", route.key)
            } else {
                format!("Authorization: Bearer {}\r\n", route.key)
            };
            let session = Handle::checked(WinHttpOpen(
                wide("BobPilot/voice").as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            ))?;
            if WinHttpSetTimeouts(session.ptr(), 4000, 5000, 5000, 12000) == 0 {
                return Err(error());
            }
            let conn = Handle::checked(WinHttpConnect(session.ptr(), wide(host).as_ptr(), 443, 0))?;
            let req = Handle::checked(WinHttpOpenRequest(
                conn.ptr(),
                wide("GET").as_ptr(),
                wide(path).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            let disable = WINHTTP_DISABLE_REDIRECTS;
            if WinHttpSetOption(
                req.ptr(),
                WINHTTP_OPTION_DISABLE_FEATURE,
                (&disable as *const u32).cast(),
                4,
            ) == 0
                || WinHttpSetOption(req.ptr(), WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, null(), 0) == 0
                || WinHttpSendRequest(req.ptr(), wide(&header).as_ptr(), u32::MAX, null(), 0, 0, 0)
                    == 0
                || WinHttpReceiveResponse(req.ptr(), null_mut()) == 0
            {
                return Err(error());
            }
            let mut code = 0u32;
            let mut len = 4;
            if WinHttpQueryHeaders(
                req.ptr(),
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut code as *mut u32).cast(),
                &mut len,
                null_mut(),
            ) == 0
            {
                return Err(error());
            }
            if code != 101 {
                return Err(format!("voice_http_{code}"));
            }
            let socket = Handle::checked(WinHttpWebSocketCompleteUpgrade(req.ptr(), 0))?;
            Ok(Self {
                socket,
                _connection: conn,
                _session: session,
            })
        }
    }
    pub fn send(&self, v: Value) -> Result<(), String> {
        let data = v.to_string();
        let code = unsafe {
            WinHttpWebSocketSend(
                self.socket.ptr(),
                WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE,
                data.as_ptr().cast(),
                data.len() as u32,
            )
        };
        if code == 0 {
            Ok(())
        } else {
            Err(format!("voice_send_{code}"))
        }
    }
    pub fn recv(&self) -> Result<Value, String> {
        let mut bytes = Vec::new();
        loop {
            let mut b = [0u8; 8192];
            let mut count = 0;
            let mut kind = 0;
            let code = unsafe {
                WinHttpWebSocketReceive(
                    self.socket.ptr(),
                    b.as_mut_ptr().cast(),
                    8192,
                    &mut count,
                    &mut kind,
                )
            };
            if code != 0 {
                return Err(format!("voice_receive_{code}"));
            }
            if kind == WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE {
                let mut status = 0;
                let mut size = 0;
                let mut reason = [0u8; 128];
                unsafe {
                    WinHttpWebSocketQueryCloseStatus(
                        self.socket.ptr(),
                        &mut status,
                        reason.as_mut_ptr().cast(),
                        128,
                        &mut size,
                    );
                }
                return Err(format!("voice_closed_{status}"));
            }
            bytes.extend_from_slice(&b[..count as usize]);
            if bytes.len() > 256 * 1024 {
                return Err("voice_frame_limit".into());
            }
            if matches!(
                kind,
                WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE
                    | WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE
            ) {
                return serde_json::from_slice(&bytes).map_err(|_| "voice_protocol".into());
            }
        }
    }
    pub fn shutdown(&self) {
        unsafe {
            WinHttpWebSocketShutdown(self.socket.ptr(), 1000, null(), 0);
        }
    }
}
