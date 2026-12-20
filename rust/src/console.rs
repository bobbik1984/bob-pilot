//! Pure-Rust embedded loopback-only Geek "Advanced" Web Console (zero new crates).
//! Enforces strict Host validation (anti-DNS-rebinding) and per-session random bearer token.

use crate::brain::{
    curated_model_catalog, load_console_brain_state, ping_model_connectivity,
    save_console_brain_config, save_provider_key_slot,
};
use crate::mcp::build_connect_spec;
use crate::safety::KillSwitch;
use crate::state::{
    clear_recent_chat, load_agents_md, load_prefs, load_recent_chat, read_budget_status,
    save_agents_md, save_prefs_patch, AuditLogger,
};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CONSOLE_HTML: &str = include_str!("console.html");

struct ConsoleHandle {
    port: u16,
    token: String,
}

impl ConsoleHandle {
    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/?token={}", self.port, self.token)
    }
}

fn console_singleton() -> &'static Mutex<Option<ConsoleHandle>> {
    static HANDLE: OnceLock<Mutex<Option<ConsoleHandle>>> = OnceLock::new();
    HANDLE.get_or_init(|| Mutex::new(None))
}

fn generate_session_token() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let stack_addr = (&nanos as *const u64) as usize as u64;

    let mix = |mut x: u64| -> u64 {
        x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    };
    let a = mix(nanos ^ pid.rotate_left(17));
    let b = mix(seq ^ stack_addr.rotate_left(29) ^ a);
    format!("{a:016x}{b:016x}")
}

/// Ensures the loopback console server is running for `state_root` and returns its tokenized URL.
pub fn ensure_console_started(state_root: PathBuf) -> Result<String, String> {
    let mut guard = console_singleton()
        .lock()
        .map_err(|_| "console mutex poisoned".to_string())?;
    if let Some(h) = guard.as_ref() {
        return Ok(h.url());
    }
    let handle = start_console_listener(state_root)?;
    let url = handle.url();
    *guard = Some(handle);
    Ok(url)
}

fn start_console_listener(state_root: PathBuf) -> Result<ConsoleHandle, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("bind loopback console failed: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("local_addr failed: {e}"))?
        .port();
    let token = generate_session_token();
    let tok_srv = token.clone();

    std::thread::spawn(move || {
        for incoming in listener.incoming() {
            let Ok(mut stream) = incoming else { continue };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
            handle_connection(&mut stream, &state_root, port, &tok_srv);
        }
    });

    Ok(ConsoleHandle { port, token })
}

/// Builds clean frameless `--app=` window arguments for a standalone BobPilot Console window.
pub fn build_app_window_args(
    profile_dir: &Path,
    url: &str,
    w: i32,
    h: i32,
    x: i32,
    y: i32,
) -> Vec<String> {
    vec![
        format!("--app={url}"),
        format!("--user-data-dir={}", profile_dir.display()),
        format!("--window-size={w},{h}"),
        format!("--window-position={x},{y}"),
        "--no-first-run".to_string(),
        "--no-default-browser-check".to_string(),
        "--disable-extensions".to_string(),
    ]
}

/// Starts the embedded console (if not running) and opens it in its own compact frameless window (`880×680`).
pub fn open_advanced_console(state_root: &Path) -> Result<String, String> {
    let url = ensure_console_started(state_root.to_path_buf())?;
    #[cfg(windows)]
    {
        if let Some(exe) = crate::win32_desktop::find_native_edge_exe()
            .or_else(crate::win32_desktop::find_native_chrome_exe)
        {
            let profile_dir = state_root.join("console_app_profile");
            let _ = std::fs::create_dir_all(&profile_dir);
            let m = crate::win32_desktop::get_screen_metrics();
            let win_w = 880.min((m.primary_width - 40).max(640));
            let win_h = 680.min((m.primary_height - 60).max(480));
            let x = ((m.primary_width - win_w) / 2).max(16);
            let y = ((m.primary_height - win_h) / 2).max(16);
            let args = build_app_window_args(&profile_dir, &url, win_w, win_h, x, y);
            if std::process::Command::new(&exe).args(&args).spawn().is_ok() {
                return Ok(url);
            }
        }
        let gate = crate::safety::ActionGate::from_state_root(state_root);
        let _ = crate::win32_desktop::open_url_in_user_browser(&url, &gate)?;
    }
    Ok(url)
}

