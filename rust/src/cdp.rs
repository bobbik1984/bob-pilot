//! Pure-Rust lightweight loopback-only Chrome DevTools Protocol (CDP) bridge
//! for background web tasks inside persistent `edge_agent_profile` (zero Playwright/Node/new crates).

use crate::safety::ActionGate;
use crate::win32_desktop::{launch_clean_edge, validate_http_url_for_browser};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const DEFAULT_CDP_PORT: u16 = 9222;
const WS_MAGIC_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// Pure-Rust SHA-1 (RFC 3174) for RFC 6455 WebSocket handshake accept key computation.
pub fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

pub fn ws_accept_key(sec_key: &str) -> String {
    let mut combined = String::with_capacity(sec_key.len() + WS_MAGIC_GUID.len());
    combined.push_str(sec_key.trim());
    combined.push_str(WS_MAGIC_GUID);
    BASE64.encode(sha1_digest(combined.as_bytes()))
}

/// Strictly allows ONLY loopback WebSocket URLs (`ws://127.0.0.1:<port>/...` or `ws://localhost:<port>/...`).
pub fn parse_loopback_ws_url(ws_url: &str) -> Result<(String, u16, String), String> {
    let rest = ws_url
        .trim()
        .strip_prefix("ws://")
        .ok_or_else(|| "Only ws:// loopback URLs are allowed".to_string())?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port_str) = host_port
        .rsplit_once(':')
        .ok_or_else(|| "Missing port in WebSocket URL".to_string())?;
    if host != "127.0.0.1" && !host.eq_ignore_ascii_case("localhost") {
        return Err(format!("Non-loopback CDP host rejected: {host}"));
    }
    let port = port_str
        .parse::<u16>()
        .map_err(|_| format!("Invalid port: {port_str}"))?;
    if port == 0 {
        return Err("Port 0 is invalid".to_string());
    }
    Ok((host.to_string(), port, if path.is_empty() { "/".to_string() } else { path.to_string() }))
}

pub fn is_valid_element_id(element_id: &str) -> bool {
    let t = element_id.trim();
    if t.len() < 2 || t.len() > 4 {
        return false;
    }
    let Some(digits) = t.strip_prefix('b') else {
        return false;
    };
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn percent_encode_query(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 2);
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn connect_loopback(port: u16, timeout: Duration) -> Result<TcpStream, String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("CDP connect 127.0.0.1:{port} failed: {e}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    Ok(stream)
}

fn decode_chunked_body(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        let Some(rel_end) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_line = String::from_utf8_lossy(&raw[pos..pos + rel_end]);
        let hex_part = size_line.split(';').next().unwrap_or("").trim();
        let Ok(chunk_len) = usize::from_str_radix(hex_part, 16) else {
            break;
        };
        pos += rel_end + 2;
        if chunk_len == 0 || pos + chunk_len > raw.len() {
            break;
        }
        out.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len;
        if raw.get(pos..pos + 2) == Some(b"\r\n") {
            pos += 2;
        }
    }
    out
}

fn http_loopback(port: u16, method: &str, path: &str) -> Result<(u16, String), String> {
    http_loopback_timed(port, method, path, Duration::from_secs(4))
}

/// Unlike ensure_cdp_ready this never starts a browser or opens a tab.
pub fn work_edge_ready() -> bool {
    match http_loopback_timed(DEFAULT_CDP_PORT, "GET", "/json/version", Duration::from_millis(300)) {
        Ok((200, body)) => is_edge_endpoint(&body, DEFAULT_CDP_PORT),
        _ => false,
    }
}

fn is_edge_endpoint(body: &str, port: u16) -> bool {
    let Ok(info) = serde_json::from_str::<Value>(body) else { return false };
    let browser = info["Browser"].as_str().unwrap_or("");
    let ws = info["webSocketDebuggerUrl"].as_str().unwrap_or("");
    (browser.starts_with("Edg/") || browser.starts_with("Microsoft Edge/"))
        && parse_loopback_ws_url(ws).is_ok_and(|(_, p, path)| p == port && path.starts_with("/devtools/browser/"))
}

