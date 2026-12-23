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
    Ok((
        host.to_string(),
        port,
        if path.is_empty() {
            "/".to_string()
        } else {
            path.to_string()
        },
    ))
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

pub(crate) fn percent_encode_query(raw: &str) -> String {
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

// Edge can keep its HTTP socket open even after sending the full JSON.
// Use the declared frame boundaries, never EOF or timeout as a JSON delimiter.
fn read_cdp_response(stream: impl Read) -> Result<(u16, String), String> {
    use std::io::{BufRead, BufReader};
    const LIMIT: usize = 8 * 1024 * 1024;
    let mut reader = BufReader::new(stream.take((LIMIT + 65536) as u64));
    let mut line = String::new();
    let mut read_line = |r: &mut BufReader<std::io::Take<_>>| -> Result<String, String> {
        line.clear();
        if r.read_line(&mut line).map_err(|_| "Invalid CDP header")? == 0 || line.len() > 8192 {
            return Err("Truncated CDP header".into());
        }
        Ok(line.trim_end().to_owned())
    };
    let status = read_line(&mut reader)?
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<u16>().ok())
        .ok_or("Bad HTTP status")?;
    let mut length = None;
    let mut chunked = false;
    for n in 0..=128 {
        let header = read_line(&mut reader)?;
        if header.is_empty() {
            break;
        }
        if n == 128 {
            return Err("Too many CDP headers".into());
        }
        if let Some((key, val)) = header.split_once(':') {
            if key.eq_ignore_ascii_case("content-length") {
                length = Some(
                    val.trim()
                        .parse::<usize>()
                        .map_err(|_| "Bad content length")?,
                );
            } else if key.eq_ignore_ascii_case("transfer-encoding") {
                chunked = val.to_ascii_lowercase().contains("chunked");
            }
        }
    }
    let mut body = Vec::new();
    if chunked || length.is_some() {
        loop {
            let count = if chunked {
                let chunk = read_line(&mut reader)?;
                usize::from_str_radix(chunk.split(';').next().unwrap_or("").trim(), 16)
                    .map_err(|_| "Bad chunk size")?
            } else {
                length.unwrap_or(0)
            };
            if count == 0 {
                break;
            }
            if count > LIMIT - body.len() {
                return Err("CDP response too large".into());
            }
            let pos = body.len();
            body.resize(pos + count, 0);
            reader
                .read_exact(&mut body[pos..])
                .map_err(|_| "Incomplete CDP response")?;
            if !chunked {
                break;
            }
            if !read_line(&mut reader)?.is_empty() {
                return Err("Invalid chunk delimiter".into());
            }
        }
    } else {
        reader
            .read_to_end(&mut body)
            .map_err(|_| "Incomplete CDP response")?;
        if body.len() > LIMIT {
            return Err("CDP response too large".into());
        }
    }
    Ok((status, String::from_utf8_lossy(&body).into_owned()))
}

fn http_loopback(port: u16, method: &str, path: &str) -> Result<(u16, String), String> {
    http_loopback_timed(port, method, path, Duration::from_secs(4))
}

/// Unlike ensure_cdp_ready this never starts a browser or opens a tab.
pub fn work_edge_ready() -> bool {
    edge_ready_at(DEFAULT_CDP_PORT)
}

fn edge_ready_at(port: u16) -> bool {
    match http_loopback_timed(port, "GET", "/json/version", Duration::from_millis(300)) {
        Ok((200, body)) => is_edge_endpoint(&body, port),
        _ => false,
    }
}

fn is_edge_endpoint(body: &str, port: u16) -> bool {
    let Ok(info) = serde_json::from_str::<Value>(body) else {
        return false;
    };
    let browser = info["Browser"].as_str().unwrap_or("");
    let ws = info["webSocketDebuggerUrl"].as_str().unwrap_or("");
    (browser.starts_with("Edg/") || browser.starts_with("Microsoft Edge/"))
        && parse_loopback_ws_url(ws)
            .is_ok_and(|(_, p, path)| p == port && path.starts_with("/devtools/browser/"))
}

