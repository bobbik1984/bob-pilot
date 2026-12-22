# BobPilot — Agent Self-Integration Guide

> Any AI host (Antigravity, Codex CLI, Claude Code, Cursor, DeepSeek Harness, etc.) can integrate BobPilot autonomously by reading its self-describing contract directly from the binary. No network port, no pairing token, and no Python/Node/Playwright runtime are required.

## Check the available version first

Run `bob-pilot.exe --help` before installation. The P13b candidate also exposes `guide`, `constitution`, `capabilities --json` and six read-only MCP resources. For a model change, follow the [single-entry workflow](docs/model-catalog-schema.md#af-01). A model listing grants no permission to send screenshots or call a paid service. Use a separate state directory for isolated checks. Skip `init` and `install` when evaluating a candidate.

## 1. Locate or Bootstrap the Stable Binary

The canonical per-user installation path on Windows is:

```text
%LOCALAPPDATA%\bob-pilot\bin\bob-pilot.exe
```

On a new PC (or after upgrading `dist\bob-pilot.exe`), run the idempotent bootstrap command:

```powershell
.\bob-pilot.exe init
```

This installs the binary to `%LOCALAPPDATA%\bob-pilot\bin\bob-pilot.exe`, creates default `AGENTS.md` / `SKILL.md` rules, detects allowlisted environment keys without reading `.env`, and runs `mcp --self-test`. (Use `.\bob-pilot.exe install` if you only want to copy the binary.)

## 2. Read the Machine-Readable Integration Contract

```powershell
& "$env:LOCALAPPDATA\bob-pilot\bin\bob-pilot.exe" connect --json
```

This prints:
- Exact canonical executable path and `args: ["mcp"]` (stdio MCP `2024-11-05`)
- Ready-to-use snippets for `mcpServers` JSON hosts and Codex TOML
- Tool catalog (**28 tools** grouped by health/policy, background CDP web, desktop visual input, clipboard, **L1 online spreadsheet batch read/fill & `desktop_batch`**, **L2 pure-Rust UIA pseudo-HTML**, and **L3 `desktop_zoom_crop`**)
- Routing guidelines and safety boundaries (including the WeChat PC 4.0 / Feishu zero-UIA redline)

> **Migration note**: If your host still points to the legacy `python -m bob_pilot.mcp_server.server`, replace that entry with `"%LOCALAPPDATA%\bob-pilot\bin\bob-pilot.exe"` and `args: ["mcp"]`.

## 3. Configure Yourself & Verify

1. Register BobPilot as a stdio MCP server using your host's own configuration mechanism.
2. Run the built-in self-test:

```powershell
& "$env:LOCALAPPDATA\bob-pilot\bin\bob-pilot.exe" mcp --self-test
```

3. Reload/restart your MCP host and call `pilot_doctor`. Confirm `"ok": true`, `"tool_count": 28`, and `"runtime": "rust"`.

## 4. Human-in-the-Loop Safety Defaults

- **Web tasks**: prefer `pilot_browser_open` → `pilot_browser_snapshot` → `pilot_browser_act` (runs in background via loopback CDP inside the persistent work Edge profile with zero mouse/focus steal).
- **Online spreadsheets (`<canvas>`)**: NEVER scroll and screenshot cell-by-cell. Use `pilot_sheet_read_tsv` (optional range like `A1:H50`) and `pilot_sheet_fill_cells` / `pilot_desktop_batch`.
- **Standard Windows desktop apps**: prefer `pilot_desktop_inspect_html(hwnd)` for zero-screenshot UIA pseudo-HTML + normalized `0..1000` coords; fall back to `pilot_desktop_capture_window` + `pilot_desktop_zoom_crop` when `quality_score < 0.35`, `uia_timeout`, or `uia_forbidden_process`.
- **WeChat PC 4.0 / Feishu redline**: UIA subtree traversal, Hook injection, local DB/cache reading, and background polling are permanently forbidden.
- **Emergency stop**: MCP callers can trigger `pilot_kill_switch(mode="trigger")` but can **never** reset it (`mode="reset"` returns `isError: true` and requires local human control).
