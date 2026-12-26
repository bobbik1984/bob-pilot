//! BobPilot Pure Rust Single-Binary Entry Point (`bob-pilot.exe`).

mod agent;
mod brain;
mod consent;
mod diagnostics;
mod intent;
#[cfg(any(windows,test))]
mod message;
#[cfg(windows)]
mod standby;
mod cdp;
mod checkpoint;
#[cfg(windows)]
mod continuity;
mod console;
mod frames;
mod hitl;
mod guidance;
mod hud;
mod input_guard;
#[cfg(windows)]
mod input_desktop;
mod observation;
#[cfg(windows)]
mod local_seal;
mod dispatch;
mod effects;
mod ipc;
mod mcp;
mod model_catalog;
mod ocr;
mod receipt;
mod recall;
mod traversal;
mod recipe;
mod safety;
mod settings_panel;
mod sse;
mod state;
mod uia_html;
mod voice;
#[cfg(windows)]
mod speech;
mod win32_desktop;

use serde_json::json;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn install_panic_log(root: std::path::PathBuf) {
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        // Do not render panic payloads, command line, stack or absolute paths.
        let (file, line) = info
            .location()
            .map(|loc| {
                (
                    loc.file().rsplit(['/', '\\']).next().unwrap_or("?"),
                    loc.line(),
                )
            })
            .unwrap_or(("?", 0));
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if std::fs::create_dir_all(&root).is_ok() {
            if let Ok(mut out) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(root.join("panic.log"))
            {
                let _ = writeln!(
                    out,
                    "{} pid={} panic {}:{}",
                    timestamp,
                    std::process::id(),
                    file,
                    line
                );
            }
        }
    }));
}