fn http_loopback_timed(
    port: u16,
    method: &str,
    path: &str,
    timeout: Duration,
) -> Result<(u16, String), String> {
    let mut stream = connect_loopback(port, timeout)?;
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("CDP HTTP write failed: {e}"))?;
    read_cdp_response(stream)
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
            return Err(format!(
                "WS upgrade rejected: {}",
                hdr_text.lines().next().unwrap_or("")
            ));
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
    let arr: Vec<Value> =
        serde_json::from_str(&body).map_err(|e| format!("CDP /json/list parse error: {e}"))?;
    Ok(arr
        .into_iter()
        .filter(|t| {
            t.get("type").and_then(|v| v.as_str()) == Some("page")
                && t.get("webSocketDebuggerUrl")
                    .and_then(|v| v.as_str())
                    .is_some()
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

// Evaluate on the bound target only. Secret controls never enter the value branch.
// Fingerprints stay in process and never become part of a page/tool response.
const HANDOFF_JS: &str = r#"(()=>{
 const visible=e=>e.getClientRects().length>0&&getComputedStyle(e).visibility!=='hidden';
 const digest=s=>{let a=2166136261,b=5381;for(const c of s){a=Math.imul(a^c.codePointAt(0),16777619);b=Math.imul(b,33)^c.codePointAt(0)}return (a>>>0)+'-'+(b>>>0)};
 const fields=[],keys={},statusOnly=false;
 const secret=e=>/password|passwd|passcode|otp|cvv|captcha|one.time|verification.code|验证码|校验码|密码|动态码|(^|\W)pin(\W|$)/i.test([e.type,e.id,e.name,e.autocomplete,e.placeholder,e.getAttribute('aria-label'),e.labels?.[0]?.innerText].join(' '));
 const dialogs=[...document.querySelectorAll('dialog[open],[aria-modal=true],[role=alertdialog],[role=dialog]')].filter(visible);
 const nodes=[...document.querySelectorAll('a,button,input,textarea,select,[role="button"],[role="link"]')].filter(visible);
 const loginText=s=>/(?:登录|登陆|\bsign[ -]?in\b|\blog[ -]?in\b)/i.test(s||'');
 const login=/(^|\/)(login|signin|sign-in|log-in)([./]|$)/i.test(location.pathname+location.hash.replace(/^#/,'/'))
    || dialogs.some(d=>[...d.childNodes].some(n=>n.nodeType===3&&loginText(n.textContent))
          ||loginText(d.getAttribute('aria-label'))||loginText(d.querySelector('h1,h2,h3,[role=heading],legend')?.textContent)
          || [...d.querySelectorAll('button,[type=submit]')].some(b=>visible(b)&&loginText(b.textContent)))
    || [...document.querySelectorAll('h1,h2,[role=heading]')].some(e=>visible(e)&&/^(请先登录|请扫码登录|登录后继续|请登录后查看|sign in to continue|login required)[。.!！]?$/i.test(e.textContent.trim()))
    || nodes.some(e=>e.matches('input[type=password]:not([autocomplete=new-password]),input[autocomplete=current-password]'))
    || /^(登录|登陆|扫码登录|账号登录|用户登录|sign in|log in|login)(\s|$|[|—-])/i.test(document.title.trim());
 let sensitive=login||/(^|\/)(captcha|verify)(\/|$)/i.test(location.pathname);
 let blocked=[...document.querySelectorAll('dialog[open],[aria-modal=true],[role=alertdialog],:user-invalid,[aria-invalid=true]')].some(visible);
 for (const [i,e] of nodes.entries()){
    if(!e.matches('input,textarea,select'))continue;
    if(secret(e)){sensitive=true;continue}
    if(statusOnly||login||e.type==='hidden'||e.type==='file')continue;
    const k=digest([e.tagName,e.type,e.id||e.name||e.autocomplete||e.placeholder||i].join('|'));
    keys['b'+(i+1)]=k;
    fields.push([k,digest(e.type==='checkbox'||e.type==='radio'?String(e.checked):e.value)]);
 }
 return {blocked:blocked||sensitive,sensitive,login,fields,keys,origin:digest(location.origin),page:digest(location.href)};
})()"#;

fn read_frame(client: &mut CdpWsClient) -> Option<(crate::hitl::Frame, Value)> {
    use crate::hitl::{hash, Frame};
    let data = client.eval_value(HANDOFF_JS).ok()?;
    let mut f = Frame {
        blocked: data["blocked"].as_bool()?,
        sensitive: data["sensitive"].as_bool()?,
        login: data["login"].as_bool()?,
        origin: hash(data["origin"].as_str()?),
        page: hash(data["page"].as_str()?),
        ..Default::default()
    };
    for pair in data["fields"].as_array()? {
        let key = pair[0].as_str()?.to_owned();
        let prev = f.fields.get(&key).copied();
        f.fields.insert(key, hash((prev, pair[1].as_str()?)));
    }
    Some((f, data["keys"].clone()))
}

pub fn handoff_frame(
    port: u16,
    id: &str,
    gate: &ActionGate,
    status_only: bool,
) -> Option<crate::hitl::Frame> {
    let target = list_page_targets(port)
        .ok()?
        .into_iter()
        .find(|v| v["id"] == id)?;
    if ["url", "title"].iter().any(|k| {
        gate.is_privacy_blacklisted("msedge.exe", target[*k].as_str().unwrap_or(""))
            .is_some()
    }) {
        return Some(crate::hitl::Frame {
            blocked: true,
            sensitive: true,
            ..Default::default()
        });
    }
    let ws = target["webSocketDebuggerUrl"].as_str()?;
    let (_, p, path) = parse_loopback_ws_url(ws).ok()?;
    if p != port || path != format!("/devtools/page/{id}") {
        return None;
    }
    let mut client = CdpWsClient::connect(ws).ok()?;
    if status_only {
        let status = client
            .eval_value(&HANDOFF_JS.replace("statusOnly=false", "statusOnly=true"))
            .ok()?;
        return Some(crate::hitl::Frame {
            blocked: status["blocked"].as_bool()?,
            origin: crate::hitl::hash(status["origin"].as_str()?),
            ..Default::default()
        });
    }
    read_frame(&mut client).map(|x| x.0)
}
fn watch_page(
    client: &mut CdpWsClient,
    port: u16,
    id: &str,
    write: Option<(&str, bool)>,
) -> Option<Value> {
    use crate::hitl::{current, reject, Surface};
    let task = current()?;
    let surface = Surface::Web(port, id.to_owned());
    if !task.allow_surface(&surface) {
        return Some(reject("target_changed"));
    }
    if let Some(reason) = task.blocked() {
        return Some(reject(reason));
    }
    let Some((frame, keys)) = read_frame(client) else {
        return Some(reject("anchor_unavailable"));
    };
    task.watch(surface.clone(), &frame);
    if frame.blocked {
        return Some(reject("WAITING_FOR_HUMAN"));
    }
    if let Some((bid, typing)) = write {
        if task.checked(&surface)
            && (typing || keys[bid].is_string())
            && keys[bid].as_str().is_none_or(|k| task.locked(&surface, k))
        {
            return Some(reject("HUMAN_EDITED"));
        }
        if !typing && task.no_submit() {
            return Some(reject("replay_blocked"));
        }
    }
    None
}

fn pick_latest_page_target(port: u16, gate: &ActionGate) -> Result<(String, Value), String> {
    let targets = list_page_targets(port)?;
    let pin = crate::hitl::current().and_then(|t| t.web_target());
    let target = targets
        .into_iter()
        .find(|v| {
            pin.as_ref()
                .is_none_or(|(p, id)| *p == port && v["id"] == *id)
        })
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
        Err(e) => {
            return crate::receipt::action(
                json!({ "ok": false, "status": "invalid_url", "message": e }),
            )
        }
    };
    if let Some(reason) = gate.is_privacy_blacklisted("msedge.exe", &clean_url) {
        return crate::receipt::action(
            json!({ "ok": false, "status": "denied", "message": format!("privacy_blacklist: {reason}") }),
        );
    }
    let existing = match ensure_cdp_ready(state_root, &clean_url, port) {
        Ok(t) => t,
        Err(e) => {
            return crate::receipt::action(
                json!({ "ok": false, "status": "cdp_unavailable", "message": e }),
            )
        }
    };

    // Open a new background tab (or fall back to Page.navigate on the first existing page).
    let ws_url = {
        let new_path = format!("/json/new?{}", percent_encode_query(&clean_url));
        match http_loopback(port, "PUT", &new_path) {
            Ok((200, body)) => serde_json::from_str::<Value>(&body).ok().and_then(|v| {
                v.get("webSocketDebuggerUrl")
                    .and_then(|u| u.as_str())
                    .map(str::to_string)
            }),
            _ => None,
        }
        .or_else(|| {
            existing.first().and_then(|t| {
                t.get("webSocketDebuggerUrl")
                    .and_then(|u| u.as_str())
                    .map(str::to_string)
            })
        })
    };

    let Some(ws) = ws_url else {
        return crate::receipt::action(
            json!({ "ok": false, "status": "cdp_no_tab", "message": "无法在工作 Edge 中打开后台标签页。" }),
        );
    };
    let mut client = match CdpWsClient::connect(&ws) {
        Ok(c) => c,
        Err(e) => {
            return crate::receipt::action(
                json!({ "ok": false, "status": "cdp_ws_error", "message": e }),
            )
        }
    };
    let navigation_failed = match client.send_command("Page.navigate", json!({ "url": clean_url }))
    {
        Ok(reply) => reply.get("errorText").is_some(),
        Err(_) => true,
    };
    let mut navigation_confirmed = false;

    let deadline = Instant::now() + Duration::from_millis(3500);
    let mut meta = json!({ "url": clean_url, "title": "" });
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(250));
        if let Ok(v) = client
            .eval_value("({ready: document.readyState, url: location.href, title: document.title})")
        {
            meta = v.clone();
            if v["ready"] == "complete" && v["url"].as_str() == Some(clean_url.as_str()) {
                navigation_confirmed = !navigation_failed;
                break;
            }
        }
    }
    if let Some(id) = ws.rsplit('/').next() {
        if let Some(v) = watch_page(&mut client, port, id, None) {
            return v;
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

/// One observation per stdio connection or independent HUD turn. Keep the actual
/// tab socket and remote node references. Never look up b1 in the current tab.
#[derive(Default)]
pub struct ObservedPage(
    Option<BoundView>,
    pub(crate) crate::traversal::Scan,
    std::collections::HashSet<u64>,
);

struct BoundView {
    client: CdpWsClient,
    object: String,
    target: String,
    port: u16,
    url: String,
}

fn mask_values(view: &mut Value, resumed: bool) {
    let mut any = false;
    if let Some(items) = view["elements"].as_array_mut() {
        for item in items {
            let hidden = item["value_redacted"] == true
                || resumed && (item["tag"] == "input" || item["tag"] == "textarea");
            if hidden {
                item["text"] = json!("");
                item["value_redacted"] = json!(true);
                any = true;
            }
        }
    }
    view["value_redacted"] = json!(any);
}

#[test]
fn masked_field_is_not_evidence_of_empty_input() {
    let mut v = json!({"elements":[{"tag":"input","text":"fixture"},
        {"tag":"textarea","text":""},{"tag":"button","text":"ok"}]});
    mask_values(&mut v, false);
    assert_eq!(v["value_redacted"], false);
    mask_values(&mut v, true);
    assert_eq!(v["elements"][0]["text"], "");
    assert_eq!(v["elements"][1]["value_redacted"], true);
    assert_eq!(v["elements"][2]["text"], "ok");
    assert_eq!(v["value_redacted"], true);
}

fn need_snapshot() -> Value {
    crate::receipt::action(json!({"ok":false,"status":"target_changed",
        "hint":"Observe the intended tab again before acting."}))
}

impl ObservedPage {
    pub fn clear(&mut self) {
        self.0 = None;
    }

    pub fn observe(&mut self, port: u16, gate: &ActionGate, args: &Value) -> Value {
        use crate::hitl::hash;
        let mut view = self.snapshot(port, gate);
        let Some(mode) = args["scan"].as_str() else {
            return view;
        };
        let Some(bound) = self.0.as_mut() else {
            return view;
        };
        let data=bound.client.send_command("Runtime.callFunctionOn",json!({
            "objectId":bound.object,"functionDeclaration":include_str!("cdp_list.js"),
            "arguments":[{"value":args["container_id"].as_str().unwrap_or("")}],"returnByValue":true
        }));
        let v = data
            .ok()
            .map(|mut d| d["result"]["value"].take())
            .unwrap_or_default();
        let Some(items) = v["rows"].as_array() else {
            self.clear();
            self.1 = Default::default();
            let reason = match v["reason"].as_str() {
                Some("loading") => "loading",
                Some("ambiguous_identity") => "ambiguous_identity",
                _ => "select_one_list",
            };
            view["scan"] = json!({"complete":false,"can_advance":false,"reason":reason});
            view["task_summary"] = json!({"next":"relocate","complete":false});
            return view;
        };
        let scope = hash((port, &bound.target, &bound.url, v["scope"].to_string()));
        let ids = v["inventory"]
            .as_array()
            .map(|a| a.iter().map(|s| hash(s.as_str().unwrap_or(""))).collect());
        let rows = items
            .iter()
            .map(|item| {
                let id = item["key"].as_str().unwrap_or("");
                crate::traversal::Row {
                    key: hash(id),
                    strong: !id.is_empty(),
                    control: item["control"].clone(),
                }
            })
            .collect();
        view["scan"] = self.1.observe(mode, scope, ids, rows, v["end"] == true);
        view["task_summary"] = if self.1.summary.is_null() {
            json!({"next":"relocate","complete":false})
        } else {
            self.1.summary.clone()
        };
        if matches!(
            view["scan"]["reason"].as_str(),
            Some("ambiguous_identity" | "rescan_required")
        ) {
            self.clear()
        }
        view
    }
    pub fn advance(&mut self, port: u16, gate: &ActionGate, target: Option<&str>) -> Value {
        if let Some(err) = gate
            .check_control_mode("web_bg_click")
            .or_else(|| gate.check_browser_mode("web_bg_click"))
        {
            return crate::receipt::action(err);
        }
        if !self.1.active() || self.1.summary["can_advance"] != true {
            return need_snapshot();
        }
        let Some(mut b) = self.0.take() else {
            return need_snapshot();
        };
        if b.port != port || target != Some(b.target.as_str()) {
            return need_snapshot();
        }
        if let Some(v) = watch_page(&mut b.client, port, &b.target, None) {
            return v;
        }
        let result=b.client.send_command("Runtime.callFunctionOn",json!({
            "objectId":b.object,"functionDeclaration":"function(){return this.advance?.()}","returnByValue":true
        }));
        match result {
            Ok(mut v) if v["result"]["value"].is_object() => {
                crate::receipt::action(v["result"]["value"].take())
            }
            _ => need_snapshot(),
        }
    }
    fn snapshot(&mut self, port: u16, gate: &ActionGate) -> Value {
        self.clear();
        let (ws, target) = match pick_latest_page_target(port, gate) {
            Ok(v) => v,
            Err(e) => {
                return json!({"ok":false,"status":"cdp_unavailable","message":e,
                "hint":"Open the work Edge tab before observing."})
            }
        };
        let Some(id) = target["id"].as_str().filter(|id| !id.is_empty()) else {
            return need_snapshot();
        };
        if !parse_loopback_ws_url(&ws)
            .is_ok_and(|(_, p, path)| p == port && path == format!("/devtools/page/{id}"))
        {
            return need_snapshot();
        }
        let Ok(mut client) = CdpWsClient::connect(&ws) else {
            return json!({"ok":false,"status":"cdp_ws_error"});
        };
        if let Some(v) = watch_page(&mut client, port, id, None) {
            return v;
        }
        // Build a view and a private list together. Do not add attributes to
        // the document or return the remote object ID to an MCP caller.
        let snapshot = r#"(() => {
            const nodes=[], items=[];
            const rowId=e=>{const r=e.closest('[role=listitem],[role=option],[role=row],li,tr');return r?.dataset.id||r?.dataset.key||r?.id||''};
            const identity=e=>[rowId(e),e.tagName,e.id,e.type,e.name,e.href,e.placeholder,e.getAttribute('aria-label'),
                e.getAttribute('role'),e.matches('button,a,[role=button],[role=link]')?e.innerText:''].join('\n');
            for(const el of document.querySelectorAll('a,button,input,textarea,select,[role="button"],[role="link"]')){
                if(items.length>=60)break;
                const r=el.getBoundingClientRect();
                if(!r.width || !r.height || getComputedStyle(el).visibility!=='visible')continue;
                const id='b'+(items.length+1);
                const secret=el.type==='password'||/password|passwd|passcode|otp|captcha|验证码|密码|校验码|cvv|card|pin|one-time-code/i.test([el.id,el.name,el.autocomplete].join(' '));
                const text=secret?'':(el.innerText||el.value||el.getAttribute('aria-label')||el.placeholder||'').replace(/\s+/g,' ').trim();
                items.push({id,value_redacted:secret,tag:el.tagName.toLowerCase(),type:(el.getAttribute('type')||'').toLowerCase(),
                    text:text.slice(0,80),href:el.tagName==='A'?(el.href||'').slice(0,140):''});
                nodes.push({el,key:identity(el),submit:el.type==='submit'&&!!el.form});
            }
            const view={url:location.href,title:document.title,elements:items,
                text_snippet:(document.body?.innerText||'').replace(/\s+/g,' ').trim().slice(0,2500)};
            return {nodes,identity,view};
        })()"#;
        let result = client.send_command(
            "Runtime.evaluate",
            json!({"expression":snapshot,"returnByValue":false}),
        );
        let Some(object) = result
            .ok()
            .and_then(|v| v["result"]["objectId"].as_str().map(str::to_owned))
        else {
            return json!({"ok":false,"status":"cdp_eval_error"});
        };
        let result = client.send_command(
            "Runtime.callFunctionOn",
            json!({"objectId":object,
            "functionDeclaration":"function(){return this.view}","returnByValue":true}),
        );
        let Ok(mut response) = result else {
            return need_snapshot();
        };
        let mut view = response["result"]["value"].take();
        let Some(url) = view["url"].as_str().map(str::to_owned) else {
            return need_snapshot();
        };
        if gate.is_privacy_blacklisted("msedge.exe", &url).is_some()
            || gate
                .is_privacy_blacklisted("msedge.exe", view["title"].as_str().unwrap_or(""))
                .is_some()
        {
            return json!({"ok":false,"status":"privacy_blacklist"});
        }
        let resumed = crate::hitl::current()
            .is_some_and(|t| t.checked(&crate::hitl::Surface::Web(port, id.to_owned())));
        mask_values(&mut view, resumed);
        view["ok"] = json!(true);
        view["status"] = json!("ok");
        view["background"] = json!(true);
        view["target_id"] = json!(id);
        self.0 = Some(BoundView {
            client,
            object,
            target: id.to_owned(),
            port,
            url,
        });
        view
    }

    pub fn act(
        &mut self,
        port: u16,
        gate: &ActionGate,
        target: Option<&str>,
        element_id: &str,
        input: Option<(&str, bool)>,
    ) -> Value {
        let bid = element_id.trim();
        if !is_valid_element_id(bid) || input.is_some_and(|(s, _)| s.chars().count() > 1000) {
            return crate::receipt::action(
                json!({"ok":false,"status":if !is_valid_element_id(bid){"invalid_element_id"}else{"invalid_args"}}),
            );
        }
        let Some(bound) = self.0.as_mut() else {
            return need_snapshot();
        };
        if port != bound.port || target.is_some_and(|id| id != bound.target) {
            return need_snapshot();
        }
        let Ok(meta) = bound
            .client
            .eval_value("({url:location.href,title:document.title})")
        else {
            self.clear();
            return need_snapshot();
        };
        if meta["url"] != bound.url {
            self.clear();
            return need_snapshot();
        }
        if gate
            .is_privacy_blacklisted("msedge.exe", &bound.url)
            .is_some()
            || gate
                .is_privacy_blacklisted("msedge.exe", meta["title"].as_str().unwrap_or(""))
                .is_some()
        {
            self.clear();
            return crate::receipt::action(json!({"ok":false,"status":"privacy_blacklist"}));
        }
        if let Some(v) = watch_page(
            &mut bound.client,
            port,
            &bound.target,
            Some((bid, input.is_some())),
        ) {
            return v;
        }
        if input.is_some_and(|(_, enter)| enter)
            && crate::hitl::current().is_some_and(|t| t.no_submit())
        {
            return crate::hitl::reject("replay_blocked");
        }
        // A transport loss can happen after a form accepted the request.
        // Reserve a native submit/Enter before dispatch, never after its reply.
        let probe=bound.client.send_command("Runtime.callFunctionOn", json!({
            "objectId":bound.object,"functionDeclaration":"function(id){const n=this.nodes[Number(id.slice(1))-1];if(!n)return null;const f=n.el.form;return [n.submit,n.key,f?[f.id,f.name,f.action,Array.from(document.forms).indexOf(f)].join('|'):null]}",
            "arguments":[{"value":bid}],"returnByValue":true
        }));
        let Some(signature) = probe
            .ok()
            .map(|mut p| p["result"]["value"].take())
            .filter(Value::is_array)
        else {
            return need_snapshot();
        };
        let submit = input.map_or(signature[0] == true, |(_, enter)| enter);
        // Enter and a native submit button on the same form are one destination,
        // even if the visible button label changes between observations.
        let identity = if submit {
            signature[2].as_str().or_else(|| signature[1].as_str())
        } else {
            signature[1].as_str()
        };
        let key = crate::hitl::hash((port, &bound.target, &bound.url, identity));
        if self.2.contains(&key)
            || self.2.len() >= 512
            || submit && crate::hitl::current().is_some_and(|t| t.no_submit())
        {
            return crate::hitl::reject("replay_blocked");
        }
        if submit {
            self.2.insert(key);
        }
        let action = r#"async function(id,title,input){
            const node=this.nodes[Number(id.slice(1))-1];
            if(!node)return {ok:false,status:'element_not_found'};
            const el=node.el;
            const current=()=>location.href===this.view.url && document.title===title &&
                el.ownerDocument===document && el.isConnected && this.identity(el)===node.key &&
                el.getClientRects().length>0 && getComputedStyle(el).visibility==='visible';
            if(!current())return {ok:false,status:'target_changed'};
            const visible=[...document.querySelectorAll('a,button,input,textarea,select,[role="button"],[role="link"]')]
                .filter(e=>e.getClientRects().length&&getComputedStyle(e).visibility!=='hidden');
            if(visible[Number(id.slice(1))-1]!==el)return {ok:false,status:'target_changed'};
            if(el.disabled||el.getAttribute('aria-disabled')==='true')return {ok:false,status:'denied'};
            if(/password|passwd|passcode|otp|captcha|验证码|密码|校验码|cvv|card|pin|one-time-code|file|hidden/i.test([el.type,el.id,el.name,el.autocomplete].join(' ')))
                return {ok:false,status:'denied_sensitive_input'};
            if(input){
                if(!['INPUT','TEXTAREA'].includes(el.tagName)||el.readOnly||
                   !['text','textarea','search','email','url','tel'].includes(el.type)) return {ok:false,status:'denied'};
                const [val,enter]=input;
                const proto=el.tagName==='TEXTAREA'?HTMLTextAreaElement.prototype:HTMLInputElement.prototype;
                Object.getOwnPropertyDescriptor(proto,'value').set.call(el,val);
                for (const type of ['input','change'])el.dispatchEvent(new Event(type,{bubbles:true}));
                if(enter && current()){
                    for(const type of ['keydown','keyup'])el.dispatchEvent(new KeyboardEvent(type,{key:'Enter',code:'Enter',keyCode:13,which:13,bubbles:true}));
                }
                await new Promise(resolve=>setTimeout(resolve,60));
                return {ok:true,value_redacted:true,readback_verified:!enter&&current()&&el.value===val,status:'ok',element_id:id,
                    char_count:val.length,press_enter:enter,background:true};
            }
            const label=(el.innerText||el.getAttribute('aria-label')||el.title||(['button','submit'].includes(el.type)&&el.value)||'').replace(/\s+/g,' ').trim();
            const risk=[label,el.getAttribute('aria-label'),el.title,el.type==='submit'?el.value:''].join(' ');
            if(/支付|付款|提交订单|确认支付|删除|发送|send|delete|pay|checkout/i.test(risk))
                return {ok:false,status:'requires_human_confirm'};
            el.scrollIntoView({block:'center',inline:'nearest'});
            if(!current())return {ok:false,status:'target_changed'};
            const state=()=>[el.checked,el.getAttribute('aria-checked'),el.getAttribute('aria-pressed'),el.getAttribute('aria-expanded')].join('|');
            const before=state();
            el.click();
            return {ok:true,readback_verified:el.isConnected&&before!==state(),status:'ok',clicked_id:id,text:label.slice(0,80),background:true};
        }"#;
        let result=bound.client.send_command("Runtime.callFunctionOn",json!({
            "objectId":bound.object,"functionDeclaration":action,"returnByValue":true,"awaitPromise":true,
            "arguments":[{"value":bid},{"value":meta["title"]},{"value":input}]
        }));
        match result {
            Ok(mut v) if v["result"]["value"].is_object() => {
                let mut value = v["result"]["value"].take();
                if value["ok"] == false {
                    self.2.remove(&key);
                }
                if submit && value["ok"] == true {
                    value["submission_verified"] = json!(false);
                    value["next"] = json!("check_result_only");
                }
                value["target_id"] = json!(bound.target);
                if value["ok"] == true {
                    if let Some(task) = crate::hitl::current() {
                        if let Some((f, _)) = read_frame(&mut bound.client) {
                            task.watch(crate::hitl::Surface::Web(port, bound.target.clone()), &f);
                            if f.blocked {
                                value["handoff"] = json!("WAITING_FOR_HUMAN");
                            }
                        }
                    }
                }
                if value["status"] == "target_changed" {
                    self.clear();
                }
                crate::receipt::action(value)
            }
            Err(e)
                if e.starts_with("CDP error:")
                    && (e.contains("context") || e.contains("object")) =>
            {
                self.clear();
                need_snapshot()
            }
            _ => {
                // The connection may have dropped after dispatch. Never silently retry.
                self.2.insert(key);
                self.clear();
                crate::receipt::action(
                    json!({"ok":false,"status":"cdp_eval_error","outcome_unknown":true}),
                )
            }
        }
    }
}

