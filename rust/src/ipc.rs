//! DeskDive-inspired single-instance Windows SID-locked Named Pipe daemon & IPC client.

use crate::safety::KillSwitch;
use crate::state::{load_prefs, read_budget_status, save_prefs_patch};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

fn short_hash_str(s: &str) -> String {
    // Simple deterministic FNV-1a 64-bit hash for pipe name scoping (no extra crate needed).
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

#[cfg(windows)]
pub fn current_user_sid_string() -> Result<String, String> {
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err("OpenProcessToken failed".to_string());
        }
        let mut needed: u32 = 0;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed);
        if needed == 0 {
            CloseHandle(token);
            return Err("GetTokenInformation size query failed".to_string());
        }
        let mut buf = vec![0u8; needed as usize];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr() as *mut _,
            needed,
            &mut needed,
        );
        CloseHandle(token);
        if ok == 0 {
            return Err("GetTokenInformation failed".to_string());
        }
        let tu = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_ptr: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(tu.User.Sid, &mut sid_ptr) == 0 || sid_ptr.is_null() {
            return Err("ConvertSidToStringSidW failed".to_string());
        }
        let mut len = 0usize;
        while *sid_ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(sid_ptr, len);
        let sid = String::from_utf16_lossy(slice);
        LocalFree(sid_ptr as _);
        Ok(sid)
    }
}

#[cfg(not(windows))]
pub fn current_user_sid_string() -> Result<String, String> {
    Ok("non-windows".to_string())
}

pub fn pipe_name_for_current_user() -> String {
    let sid = current_user_sid_string().unwrap_or_else(|_| "local".to_string());
    format!(r"\\.\pipe\bob-pilot-daemon-{}", &short_hash_str(&sid)[..12])
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn handle_daemon_command(state_root: &Path, req: &Value) -> Value {
    let cmd = req.get("cmd").and_then(|v| v.as_str()).unwrap_or("");
    let ks = KillSwitch::new(state_root);
    match cmd {
        "ping" => json!({ "ok": true, "pong": true, "pid": std::process::id(), "runtime": "rust" }),
        "status" => {
            let prefs = load_prefs(state_root);
            json!({
                "ok": true,
                "online": true,
                "pid": std::process::id(),
                "runtime": "rust",
                "pipe": pipe_name_for_current_user(),
                "kill_switch": ks.status(),
                "modes": {
                    "control_mode": prefs.control_mode,
                    "resource_mode": prefs.resource_mode,
                },
                "channel_modes": {
                    "browser_mode": prefs.browser_mode,
                    "wechat_mode": prefs.wechat_mode,
                },
                "budget": read_budget_status(state_root),
            })
        }
        "trigger_stop" => {
            let reason = req
                .get("reason")
                .and_then(|v| v.as_str())
                .unwrap_or("daemon_stop");
            match ks.trigger(reason) {
                Ok(st) => json!({ "ok": true, "kill_switch": st }),
                Err(e) => json!({ "ok": false, "error": e }),
            }
        }
        "reset_stop" => match ks.reset() {
            Ok(st) => json!({ "ok": true, "kill_switch": st }),
            Err(e) => json!({ "ok": false, "error": e }),
        },
        "set_modes" => {
            let patch = req.get("patch").and_then(|v| v.as_object()).cloned().unwrap_or_default();
            match save_prefs_patch(state_root, &patch) {
                Ok(prefs) => json!({ "ok": true, "prefs": prefs }),
                Err(e) => json!({ "ok": false, "error": e }),
            }
        }
        _ => json!({ "ok": false, "error": format!("unknown cmd: {cmd}") }),
    }
}

#[cfg(windows)]
pub fn run_daemon(state_root: PathBuf, stop_flag: Arc<AtomicBool>) -> Result<(), String> {
    use std::fs::{self, OpenOptions};
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows_sys::Win32::Storage::FileSystem::{
        LockFileEx, ReadFile, WriteFile, LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY,
        PIPE_ACCESS_DUPLEX,
    };
    use windows_sys::Win32::System::IO::OVERLAPPED;
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    };

    let _ = fs::create_dir_all(&state_root);
    let runtime_lock_path = state_root.join("runtime.lock");
    let lock_file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .open(&runtime_lock_path)
        .map_err(|e| format!("open runtime.lock: {e}"))?;
    let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
    let lock_ok = unsafe {
        LockFileEx(
            lock_file.as_raw_handle() as HANDLE,
            LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
            0,
            1,
            0,
            &mut ov,
        )
    };
    if lock_ok == 0 {
        return Err("BobPilot daemon is already running (runtime.lock held)".to_string());
    }

    let sid = current_user_sid_string()?;
    let sddl = to_wide_null(&format!("D:(A;;GA;;;{sid})"));
    let pipe_name = pipe_name_for_current_user();
    let pipe_w = to_wide_null(&pipe_name);
    eprintln!("[bob-pilot] daemon listening on {pipe_name}");

    while !stop_flag.load(Ordering::Relaxed) {
        unsafe {
            let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
            let sd_ok = ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                std::ptr::null_mut(),
            );
            let mut sa = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: if sd_ok != 0 { sd } else { std::ptr::null_mut() },
                bInheritHandle: 0,
            };
            let hpipe = CreateNamedPipeW(
                pipe_w.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                16,
                65536,
                65536,
                0,
                if sd_ok != 0 { &mut sa } else { std::ptr::null_mut() },
            );
            if sd_ok != 0 && !sd.is_null() {
                LocalFree(sd as _);
            }
            if hpipe == INVALID_HANDLE_VALUE {
                return Err("CreateNamedPipeW failed".to_string());
            }

            let connected = ConnectNamedPipe(hpipe, std::ptr::null_mut()) != 0
                || windows_sys::Win32::Foundation::GetLastError()
                    == windows_sys::Win32::Foundation::ERROR_PIPE_CONNECTED;
            if connected {
                let mut buf = vec![0u8; 65536];
                let mut bytes_read: u32 = 0;
                if ReadFile(
                    hpipe,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                    &mut bytes_read,
                    std::ptr::null_mut(),
                ) != 0
                    && bytes_read > 0
                {
                    let line = String::from_utf8_lossy(&buf[..bytes_read as usize]);
                    let first_line = line.lines().next().unwrap_or("").trim();
                    let resp = match serde_json::from_str::<Value>(first_line) {
                        Ok(req) => handle_daemon_command(&state_root, &req),
                        Err(e) => json!({ "ok": false, "error": format!("invalid json: {e}") }),
                    };
                    let mut out = serde_json::to_vec(&resp).unwrap_or_else(|_| b"{}".to_vec());
                    out.push(b'\n');
                    let mut written: u32 = 0;
                    WriteFile(
                        hpipe,
                        out.as_ptr(),
                        out.len() as u32,
                        &mut written,
                        std::ptr::null_mut(),
                    );
                }
                DisconnectNamedPipe(hpipe);
            }
            CloseHandle(hpipe);
        }
    }
    drop(lock_file);
    Ok(())
}

