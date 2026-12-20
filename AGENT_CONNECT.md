# BobPilot — Agent Self-Integration Guide

> Any AI host (Antigravity, Codex CLI, Claude Code, Cursor, DeepSeek Harness, etc.) can integrate BobPilot autonomously by reading its self-describing contract directly from the binary. No network port, no pairing token, and no Python/Node/Playwright runtime are required.

## 1. Locate or Install the Stable Binary

The canonical per-user installation path on Windows is:

```text
%LOCALAPPDATA%\bob-pilot\bin\bob-pilot.exe
```

If you are running BobPilot from a repository's `dist\bob-pilot.exe` (or another location) and want to pin it to the stable path, run:

```powershell
.\bob-pilot.exe install
```

## 2. Read the Machine-Readable Integration Contract

```powershell
& "$env:LOCALAPPDATA\bob-pilot\bin\bob-pilot.exe" connect --json
```

This prints:
- Exact canonical executable path and `args: ["mcp"]` (stdio MCP `2024-11-05`)
- Ready-to-use snippets for `mcpServers` JSON hosts and Codex TOML
- Tool catalog (22 tools grouped by health/policy, background CDP web, desktop visual input, clipboard)
- Routing guidelines and safety boundaries (including the WeChat PC 4.0 zero-UIA redline)

> **Migration note**: If your host still points to the legacy `python -m bob_pilot.mcp_server.server`, replace that entry with `"%LOCALAPPDATA%\bob-pilot\bin\bob-pilot.exe"` and `args: ["mcp"]`.

## 3. Configure Yourself & Verify

1. Register BobPilot as a stdio MCP server using your host's own configuration mechanism.
2. Run the built-in self-test:

```powershell
& "$env:LOCALAPPDATA\bob-pilot\bin\bob-pilot.exe" mcp --self-test
```

3. Reload/restart your MCP host and call `pilot_doctor`. Confirm `"ok": true` and `"runtime": "rust"`.

## 4. Human-in-the-Loop Safety Defaults

- Web tasks: prefer `pilot_browser_open` → `pilot_browser_snapshot` → `pilot_browser_act` (runs in background via loopback CDP inside the persistent work Edge profile with zero mouse/focus steal).
- WeChat PC 4.0: UIA subtree traversal, Hook injection, local DB/cache reading, and background polling are permanently forbidden.
- Emergency stop: MCP callers can trigger `pilot_kill_switch(mode="trigger")` but can **never** reset it (`mode="reset"` returns `isError: true` and requires local human control).