fn http_loopback_timed(port: u16, method: &str, path: &str, timeout: Duration) -> Result<(u16, String), String> {
    let mut stream = connect_loopback(port, timeout)?;
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("CDP HTTP write failed: {e}"))?;
    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let Some(hdr_end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return Err("Invalid HTTP response from CDP".to_string());
    };
    let hdr_str = String::from_utf8_lossy(&raw[..hdr_end]);
    let status = hdr_str
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let body_raw = &raw[hdr_end + 4..];
    let is_chunked = hdr_str
        .lines()
        .any(|l| l.to_lowercase().starts_with("transfer-encoding:") && l.to_lowercase().contains("chunked"));
    let body_bytes = if is_chunked {
        decode_chunked_body(body_raw)
    } else {
        body_raw.to_vec()
    };
    Ok((status, String::from_utf8_lossy(&body_bytes).to_string()))
}

/// Encodes a masked RFC 6455 client-to-server frame.
pub fn encode_ws_client_frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x80 | (opcode & 0x0F));
    let len = payload.len();
    if len < 126 {
        frame.push(0x80 | (len as u8));
    } else if len <= u16::MAX as usize {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    for (i, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask[i % 4]);
    }
    frame
}

/// Decodes one RFC 6455 frame from `reader` (returns `(fin, opcode, payload)`).
pub fn read_ws_frame<R: Read>(reader: &mut R) -> Result<(bool, u8, Vec<u8>), String> {
    let mut hdr = [0u8; 2];
    reader
        .read_exact(&mut hdr)
        .map_err(|e| format!("WS header read failed: {e}"))?;
    let fin = (hdr[0] & 0x80) != 0;
    let opcode = hdr[0] & 0x0F;
    let masked = (hdr[1] & 0x80) != 0;
    let len_code = hdr[1] & 0x7F;
    let payload_len: usize = match len_code {
        0..=125 => len_code as usize,
        126 => {
            let mut ext = [0u8; 2];
            reader
                .read_exact(&mut ext)
                .map_err(|e| format!("WS len16 read failed: {e}"))?;
            u16::from_be_bytes(ext) as usize
        }
        _ => {
            let mut ext = [0u8; 8];
            reader
                .read_exact(&mut ext)
                .map_err(|e| format!("WS len64 read failed: {e}"))?;
            let n = u64::from_be_bytes(ext);
            if n > 8 * 1024 * 1024 {
                return Err("WS frame exceeds 8 MiB limit".to_string());
            }
            n as usize
        }
    };
    let mask = if masked {
        let mut m = [0u8; 4];
        reader
            .read_exact(&mut m)
            .map_err(|e| format!("WS mask read failed: {e}"))?;
        Some(m)
    } else {
        None
    };
    let mut payload = vec![0u8; payload_len];
    if payload_len > 0 {
        reader
            .read_exact(&mut payload)
            .map_err(|e| format!("WS payload read failed: {e}"))?;
    }
    if let Some(m) = mask {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= m[i % 4];
        }
    }
    Ok((fin, opcode, payload))
}

struct CdpWsClient {
    stream: TcpStream,
    next_id: u64,
}