#[test]
fn panic_log_does_not_copy_payload() {
    const FLAG: &str = "BOB_TEST_PANIC_FIXTURE";
    if let Some(root) = std::env::var_os(FLAG) {
        install_panic_log(root.into());
        let _ = std::panic::catch_unwind(|| panic!("private-fixture"));
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "panic_log_does_not_copy_payload"])
        .env(FLAG, tmp.path())
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
    let log = std::fs::read_to_string(tmp.path().join("panic.log")).unwrap();
    assert!(
        log.contains("panic main.rs:") && !log.contains("private-fixture") && !log.contains('\\')
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("hud");
    #[cfg(windows)]
    if cmd=="--frame-worker"{let _=win32_desktop::frame::serve(); return;}
    let state_root = state::default_state_root();

    if !cfg!(test) {
        install_panic_log(state_root.clone());
    }
    let res: Result<(), String> = match cmd {
        #[cfg(windows)]
        "im" => standby::im::cli(&state_root,&args[1..]),
        #[cfg(windows)]
        "standby" => standby::cli(&state_root,&args[1..]),
        "constitution" | "guide" => {
            agent::print_guide(cmd, args.iter().any(|s| s == "--json"));
            Ok(())
        }
        "capabilities" => {
            println!("{}", agent::capabilities());
            Ok(())
        }
        "catalog" => {
            let raw: Vec<_> = args[1..].iter().map(String::as_str).collect();
            let parts = raw.strip_suffix(&["--json"]).unwrap_or(&raw);
            match parts {
                ["guide"] | ["--help"] => agent::print_guide("catalog/guide", parts.len() != raw.len()),
                [] => println!("{}", model_catalog::for_model(&state_root).view()),
                ["--refresh"] => println!("{}", model_catalog::refresh_view(&state_root)),
                _ => match model_catalog::personal::run(&state_root, parts) {
                    Ok(view) => println!("{view}"),
                    Err(problem) => {
                        println!("{}", problem.receipt());
                        std::process::exit(2);
                    }
                }
            }
            Ok(())
        }
        #[cfg(windows)]
        "voice-dialog" => speech::dialog::run(&state_root,&args[1..]),
        #[cfg(windows)]
        "account-models" if args.len()==2 => {
            let report=brain::account_models(&state_root,&args[1]);
            println!("{report}");
            if report["ok"] != true { std::process::exit(2); }
            Ok(())
        }
        #[cfg(windows)]
        "review" if args.len()==1 => {
            effects::review(&state_root,state::load_prefs(&state_root).lang.starts_with("en"));
            Ok(())
        }
        "doctor" => {
            let mut report = mcp::build_doctor_report(&state_root);
            report["env_keys_detected"] = json!(state::detect_env_api_keys());
            println!(
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_default()
            );
            Ok(())
        }
        "hud" => {
            #[cfg(windows)]
            win32_desktop::detach_hud_console();
            let mut smoke_ms: Option<u64> = None;
            let mut i = 1usize;
            while i < args.len() {
                if args[i] == "--smoke-exit-ms" {
                    if let Some(v) = args.get(i + 1) {
                        smoke_ms = v.parse::<u64>().ok();
                        i += 1;
                    }
                }
                i += 1;
            }
            if smoke_ms.is_none() {
                let _ = model_catalog::load(&state_root);
            }
            hud::run_hud(state_root, smoke_ms)
        }
        "daemon" => {
            let stop_flag = Arc::new(AtomicBool::new(false));
            ipc::run_daemon(state_root, stop_flag)
        }
        "init" => (|| -> Result<(), String> {
            let src = std::env::current_exe().map_err(|e| format!("locate current exe: {e}"))?;
            let dst = state::stable_install_exe_path(&state_root);
            let bin_dir = dst
                .parent()
                .ok_or_else(|| "invalid install path".to_string())?;
            std::fs::create_dir_all(bin_dir)
                .map_err(|e| format!("create {}: {e}", bin_dir.display()))?;
            let same_file = std::fs::canonicalize(&src)
                .ok()
                .zip(std::fs::canonicalize(&dst).ok())
                .map(|(a, b)| a == b)
                .unwrap_or(false);
            if !same_file {
                std::fs::copy(&src, &dst)
                    .map_err(|e| format!("copy {} -> {}: {e}", src.display(), dst.display()))?;
            }
            let prefs_path = state_root.join("hud_prefs.json");
            if !prefs_path.exists() {
                let _ = state::save_prefs_patch(&state_root, &serde_json::Map::new());
            }
            let agents_md = state::ensure_default_agents_md(&state_root);
            let skill_md = mcp::ensure_default_skill_md(&state_root);
            let env_keys = state::detect_env_api_keys();
            let self_test = mcp::run_mcp_self_test(&state_root);
            let handoff = mcp::build_agent_handoff_prompt(&state_root, &dst);
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": self_test.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
                    "installed_exe": dst.display().to_string(),
                    "agents_md": agents_md.display().to_string(),
                    "skill_md": skill_md.display().to_string(),
                    "env_keys_detected": env_keys,
                    "mcp_mode_requires_api_key": false,
                    "standalone_hud_mode_requires_api_key": true,
                    "self_test": self_test,
                    "handoff_prompt": handoff,
                }))
                .unwrap_or_default()
            );
            Ok(())
        })(),
        "install" => (|| -> Result<(), String> {
            let src = std::env::current_exe().map_err(|e| format!("locate current exe: {e}"))?;
            let dst = state::stable_install_exe_path(&state_root);
            let bin_dir = dst
                .parent()
                .ok_or_else(|| "invalid install path".to_string())?;
            std::fs::create_dir_all(bin_dir)
                .map_err(|e| format!("create {}: {e}", bin_dir.display()))?;
            let same_file = std::fs::canonicalize(&src)
                .ok()
                .zip(std::fs::canonicalize(&dst).ok())
                .map(|(a, b)| a == b)
                .unwrap_or(false);
            if !same_file {
                std::fs::copy(&src, &dst)
                    .map_err(|e| format!("copy {} -> {}: {e}", src.display(), dst.display()))?;
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "installed_exe": dst.display().to_string(),
                    "bin_dir": bin_dir.display().to_string(),
                    "next_step": format!("Run \"{}\" connect --json to inspect the agent integration contract.", dst.display()),
                }))
                .unwrap_or_default()
            );
            Ok(())
        })(),
        "connect" => {
            let exe = std::env::current_exe().unwrap_or_else(|_| "bob-pilot.exe".into());
            let spec = mcp::build_connect_spec(&state_root, &exe);
            if args.iter().any(|a| a == "--json") {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&spec).unwrap_or_default()
                );
            } else {
                print!("{}", mcp::format_connect_markdown(&spec));
            }
            Ok(())
        }
        "console" => {
            match console::open_advanced_console(&state_root) {
                Ok(url) => {
                    println!("BobPilot Console running at: {url}");
                    // Wait briefly for window thread to register HWND, then exit cleanly when closed.
                    std::thread::sleep(std::time::Duration::from_millis(600));
                    while console::is_console_window_open() {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                    }
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        "mcp" => {
            if args.iter().any(|a| a == "--print-config") {
                let exe = std::env::current_exe().unwrap_or_else(|_| "bob-pilot.exe".into());
                let canonical = mcp::resolve_canonical_exe(&state_root, &exe);
                print!("{}", mcp::print_mcp_config(&canonical));
                Ok(())
            } else if args.iter().any(|a| a == "--self-test") {
                let res = mcp::run_mcp_self_test(&state_root);
                println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
                if res.get("ok").and_then(|v| v.as_bool()) == Some(true) {
                    Ok(())
                } else {
                    Err("MCP self-test failed".to_string())
                }
            } else {
                mcp::run_mcp_stdio(state_root)
            }
        }
        "status" => {
            let pipe = ipc::pipe_name_for_current_user();
            let out = match ipc::send_pipe_request(&pipe, &json!({ "cmd": "status" })) {
                Ok(v) => v,
                Err(_) => {
                    let prefs = state::load_prefs(&state_root);
                    let ks = safety::KillSwitch::new(&state_root);
                    json!({
                        "ok": true,
                        "online": false,
                        "runtime": "rust",
                        "pipe": pipe,
                        "kill_switch": ks.status(),
                        "modes": { "control_mode": prefs.control_mode, "resource_mode": prefs.resource_mode },
                        "channel_modes": { "browser_mode": prefs.browser_mode, "wechat_mode": prefs.wechat_mode },
                        "budget": state::read_budget_status(&state_root),
                    })
                }
            };
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            Ok(())
        }
        "stop" => {
            let mut reason = "cli_stop".to_string();
            for i in 1..args.len() {
                if args[i] == "--reason" {
                    if let Some(r) = args.get(i + 1) {
                        reason = r.clone();
                    }
                }
            }
            match safety::KillSwitch::new(&state_root).trigger(&reason) {
                Ok(st) => {
                    let pipe = ipc::pipe_name_for_current_user();
                    let _ = ipc::send_pipe_request(
                        &pipe,
                        &json!({ "cmd": "trigger_stop", "reason": reason }),
                    );
                    println!("{}", serde_json::to_string_pretty(&st).unwrap_or_default());
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        "reset-stop" => match safety::KillSwitch::new(&state_root).reset() {
            Ok(st) => {
                let pipe = ipc::pipe_name_for_current_user();
                let _ = ipc::send_pipe_request(&pipe, &json!({ "cmd": "reset_stop" }));
                println!("{}", serde_json::to_string_pretty(&st).unwrap_or_default());
                Ok(())
            }
            Err(e) => Err(e),
        },
        "launch-edge" => {
            let mut url = "about:blank".to_string();
            let mut port = 9222u16;
            let mut i = 1usize;
            while i < args.len() {
                if args[i] == "--url" {
                    if let Some(u) = args.get(i + 1) {
                        url = u.clone();
                        i += 1;
                    }
                } else if args[i] == "--port" {
                    if let Some(p) = args.get(i + 1) {
                        port = p.parse().unwrap_or(9222);
                        i += 1;
                    }
                }
                i += 1;
            }
            let out = win32_desktop::launch_clean_edge(&state_root, &url, port);
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            Ok(())
        }
        "recipe" => {
            let result = recipe::command(&state_root, &args[1..].join(" "), None);
            println!("{result}");
            if result["ok"] == true {
                Ok(())
            } else {
                Err("Recipe did not complete".into())
            }
        }
        "ask" => {
            win32_desktop::ensure_dpi_aware();
            let (transport,start): (Box<dyn brain::ChatTransport>,usize) = if args.get(1).is_some_and(|s|s=="--model-ref") {
                let scoped=args.get(3).is_some_and(|v|v=="--scope");
                let metered=scoped && args.get(5).is_some_and(|s|s=="--allowance");
                let start=if metered{8}else if scoped{6}else{4};
                if args.len()<=start || args[start-1]!="--" {
                    eprintln!("ask --model-ref <saved-reference> -- <prompt>");
                    std::process::exit(2);
                }
                let Some(mut selected) = brain::delegate::Selected::new(&state_root,&args[2]) else {
                    eprintln!("saved_model_unavailable");
                    std::process::exit(2);
                };
                if scoped {
                    let Some(bounds)=brain::bounds::Bounds::parse(&args[4]) else {
                        eprintln!("invalid_scope");
                        std::process::exit(2);
                    };
                    if args[start].trim_start().starts_with('/') {std::process::exit(2);}
                    selected.1=Some(bounds);
                    if metered && !selected.restrict_spend(&args[6]) {std::process::exit(2);}
                }
                (Box::new(selected),start)
            } else {(Box::new(brain::WinHttpTransport),1)};
            let prompt = args[start..].join(" ");
            let mut hist = Vec::new();
            let cancel = Arc::new(AtomicBool::new(false));
            let steer = Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new()));
            let rep = brain::run_agent_turn(
                &state_root,
                &prompt,
                &mut hist,
                &cancel,
                &steer,
                transport.as_ref(),
                &|p| {
                    eprintln!("[bob-pilot] {p}");
                },
            );
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": rep.ok,
                    "status": rep.status,
                    "pause_reason": if rep.paused_for_user {brain::cli_pause_reason(&rep.reply)} else {None},
                    "model": rep.model,
                    "reply": rep.reply,
                    "steps": rep.steps,
                    "spend": rep.spend_summary,
                }))
                .unwrap_or_default()
            );
            Ok(())
        }
        "-h" | "--help" | "help" => {
            println!("bob-pilot (pure Rust v{})\n", env!("CARGO_PKG_VERSION"));
            println!("Commands:");
            println!("  im guide | session | submit   Opt-in local signed IM requests");
            println!("  standby <seconds> <change|icon|green|number=N|window> <hwnd> [left top right bottom]");
            println!("  recipe list | validate NAME [JSON] | replay NAME [JSON]");
            println!("  review                        Open local pending-action review dialog (no automatic acknowledgement)");
            println!("  hud [--smoke-exit-ms N]        Launch native Win32 Spinning Fibonacci Orb HUD (default)");
            println!(
                "  daemon                         Run SID-locked Named Pipe single-instance daemon"
            );
            println!("  init                           Idempotent new-PC setup (install + rules + SKILL.md + self-test)");
            println!("  install                        Install binary to stable %LOCALAPPDATA%\\bob-pilot\\bin\\bob-pilot.exe");
            println!(
                "  connect [--json]               Print self-describing agent integration contract"
            );
            println!(
                "  mcp [--print-config|--self-test]  Run stdio JSON-RPC 2.0 MCP server (28 tools)"
            );
            println!(
                "  voice-dialog --model ID --pcm-stdio  One paid Gemini speech turn, 16k in / 24k out, no tools"
            );
            println!(
                "  account-models openai|deepseek  Explicit official GET, local catalog matches only"
            );
            println!(
                "  doctor                    Probe DPIv2, screen metrics, native Edge, SID pipe"
            );
            println!("  guide | constitution | capabilities --json   Offline host contract");
            println!("  catalog guide | schema | example | list --brief | describe PROVIDER/ID");
            println!("  catalog validate | diff | merge | rollback   See catalog guide for arguments");
            println!("  catalog [--refresh]       Show runtime model metadata without credentials");
            println!("  status                    Inspect daemon / kill-switch / modes / budget");
            println!("  stop [--reason TEXT]      Trigger cross-process emergency stop");
            println!("  reset-stop                Reset emergency stop (local human only)");
            println!(
                "  launch-edge [--url URL]   Launch clean native Edge without automation flags"
            );
            Ok(())
        }
        other => Err(format!(
            "Unknown command '{other}'. Run 'bob-pilot --help'."
        )),
    };

    if let Err(err) = res {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