#[test]
fn unbound_actions_do_not_retarget_an_unrelated_tab() {
    let mut page = ObservedPage::default();
    for input in [None, Some(("sample", false))] {
        let v = page.act(DEFAULT_CDP_PORT, &ActionGate::new(), None, "b1", input);
        assert_eq!(v["execution_status"], "not_executed");
        assert_eq!(v["status"], "target_changed");
    }
}

/// One socket for one replay. Never silently switch to another tab between steps.
#[derive(Default)]
pub(crate) struct RecipeTab(Option<CdpWsClient>);
impl RecipeTab {
    pub(crate) fn execute(
        &mut self,
        step: &Value,
        gate: &ActionGate,
        port: u16,
    ) -> Result<bool, &'static str> {
        let goto = step["action"] == "goto";
        let origin = step["origin"].as_str().ok_or("missing_origin")?;
        if self.0.is_none() {
            if !edge_ready_at(port) {
                return Err("cdp_unavailable");
            }
            let ws = if goto {
                let (status, body) = http_loopback(port, "PUT", "/json/new?about%3Ablank")
                    .map_err(|_| "cdp_no_tab")?;
                if status != 200 {
                    return Err("cdp_no_tab");
                }
                let info: Value = serde_json::from_str(&body).map_err(|_| "cdp_no_tab")?;
                info["webSocketDebuggerUrl"]
                    .as_str()
                    .ok_or("cdp_no_tab")?
                    .to_owned()
            } else {
                pick_latest_page_target(port, gate)
                    .map_err(|e| {
                        if e.starts_with("privacy_blacklist") {
                            "privacy_blacklist"
                        } else {
                            "cdp_no_tab"
                        }
                    })?
                    .0
            };
            if !parse_loopback_ws_url(&ws)
                .is_ok_and(|(_, p, path)| p == port && path.starts_with("/devtools/page/"))
            {
                return Err("denied");
            }
            self.0 = Some(CdpWsClient::connect(&ws).map_err(|_| "cdp_ws_error")?);
        }
        let client = self.0.as_mut().ok_or("cdp_no_tab")?;
        if goto {
            let r = client
                .send_command("Page.navigate", json!({"url":step["url"]}))
                .map_err(|_| "navigation_failed")?;
            if r.get("errorText").is_some() {
                return Err("navigation_failed");
            }
        }
        let deadline = Instant::now() + Duration::from_secs(4);
        let meta = loop {
            if let Ok(v)=client.eval_value("({url:location.href,title:document.title,origin:location.origin,ready:document.readyState})"){
                // A second navigation can still expose the old, fully loaded document.
                let expected = v["url"]==step["url"] || (v["url"]==format!("{origin}/") && step["url"]==origin);
                if !goto || (expected && v["ready"]=="complete"){break v;}
                if Instant::now()>=deadline && v["url"]!="about:blank" {break v;}
            }
            if Instant::now() >= deadline {
                return Err("page_not_ready");
            }
            std::thread::sleep(Duration::from_millis(80));
        };
        if meta["origin"] != origin {
            return Err("origin_mismatch");
        }
        if gate
            .is_privacy_blacklisted("msedge.exe", meta["url"].as_str().unwrap_or(""))
            .is_some()
            || gate
                .is_privacy_blacklisted("msedge.exe", meta["title"].as_str().unwrap_or(""))
                .is_some()
        {
            return Err("privacy_blacklist");
        }
        if goto {
            if meta["ready"] != "complete" {
                return Err("page_not_ready");
            }
            if meta["url"] == step["url"]
                || meta["url"] == format!("{origin}/") && step["url"] == origin
            {
                return Ok(true);
            }
            return Err("navigation_unverified");
        }
        // Labels and template substitutions are serialized as data, never JS source.
        let js = r#"(async (s,expectedUrl) => {
            if (location.origin !== s.origin || location.href !== expectedUrl) return 'origin_mismatch';
            if (s.action === 'scroll') {
                const old=scrollY; window.scrollBy({top:s.dy,behavior:'instant'});
                return scrollY!==old ? 'confirmed' : 'dispatched';
            }
            const norm=t=>(t||'').replace(/\s+/g,' ').trim().toLowerCase();
            const candidates=[...document.querySelectorAll('button,a,input,textarea,[role="button"],[role="link"]')].filter(e=>{
                const tag=e.tagName.toLowerCase(), role=e.getAttribute('role')||({a:'link',input:'textbox',textarea:'textbox'}[tag]||tag);
                const name=e.getAttribute('aria-label')||e.innerText||e.placeholder||e.title||'';
                return e.getClientRects().length && !e.disabled && getComputedStyle(e).visibility!=='hidden' &&
                    (!s.role || [role,tag,e.type].includes(s.role.toLowerCase())) && norm(name)===norm(s.label);
            });
            if (candidates.length!==1) return candidates.length?'ambiguous_label':'element_not_found';
            const e=candidates[0];
            if (/password|passwd|passcode|otp|captcha|验证码|密码|校验码|card|cvv|pin|one-time-code|file|hidden/i.test([e.type,e.id,e.name,e.autocomplete].join(' '))) return 'denied_sensitive_input';
            if (s.action==='type_label'){
                if(!['INPUT','TEXTAREA'].includes(e.tagName)|| e.readOnly || !['text','textarea','search','email','tel','url'].includes(e.type))return 'denied';
                const proto=e.tagName==='TEXTAREA'?HTMLTextAreaElement.prototype:HTMLInputElement.prototype;
                Object.getOwnPropertyDescriptor(proto,'value').set.call(e,s.text);
                for(const type of ['input','change']) e.dispatchEvent(new Event(type,{bubbles:true}));
                await new Promise(resolve=>setTimeout(resolve,60));
                return e.isConnected && e.value===s.text ? 'confirmed':'readback_mismatch';
            }
            if (s.action!=='click_label'||(e.form && e.type==='submit') || e.hasAttribute('download') ||
                (e.href && new URL(e.href,location.href).origin!==s.origin) || (e.target && e.target!=='_self') ||
                /支付|付款|提交|删除|发送|转账|购买|send|delete|pay|submit|checkout/i.test([e.innerText,e.title,e.value,e.getAttribute('aria-label')].join(' ')))return 'requires_human_confirm';
            const old=e.getAttribute('aria-expanded'); e.click();
            return e.getAttribute('aria-expanded')!==old?'confirmed':'dispatched';
        })"#;
        let result = client
            .eval_value(&format!("{js}({step},{})", meta["url"]))
            .map_err(|_| "cdp_eval_error")?;
        match result.as_str() {
            Some("confirmed") => Ok(true),
            Some("dispatched") => Ok(false),
            Some("ambiguous_label") => Err("ambiguous_label"),
            Some("element_not_found") => Err("element_not_found"),
            Some("origin_mismatch") => Err("origin_mismatch"),
            Some("requires_human_confirm") => Err("requires_human_confirm"),
            Some("denied_sensitive_input") => Err("denied_sensitive_input"),
            Some("readback_mismatch") => Err("readback_mismatch"),
            _ => Err("denied"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framed_cdp_response_ends_before_keepalive_and_rejects_short_data() {
        let fixed = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]trailing";
        assert_eq!(read_cdp_response(&fixed[..]).unwrap(), (200, "[]".into()));
        let chunk =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\n[\r\n1\r\n]\r\n0\r\n\r\n";
        assert_eq!(read_cdp_response(&chunk[..]).unwrap().1, "[]");
        assert!(read_cdp_response(&b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n["[..]).is_err());
    }

    #[test]
    fn doctor_recognizes_only_a_local_edge_browser_endpoint() {
        let info = json!({"Browser":"Edg/123","webSocketDebuggerUrl":"ws://localhost:9222/devtools/browser/test"});
        let body = info.to_string();
        assert!(is_edge_endpoint(&body, 9222));
        assert!(!is_edge_endpoint(&body, 9223));
        assert!(!is_edge_endpoint(
            &body.replace("localhost", "external.invalid"),
            9222
        ));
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
        assert_eq!(
            (h.as_str(), p, path.as_str()),
            ("127.0.0.1", 9222, "/devtools/page/ABC")
        );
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