fn is_allowed_host(host: &str, port: u16) -> bool {
    let h = host.trim().to_ascii_lowercase();
    h == format!("127.0.0.1:{port}")
        || h == format!("localhost:{port}")
        || h == "127.0.0.1"
        || h == "localhost"
}

fn extract_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=')?;
        if k == key {
            return Some(v.to_string());
        }
    }
    None
}

fn write_http_response(stream: &mut TcpStream, status: u16, reason: &str, content_type: &str, body: &[u8]) {
    let hdr = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(hdr.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn write_json(stream: &mut TcpStream, status: u16, val: &Value) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Error",
    };
    let body = serde_json::to_vec(val).unwrap_or_else(|_| b"{}".to_vec());
    write_http_response(stream, status, reason, "application/json; charset=utf-8", &body);
}

#[derive(Debug)]
struct ParsedHttp {
    method: String,
    path: String,
    query: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_http_request(stream: &mut TcpStream) -> Option<ParsedHttp> {
    let mut buf = vec![0u8; 8192];
    let mut acc: Vec<u8> = Vec::with_capacity(8192);
    let header_end;
    loop {
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        acc.extend_from_slice(&buf[..n]);
        if let Some(pos) = acc.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if acc.len() > 64 * 1024 {
            return None;
        }
    }

    let hdr_str = std::str::from_utf8(&acc[..header_end]).ok()?;
    let mut lines = hdr_str.split("\r\n");
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_ascii_uppercase();
    let target = parts.next()?;
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.to_string(), String::new()),
    };

    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_len = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0)
        .min(512 * 1024);

    let mut body = acc[header_end..].to_vec();
    while body.len() < content_len {
        let need = (content_len - body.len()).min(buf.len());
        let n = stream.read(&mut buf[..need]).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
    }
    body.truncate(content_len);

    Some(ParsedHttp {
        method,
        path,
        query,
        headers,
        body,
    })
}

fn compute_mcp_latency_stats(entries: &[Value]) -> Value {
    let mut map: HashMap<String, (u64, u64, u64)> = HashMap::new(); // (count, sum_ms, max_ms)
    for e in entries {
        if e.get("event").and_then(|v| v.as_str()) != Some("mcp_tool_call") {
            continue;
        }
        let tool = e.get("tool").and_then(|v| v.as_str()).unwrap_or("unknown");
        let ms = e.get("duration_ms").and_then(|v| v.as_u64()).unwrap_or(0);
        let entry = map.entry(tool.to_string()).or_insert((0, 0, 0));
        entry.0 += 1;
        entry.1 += ms;
        if ms > entry.2 {
            entry.2 = ms;
        }
    }
    let mut rows: Vec<Value> = map
        .into_iter()
        .map(|(tool, (cnt, sum, max_ms))| {
            let avg = if cnt > 0 { sum / cnt } else { 0 };
            json!({ "tool": tool, "count": cnt, "avg_ms": avg, "max_ms": max_ms })
        })
        .collect();
    rows.sort_by(|a, b| {
        b["avg_ms"]
            .as_u64()
            .unwrap_or(0)
            .cmp(&a["avg_ms"].as_u64().unwrap_or(0))
    });
    json!(rows)
}

fn build_console_state(state_root: &Path) -> Value {
    let brain = load_console_brain_state(state_root);
    let catalog = curated_model_catalog();
    let prefs = load_prefs(state_root);
    let budget = read_budget_status(state_root);
    let ks = KillSwitch::new(state_root).status();
    let agents_md = load_agents_md(state_root);
    let chat_turns = load_recent_chat(state_root).len();
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("bob-pilot.exe"));
    let connect = build_connect_spec(state_root, &exe);
    let audit = AuditLogger::new(state_root).tail(60);
    let latency = compute_mcp_latency_stats(&audit);
    json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "state_root": state_root.display().to_string(),
        "brain": brain,
        "catalog": catalog,
        "prefs": prefs,
        "budget": budget,
        "kill_switch": ks,
        "agents_md": agents_md,
        "chat_turns": chat_turns,
        "connect": connect,
        "mcp_latency": latency,
        "audit_tail": audit,
    })
}

