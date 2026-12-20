//! BobPilot Pure Rust Single-Binary Entry Point (`bob-pilot.exe`).

mod brain;
mod cdp;
mod hud;
mod ipc;
mod mcp;
mod safety;
mod state;
mod win32_desktop;

use serde_json::json;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("hud");
    let state_root = state::default_state_root();

    let res: Result<(), String> = match cmd {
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
            hud::run_hud(state_root, smoke_ms)
        }
        "daemon" => {
            let stop_flag = Arc::new(AtomicBool::new(false));
            ipc::run_daemon(state_root, stop_flag)
        }
        "mcp" => {
            if args.iter().any(|a| a == "--print-config") {
                let exe = std::env::current_exe().unwrap_or_else(|_| "bob-pilot.exe".into());
                print!("{}", mcp::print_mcp_config(&exe));
                Ok(())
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
                    let _ = ipc::send_pipe_request(&pipe, &json!({ "cmd": "trigger_stop", "reason": reason }));
                    println!("{}", serde_json::to_string_pretty(&st).unwrap_or_default());
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        "reset-stop" => {
            match safety::KillSwitch::new(&state_root).reset() {
                Ok(st) => {
                    let pipe = ipc::pipe_name_for_current_user();
                    let _ = ipc::send_pipe_request(&pipe, &json!({ "cmd": "reset_stop" }));
                    println!("{}", serde_json::to_string_pretty(&st).unwrap_or_default());
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        "launch-edge" => {
            let mut url = "https://www.youtube.com/".to_string();
            let mut port = 9222u16;
            let mut i = 1usize;
            while i < args.len() {
                if args[i] == "--url" {
                    if let Some(u) = args.get(i + 1) { url = u.clone(); i += 1; }
                } else if args[i] == "--port" {
                    if let Some(p) = args.get(i + 1) { port = p.parse().unwrap_or(9222); i += 1; }
                }
                i += 1;
            }
            let out = win32_desktop::launch_clean_edge(&state_root, &url, port);
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            Ok(())
        }
        "ask" => {
            let prompt = args[1..].join(" ");
            let mut hist = Vec::new();
            let cancel = Arc::new(AtomicBool::new(false));
            let transport = brain::WinHttpTransport;
            let rep = brain::run_agent_turn(&state_root, &prompt, &mut hist, &cancel, &transport, &|p| {
                eprintln!("[bob-pilot] {p}");
            });
            println!("{}", serde_json::to_string_pretty(&json!({
                "ok": rep.ok,
                "status": rep.status,
                "model": rep.model,
                "reply": rep.reply,
                "steps": rep.steps,
                "spend": rep.spend_summary,
            })).unwrap_or_default());
            Ok(())
        }
        "-h" | "--help" | "help" => {
            println!("bob-pilot (pure Rust v{})\n", env!("CARGO_PKG_VERSION"));
            println!("Commands:");
            println!("  hud [--smoke-exit-ms N]   Launch native Win32 Spinning Fibonacci Orb HUD (default)");
            println!("  daemon                    Run SID-locked Named Pipe single-instance daemon");
            println!("  mcp [--print-config]      Run stdio JSON-RPC 2.0 MCP server (19 tools)");
            println!("  doctor                    Probe DPIv2, screen metrics, native Edge, SID pipe");
            println!("  status                    Inspect daemon / kill-switch / modes / budget");
            println!("  stop [--reason TEXT]      Trigger cross-process emergency stop");
            println!("  reset-stop                Reset emergency stop (local human only)");
            println!("  launch-edge [--url URL]   Launch clean native Edge without automation flags");
            Ok(())
        }
        other => Err(format!("Unknown command '{other}'. Run 'bob-pilot --help'.")),
    };

    if let Err(err) = res {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