impl CdpWsClient {
    fn connect(ws_url: &str) -> Result<Self, String> {
        let (host, port, path) = parse_loopback_ws_url(ws_url)?;
        let mut stream = connect_loopback(port, Duration::from_secs(4))?;
        let nonce_raw = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
            .to_le_bytes();
        let sec_key = BASE64.encode(nonce_raw);
        let expected_accept = ws_accept_key(&sec_key);

        let handshake = format!(
            "GET {path} HTTP/1.1\r\n\
             Host: {host}:{port}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {sec_key}\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n"
        );
        stream
            .write_all(handshake.as_bytes())
            .map_err(|e| format!("WS handshake write failed: {e}"))?;

        let mut hdr_buf = Vec::with_capacity(512);
        let mut byte = [0u8; 1];
        while hdr_buf.len() < 8192 {
            stream
                .read_exact(&mut byte)
                .map_err(|e| format!("WS handshake read failed: {e}"))?;
            hdr_buf.push(byte[0]);
            if hdr_buf.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        let hdr_text = String::from_utf8_lossy(&hdr_buf);
        if !hdr_text.starts_with("HTTP/1.1 101") && !hdr_text.starts_with("HTTP/1.0 101") {
            return Err(format!("WS upgrade rejected: {}", hdr_text.lines().next().unwrap_or("")));
        }
        let got_accept = hdr_text
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                if k.trim().eq_ignore_ascii_case("sec-websocket-accept") {
                    Some(v.trim().to_string())
                } else {
                    None
                }
            })
            .unwrap_or_default();
        if got_accept != expected_accept {
            return Err("WS Sec-WebSocket-Accept mismatch".to_string());
        }
        let _ = stream.set_read_timeout(Some(Duration::from_secs(8)));
        Ok(Self { stream, next_id: 1 })
    }

    fn send_command(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({ "id": id, "method": method, "params": params });
        let bytes = serde_json::to_vec(&msg).map_err(|e| format!("CDP encode: {e}"))?;
        let mask = [0x37u8, 0xFA, 0x21, 0x3D];
        let frame = encode_ws_client_frame(0x1, &bytes, mask);
        self.stream
            .write_all(&frame)
            .map_err(|e| format!("WS send failed: {e}"))?;

        let deadline = Instant::now() + Duration::from_secs(8);
        let mut frag_buf: Vec<u8> = Vec::new();
        while Instant::now() < deadline {
            let (fin, opcode, payload) = read_ws_frame(&mut self.stream)?;
            match opcode {
                0x8 => return Err("CDP WebSocket closed".to_string()),
                0x9 => {
                    let pong = encode_ws_client_frame(0xA, &payload, mask);
                    let _ = self.stream.write_all(&pong);
                    continue;
                }
                0xA => continue,
                0x1 => {
                    frag_buf.clear();
                    frag_buf.extend_from_slice(&payload);
                }
                0x0 => frag_buf.extend_from_slice(&payload),
                _ => continue,
            }
            if !fin {
                continue;
            }
            let val: Value = match serde_json::from_slice(&frag_buf) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if val.get("id").and_then(|v| v.as_u64()) == Some(id) {
                if let Some(err) = val.get("error") {
                    return Err(format!("CDP error: {err}"));
                }
                return Ok(val.get("result").cloned().unwrap_or(Value::Null));
            }
        }
        Err(format!("CDP command {method} timed out"))
    }

    fn eval_value(&mut self, expression: &str) -> Result<Value, String> {
        let res = self.send_command(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "returnByValue": true,
                "awaitPromise": true,
            }),
        )?;
        if let Some(exc) = res.get("exceptionDetails") {
            return Err(format!("JS exception: {exc}"));
        }
        Ok(res
            .get("result")
            .and_then(|r| r.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }
}

fn list_page_targets(port: u16) -> Result<Vec<Value>, String> {
    let (status, body) = http_loopback(port, "GET", "/json/list")?;
    if status != 200 {
        return Err(format!("CDP /json/list returned HTTP {status}"));
    }
    let arr: Vec<Value> = serde_json::from_str(&body)
        .map_err(|e| format!("CDP /json/list parse error: {e}"))?;
    Ok(arr
        .into_iter()
        .filter(|t| {
            t.get("type").and_then(|v| v.as_str()) == Some("page")
                && t.get("webSocketDebuggerUrl").and_then(|v| v.as_str()).is_some()
                && !t
                    .get("url")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .starts_with("devtools://")
        })
        .collect())
}

fn ensure_cdp_ready(state_root: &Path, initial_url: &str, port: u16) -> Result<Vec<Value>, String> {
    if let Ok(targets) = list_page_targets(port) {
        return Ok(targets);
    }
    let launch = launch_clean_edge(state_root, initial_url, port);
    if launch.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(launch
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("Failed to launch persistent work Edge")
            .to_string());
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(250));
        if let Ok(targets) = list_page_targets(port) {
            if !targets.is_empty() {
                return Ok(targets);
            }
        }
    }
    Err("Timed out waiting for work Edge CDP port 127.0.0.1:9222".to_string())
}