fn handle_connection(stream: &mut TcpStream, state_root: &Path, port: u16, token: &str) {
    let Some(req) = read_http_request(stream) else {
        return;
    };
    let host = req.headers.get("host").map(String::as_str).unwrap_or("");
    if !is_allowed_host(host, port) {
        write_json(stream, 403, &json!({ "ok": false, "error": "forbidden_host" }));
        return;
    }

    // Main HTML requires ?token=<tok>
    if req.method == "GET" && (req.path == "/" || req.path == "/index.html") {
        let qtok = extract_query_param(&req.query, "token").unwrap_or_default();
        if qtok != token {
            write_http_response(
                stream,
                401,
                "Unauthorized",
                "text/plain; charset=utf-8",
                b"Unauthorized: open this console from BobPilot right-click menu or `bob-pilot console`.",
            );
            return;
        }
        let injected = format!(
            "<script>window.__BP_TOKEN__={};</script></head>",
            serde_json::to_string(token).unwrap_or_else(|_| "\"\"".into())
        );
        let html = CONSOLE_HTML.replacen("</head>", &injected, 1);
        write_http_response(stream, 200, "OK", "text/html; charset=utf-8", html.as_bytes());
        return;
    }

    if !req.path.starts_with("/api/") {
        write_json(stream, 404, &json!({ "ok": false, "error": "not_found" }));
        return;
    }

    // All API routes require X-BobPilot-Token header.
    let hdr_tok = req
        .headers
        .get("x-bobpilot-token")
        .map(String::as_str)
        .unwrap_or("");
    if hdr_tok != token {
        write_json(stream, 401, &json!({ "ok": false, "error": "unauthorized" }));
        return;
    }

    let body_json: Value = if req.body.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&req.body).unwrap_or_else(|_| json!({}))
    };

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/state") => {
            write_json(stream, 200, &build_console_state(state_root));
        }
        ("POST", "/api/brain") => match save_console_brain_config(state_root, &body_json) {
            Ok(brain) => write_json(stream, 200, &json!({ "ok": true, "brain": brain })),
            Err(e) => write_json(stream, 400, &json!({ "ok": false, "error": e })),
        },
        ("POST", "/api/provider-key") => {
            let prov = body_json.get("provider").and_then(|v| v.as_str()).unwrap_or("");
            let base = body_json.get("base_url").and_then(|v| v.as_str()).unwrap_or("");
            let key_opt = body_json.get("api_key").and_then(|v| v.as_str());
            let clear = body_json.get("clear").and_then(|v| v.as_bool()).unwrap_or(false);
            match save_provider_key_slot(state_root, prov, base, key_opt, clear) {
                Ok(brain) => write_json(stream, 200, &json!({ "ok": true, "brain": brain })),
                Err(e) => write_json(stream, 400, &json!({ "ok": false, "error": e })),
            }
        }
        ("POST", "/api/brain/ping") => {
            let prov = body_json.get("provider").and_then(|v| v.as_str()).unwrap_or("");
            let model = body_json.get("model").and_then(|v| v.as_str()).unwrap_or("");
            let base = body_json.get("base_url").and_then(|v| v.as_str()).unwrap_or("");
            let tl = body_json.get("thinking_level").and_then(|v| v.as_str()).unwrap_or("off");
            let res = ping_model_connectivity(state_root, prov, model, base, tl);
            write_json(stream, 200, &res);
        }
        ("POST", "/api/prefs") => {
            let patch: Map<String, Value> = body_json.as_object().cloned().unwrap_or_default();
            match save_prefs_patch(state_root, &patch) {
                Ok(prefs) => write_json(stream, 200, &json!({ "ok": true, "prefs": prefs })),
                Err(e) => write_json(stream, 400, &json!({ "ok": false, "error": e })),
            }
        }
        ("POST", "/api/agents-md") => {
            let content = body_json.get("content").and_then(|v| v.as_str()).unwrap_or("");
            match save_agents_md(state_root, content) {
                Ok(()) => write_json(stream, 200, &json!({ "ok": true })),
                Err(e) => write_json(stream, 400, &json!({ "ok": false, "error": e })),
            }
        }
        ("POST", "/api/kill-switch") => {
            let ks = KillSwitch::new(state_root);
            let mode = body_json.get("mode").and_then(|v| v.as_str()).unwrap_or("status");
            let res = match mode {
                "trigger" => ks.trigger(body_json.get("reason").and_then(|v| v.as_str()).unwrap_or("console_stop")),
                "reset" => ks.reset(),
                _ => Ok(ks.status()),
            };
            match res {
                Ok(st) => write_json(stream, 200, &json!({ "ok": true, "kill_switch": st })),
                Err(e) => write_json(stream, 400, &json!({ "ok": false, "error": e })),
            }
        }
        ("POST", "/api/chat/clear") => match clear_recent_chat(state_root) {
            Ok(()) => write_json(stream, 200, &json!({ "ok": true, "chat_turns": 0 })),
            Err(e) => write_json(stream, 400, &json!({ "ok": false, "error": e })),
        },
        _ => write_json(stream, 404, &json!({ "ok": false, "error": "not_found" })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_request_parser_rejects_bad_host_and_missing_token() {
        assert!(is_allowed_host("127.0.0.1:54321", 54321));
        assert!(is_allowed_host("localhost:54321", 54321));
        assert!(!is_allowed_host("evil.example.com:54321", 54321));
        assert_eq!(extract_query_param("token=abc123&x=1", "token").as_deref(), Some("abc123"));
        assert!(extract_query_param("x=1", "token").is_none());
    }

    #[test]
    fn app_window_args_use_app_mode_and_compact_size() {
        let args = build_app_window_args(
            Path::new(r"C:\tmp\console_app_profile"),
            "http://127.0.0.1:50000/?token=abc",
            880,
            680,
            120,
            80,
        );
        assert!(args.iter().any(|a| a == "--app=http://127.0.0.1:50000/?token=abc"));
        assert!(args.iter().any(|a| a == "--window-size=880,680"));
        assert!(args.iter().any(|a| a == "--window-position=120,80"));
        assert!(args.iter().any(|a| a.starts_with("--user-data-dir=")));
        assert!(!args.iter().any(|a| a.contains("enable-automation")));
    }

    #[test]
    fn console_server_serves_auth_state_and_rejects_unauth() {
        let td = tempfile::tempdir().unwrap();
        let handle = start_console_listener(td.path().to_path_buf()).unwrap();
        let addr = format!("127.0.0.1:{}", handle.port);

        let send_raw = |req: &str| -> String {
            let mut s = TcpStream::connect(&addr).unwrap();
            s.write_all(req.as_bytes()).unwrap();
            s.flush().unwrap();
            let mut out = String::new();
            let _ = s.read_to_string(&mut out);
            out
        };

        // Bad Host -> 403
        let r_host = send_raw(&format!("GET /api/state HTTP/1.1\r\nHost: evil.com\r\nX-BobPilot-Token: {}\r\n\r\n", handle.token));
        assert!(r_host.starts_with("HTTP/1.1 403"), "got: {r_host}");

        // Missing token -> 401
        let r_unauth = send_raw(&format!("GET /api/state HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", handle.port));
        assert!(r_unauth.starts_with("HTTP/1.1 401"), "got: {r_unauth}");

        // Authorized HTML
        let r_html = send_raw(&format!("GET /?token={} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", handle.token, handle.port));
        assert!(r_html.starts_with("HTTP/1.1 200"));
        assert!(r_html.contains("window.__BP_TOKEN__"));
        assert!(r_html.contains("BobPilot"));

        // Authorized /api/state
        let r_state = send_raw(&format!("GET /api/state HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-BobPilot-Token: {}\r\n\r\n", handle.port, handle.token));
        assert!(r_state.starts_with("HTTP/1.1 200"));
        assert!(r_state.contains("\"deepseek-flash\""));
        assert!(r_state.contains("\"qwen4-max\""));
    }
}