#[cfg(not(windows))]
pub fn run_daemon(_state_root: PathBuf, _stop_flag: Arc<AtomicBool>) -> Result<(), String> {
    Err("Named Pipe daemon is Windows-only".to_string())
}

#[cfg(windows)]
pub fn send_pipe_request(pipe_name: &str, payload: &Value) -> Result<Value, String> {
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, OPEN_EXISTING,
    };

    let pipe_w = to_wide_null(pipe_name);
    let mut req_bytes = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
    req_bytes.push(b'\n');

    unsafe {
        let h = CreateFileW(
            pipe_w.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            return Err("daemon_offline".to_string());
        }
        let mut written: u32 = 0;
        let w_ok = WriteFile(
            h,
            req_bytes.as_ptr(),
            req_bytes.len() as u32,
            &mut written,
            std::ptr::null_mut(),
        );
        if w_ok == 0 {
            CloseHandle(h);
            return Err("pipe write failed".to_string());
        }
        let mut buf = vec![0u8; 65536];
        let mut read: u32 = 0;
        let r_ok = ReadFile(
            h,
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut read,
            std::ptr::null_mut(),
        );
        CloseHandle(h);
        if r_ok == 0 || read == 0 {
            return Err("pipe read failed".to_string());
        }
        let text = String::from_utf8_lossy(&buf[..read as usize]);
        serde_json::from_str::<Value>(text.trim()).map_err(|e| format!("invalid response: {e}"))
    }
}

#[cfg(not(windows))]
pub fn send_pipe_request(_pipe_name: &str, _payload: &Value) -> Result<Value, String> {
    Err("daemon_offline".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daemon_command_handles_ping_and_stop() {
        let td = tempfile::tempdir().unwrap();
        let ping = handle_daemon_command(td.path(), &json!({ "cmd": "ping" }));
        assert_eq!(ping.get("ok").and_then(|v| v.as_bool()), Some(true));
        let stop = handle_daemon_command(td.path(), &json!({ "cmd": "trigger_stop", "reason": "r1" }));
        assert_eq!(stop["kill_switch"]["triggered"].as_bool(), Some(true));
        let rst = handle_daemon_command(td.path(), &json!({ "cmd": "reset_stop" }));
        assert_eq!(rst["kill_switch"]["triggered"].as_bool(), Some(false));
    }
}