fn pick_latest_page_target(port: u16, gate: &ActionGate) -> Result<(String, Value), String> {
    let targets = list_page_targets(port)?;
    let target = targets
        .into_iter()
        .next()
        .ok_or_else(|| "No background page tab available in work Edge".to_string())?;
    let page_url = target.get("url").and_then(|v| v.as_str()).unwrap_or("");
    let page_title = target.get("title").and_then(|v| v.as_str()).unwrap_or("");
    if let Some(reason) = gate
        .is_privacy_blacklisted("msedge.exe", page_url)
        .or_else(|| gate.is_privacy_blacklisted("msedge.exe", page_title))
    {
        return Err(format!("privacy_blacklist: {reason}"));
    }
    let ws = target
        .get("webSocketDebuggerUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Ok((ws, target))
}

pub fn cdp_open_tab(state_root: &Path, url: &str, port: u16, gate: &ActionGate) -> Value {
    let clean_url = match validate_http_url_for_browser(url) {
        Ok(u) => u,
        Err(e) => return crate::receipt::action(json!({ "ok": false, "status": "invalid_url", "message": e })),
    };
    if let Some(reason) = gate.is_privacy_blacklisted("msedge.exe", &clean_url) {
        return crate::receipt::action(json!({ "ok": false, "status": "denied", "message": format!("privacy_blacklist: {reason}") }));
    }
    let existing = match ensure_cdp_ready(state_root, &clean_url, port) {
        Ok(t) => t,
        Err(e) => return crate::receipt::action(json!({ "ok": false, "status": "cdp_unavailable", "message": e })),
    };

    // Open a new background tab (or fall back to Page.navigate on the first existing page).
    let ws_url = {
        let new_path = format!("/json/new?{}", percent_encode_query(&clean_url));
        match http_loopback(port, "PUT", &new_path) {
            Ok((200, body)) => serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v.get("webSocketDebuggerUrl").and_then(|u| u.as_str()).map(str::to_string)),
            _ => None,
        }
        .or_else(|| {
            existing
                .first()
                .and_then(|t| t.get("webSocketDebuggerUrl").and_then(|u| u.as_str()).map(str::to_string))
        })
    };

    let Some(ws) = ws_url else {
        return crate::receipt::action(json!({ "ok": false, "status": "cdp_no_tab", "message": "无法在工作 Edge 中打开后台标签页。" }));
    };
    let mut client = match CdpWsClient::connect(&ws) {
        Ok(c) => c,
        Err(e) => return crate::receipt::action(json!({ "ok": false, "status": "cdp_ws_error", "message": e })),
    };
    let navigation_failed = match client.send_command("Page.navigate", json!({ "url": clean_url })) {
        Ok(reply) => reply.get("errorText").is_some(),
        Err(_) => true,
    };
    let mut navigation_confirmed = false;

    let deadline = Instant::now() + Duration::from_millis(3500);
    let mut meta = json!({ "url": clean_url, "title": "" });
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(250));
        if let Ok(v) = client.eval_value("({ready: document.readyState, url: location.href, title: document.title})") {
            meta = v.clone();
            if v["ready"] == "complete" && v["url"].as_str() == Some(clean_url.as_str()) {
                navigation_confirmed = !navigation_failed;
                break;
            }
        }
    }
    crate::receipt::action(json!({
        "ok": true,
        "status": "ok",
        "navigation_failed": navigation_failed,
        "navigation_confirmed": navigation_confirmed,
        "url": meta.get("url").and_then(|v| v.as_str()).unwrap_or(&clean_url),
        "title": meta.get("title").and_then(|v| v.as_str()).unwrap_or(""),
        "background": true,
    }))
}

pub fn cdp_snapshot(_state_root: &Path, port: u16, gate: &ActionGate) -> Value {
    let (ws, _target) = match pick_latest_page_target(port, gate) {
        Ok(v) => v,
        Err(e) => return json!({
            "ok": false,
            "status": "cdp_unavailable",
            "message": e,
            "hint": "Call pilot_browser_open(url=...) first to launch or attach the persistent work Edge tab.",
        }),
    };
    let mut client = match CdpWsClient::connect(&ws) {
        Ok(c) => c,
        Err(e) => return json!({ "ok": false, "status": "cdp_ws_error", "message": e }),
    };
    let js = r#"(() => {
        const els = Array.from(document.querySelectorAll('a,button,input,textarea,select,[role="button"],[role="link"]'));
        const items = [];
        let idx = 1;
        for (const el of els) {
            if (idx > 60) break;
            const r = el.getBoundingClientRect();
            if (r.width <= 0 || r.height <= 0) continue;
            const bid = 'b' + idx;
            el.setAttribute('data-bob-id', bid);
            const rawText = (el.innerText || el.value || el.getAttribute('aria-label') || el.getAttribute('placeholder') || '').replace(/\s+/g, ' ').trim();
            items.push({
                id: bid,
                tag: el.tagName.toLowerCase(),
                type: (el.getAttribute('type') || '').toLowerCase(),
                text: rawText.slice(0, 80),
                href: el.tagName.toLowerCase() === 'a' ? (el.href || '').slice(0, 140) : ''
            });
            idx++;
        }
        const bodyText = (document.body ? (document.body.innerText || '') : '').replace(/\s+/g, ' ').trim().slice(0, 2500);
        return { url: location.href, title: document.title, text_snippet: bodyText, elements: items };
    })()"#;
    match client.eval_value(js) {
        Ok(val) => {
            let mut out = val;
            if let Some(obj) = out.as_object_mut() {
                obj.insert("ok".into(), json!(true));
                obj.insert("status".into(), json!("ok"));
                obj.insert("background".into(), json!(true));
            }
            out
        }
        Err(e) => json!({ "ok": false, "status": "cdp_eval_error", "message": e }),
    }
}

pub fn cdp_click_element(_state_root: &Path, element_id: &str, port: u16, gate: &ActionGate) -> Value {
    let bid = element_id.trim();
    if !is_valid_element_id(bid) {
        return crate::receipt::action(json!({ "ok": false, "status": "invalid_element_id", "message": "element_id must look like b1..b60" }));
    }
    let (ws, _target) = match pick_latest_page_target(port, gate) {
        Ok(v) => v,
        Err(e) => return crate::receipt::action(json!({ "ok": false, "status": "cdp_unavailable", "message": e })),
    };
    let mut client = match CdpWsClient::connect(&ws) {
        Ok(c) => c,
        Err(e) => return crate::receipt::action(json!({ "ok": false, "status": "cdp_ws_error", "message": e })),
    };
    let id_json = serde_json::to_string(bid).unwrap_or_else(|_| "\"b1\"".into());
    let js = format!(
        r#"(() => {{
            const el = document.querySelector('[data-bob-id=' + {id_json} + ']');
            if (!el) return {{ ok: false, status: 'element_not_found', message: 'Element not found' }};
            const label = (el.innerText || el.value || el.getAttribute('aria-label') || el.getAttribute('title') || '').replace(/\s+/g, ' ').trim();
            const low = label.toLowerCase();
            const risky = ['支付','付款','提交订单','确认支付','删除','发送','send','delete','pay','checkout'];
            if (risky.some(k => label.includes(k) || low.includes(k))) {{
                return {{ ok: false, status: 'requires_human_confirm', message: 'High-risk action blocked: ' + label.slice(0, 60) }};
            }}
            el.scrollIntoView({{ block: 'center', inline: 'nearest' }});
            el.click();
            return {{ ok: true, status: 'ok', clicked_id: {id_json}, text: label.slice(0, 80), background: true }};
        }})()"#
    );
    match client.eval_value(&js) {
        Ok(val) => crate::receipt::action(val),
        Err(e) => crate::receipt::action(json!({ "ok": false, "status": "cdp_eval_error", "message": e })),
    }
}

pub fn cdp_type_element(
    _state_root: &Path,
    element_id: &str,
    text: &str,
    press_enter: bool,
    port: u16,
    gate: &ActionGate,
) -> Value {
    let bid = element_id.trim();
    if !is_valid_element_id(bid) {
        return crate::receipt::action(json!({ "ok": false, "status": "invalid_element_id", "message": "element_id must look like b1..b60" }));
    }
    let (ws, _target) = match pick_latest_page_target(port, gate) {
        Ok(v) => v,
        Err(e) => return crate::receipt::action(json!({ "ok": false, "status": "cdp_unavailable", "message": e })),
    };
    let mut client = match CdpWsClient::connect(&ws) {
        Ok(c) => c,
        Err(e) => return crate::receipt::action(json!({ "ok": false, "status": "cdp_ws_error", "message": e })),
    };
    let clean_text: String = text.chars().take(1000).collect();
    let id_json = serde_json::to_string(bid).unwrap_or_else(|_| "\"b1\"".into());
    let text_json = serde_json::to_string(&clean_text).unwrap_or_else(|_| "\"\"".into());
    let enter_js = if press_enter { "true" } else { "false" };
    let js = format!(
        r#"(() => {{
            const el = document.querySelector('[data-bob-id=' + {id_json} + ']');
            if (!el) return {{ ok: false, status: 'element_not_found', message: 'Element not found' }};
            const t = (el.getAttribute('type') || '').toLowerCase();
            const meta = ((el.getAttribute('name') || '') + ' ' + (el.getAttribute('id') || '') + ' ' + (el.getAttribute('autocomplete') || '')).toLowerCase();
            if (t === 'password' || /(password|passwd|otp|cvv|card|pin)/.test(meta)) {{
                return {{ ok: false, status: 'denied_sensitive_input', message: 'Sensitive credential/payment input is blocked' }};
            }}
            const val = {text_json};
            const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
            const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
            if (setter) setter.call(el, val); else el.value = val;
            el.dispatchEvent(new Event('input', {{ bubbles: true }}));
            el.dispatchEvent(new Event('change', {{ bubbles: true }}));
            if ({enter_js}) {{
                el.dispatchEvent(new KeyboardEvent('keydown', {{ key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }}));
                el.dispatchEvent(new KeyboardEvent('keyup', {{ key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }}));
            }}
            return {{ ok: true, status: 'ok', element_id: {id_json}, char_count: val.length, press_enter: {enter_js}, background: true }};
        }})()"#
    );
    match client.eval_value(&js) {
        Ok(val) => crate::receipt::action(val),
        Err(e) => crate::receipt::action(json!({ "ok": false, "status": "cdp_eval_error", "message": e })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doctor_recognizes_only_a_local_edge_browser_endpoint() {
        let info = json!({"Browser":"Edg/123","webSocketDebuggerUrl":"ws://localhost:9222/devtools/browser/test"});
        let body = info.to_string();
        assert!(is_edge_endpoint(&body, 9222));
        assert!(!is_edge_endpoint(&body, 9223));
        assert!(!is_edge_endpoint(&body.replace("localhost", "external.invalid"), 9222));
        assert!(!is_edge_endpoint(&body.replace("Edg/", "Chrome/"), 9222));
        assert!(!is_edge_endpoint("{}", 9222));
    }
    use std::io::Cursor;

    #[test]
    fn rfc6455_accept_key_matches_spec_vector() {
        assert_eq!(
            ws_accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn parse_loopback_ws_url_accepts_only_local_loopback() {
        let (h, p, path) = parse_loopback_ws_url("ws://127.0.0.1:9222/devtools/page/ABC").unwrap();
        assert_eq!((h.as_str(), p, path.as_str()), ("127.0.0.1", 9222, "/devtools/page/ABC"));
        assert!(parse_loopback_ws_url("ws://localhost:9222/devtools/browser/1").is_ok());
        assert!(parse_loopback_ws_url("ws://example.com:9222/devtools/page/1").is_err());
        assert!(parse_loopback_ws_url("ws://192.168.1.5:9222/devtools/page/1").is_err());
        assert!(parse_loopback_ws_url("wss://127.0.0.1:9222/devtools/page/1").is_err());
    }

    #[test]
    fn ws_frame_roundtrip_small_and_medium_payloads() {
        let mask = [0x12, 0x34, 0x56, 0x78];
        for payload in [b"{\"id\":1}".to_vec(), vec![b'x'; 260]] {
            let encoded = encode_ws_client_frame(0x1, &payload, mask);
            let mut cur = Cursor::new(encoded);
            let (fin, op, decoded) = read_ws_frame(&mut cur).unwrap();
            assert!(fin);
            assert_eq!(op, 0x1);
            assert_eq!(decoded, payload);
        }
    }

    #[test]
    fn element_id_validator_accepts_b1_to_b999_only() {
        assert!(is_valid_element_id("b1"));
        assert!(is_valid_element_id("b60"));
        assert!(!is_valid_element_id(""));
        assert!(!is_valid_element_id("a1"));
        assert!(!is_valid_element_id("b1\" onclick=\"evil()"));
        assert!(!is_valid_element_id("b1234"));
    }
}
