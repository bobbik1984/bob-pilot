"""Loopback-only HTTP server powering BobPilot's visible desktop window.

Security invariants:
- Binds strictly to `127.0.0.1` (refuses non-loopback hosts).
- Every `/api/*` request requires a per-launch random `X-BobPilot-Token` header.
- API keys are NEVER returned in plaintext (`has_key` + masked preview only).
- HITL resume uses the server-side private token when triggered by the local human UI button.
"""

from __future__ import annotations

import base64
import concurrent.futures
import hmac
import http.server
import json
import os
import queue
import secrets
import shutil
import subprocess
import sys
import threading
import time
import webbrowser
from pathlib import Path
from typing import Any

from bob_pilot.doctor import collect_environment_report
from bob_pilot.host.voice_ptt import VoicePttController
from bob_pilot.mcp_server.server import BobPilotMcpService
from bob_pilot.router.brain_store import BrainClient, BrainConfigStore
from bob_pilot.runtime.agent_loop import StandaloneAgentLoop
from bob_pilot.security.audit import sanitize_text
from bob_pilot.ui.hud_window import clamp_prefs, launch_hud_window

_STATIC_HTML = Path(__file__).resolve().parent / "static" / "index.html"
_HUD_HTML = Path(__file__).resolve().parent / "static" / "hud.html"
_LOOPBACK_HOSTS = frozenset({"127.0.0.1", "localhost"})


def write_runtime_handle(state_root: Path, *, url: str, hud_url: str, token: str) -> Path:
    """Persist loopback control handle inside the user's private state_root."""
    p = Path(state_root) / "runtime.json"
    p.parent.mkdir(parents=True, exist_ok=True)
    tmp = p.with_suffix(".tmp")
    payload = {
        "pid": os.getpid(),
        "url": url,
        "hud_url": hud_url,
        "token": token,
        "started_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }
    tmp.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")
    tmp.replace(p)
    return p


def remove_runtime_handle(state_root: Path) -> None:
    """Remove the runtime handle cleanly on shutdown."""
    try:
        (Path(state_root) / "runtime.json").unlink(missing_ok=True)
    except OSError:
        pass


def _build_plugin_snippets() -> dict[str, str]:
    repo_src = str(Path(__file__).resolve().parents[2]).replace("\\", "/")
    mcp_json = json.dumps(
        {
            "mcpServers": {
                "bob-pilot": {
                    "command": "python",
                    "args": ["-X", "utf8", "-m", "bob_pilot.mcp_server.server"],
                    "env": {"PYTHONPATH": repo_src},
                }
            }
        },
        ensure_ascii=False,
        indent=2,
    )
    codex_toml = (
        '[mcp_servers.bob_pilot]\n'
        'command = "python"\n'
        'args = ["-X", "utf8", "-m", "bob_pilot.mcp_server.server"]\n'
        'startup_timeout_sec = 30\n\n'
        '[mcp_servers.bob_pilot.env]\n'
        f'PYTHONPATH = "{repo_src}"\n'
    )
    return {
        "deepseek_harness": mcp_json,
        "bob_agent": mcp_json,
        "antigravity": mcp_json,
        "codex_cli": codex_toml,
    }


class BobPilotUiApp:
    """Testable application state backing BobPilot's local HTTP UI."""

    def __init__(
        self,
        service: BobPilotMcpService | None = None,
        brain_store: BrainConfigStore | None = None,
        *,
        session_token: str | None = None,
        brain_client: Any = None,
    ) -> None:
        self.service = service or BobPilotMcpService()
        self.brain_store = brain_store or BrainConfigStore(self.service.state_root / "brain_config.json")
        self.brain_client = brain_client or BrainClient(self.brain_store, self.service.budget_ledger)
        self.agent_loop = StandaloneAgentLoop(self.service, self.brain_store, brain_client=self.brain_client)
        self.session_token = session_token or secrets.token_urlsafe(24)
        self._activity_lock = threading.Lock()
        self.current_activity: str = ""
        self._cancel_lock = threading.Lock()
        self._active_cancel_event: threading.Event | None = None
        self.voice_ptt = VoicePttController(self.service.kill_switch)
        self._browser_executor = concurrent.futures.ThreadPoolExecutor(
            max_workers=1,
            thread_name_prefix="bobpilot-pw",
        )
        # Restore persisted dual-axis & channel modes into the active MCP service.
        saved_prefs = self.get_hud_prefs()
        self.service.set_modes(
            control_mode=saved_prefs.get("control_mode"),
            resource_mode=saved_prefs.get("resource_mode"),
            browser_mode=saved_prefs.get("browser_mode"),
            wechat_mode=saved_prefs.get("wechat_mode"),
        )

    def start_chat_cancel_token(self) -> threading.Event:
        ev = threading.Event()
        with self._cancel_lock:
            self._active_cancel_event = ev
        return ev

    def finish_chat_cancel_token(self, ev: threading.Event) -> None:
        with self._cancel_lock:
            if self._active_cancel_event is ev:
                self._active_cancel_event = None

    def cancel_active_chat(self) -> bool:
        with self._cancel_lock:
            if self._active_cancel_event is not None:
                self._active_cancel_event.set()
                return True
        return False

    def set_activity(self, text: str) -> None:
        with self._activity_lock:
            self.current_activity = str(text or "")[:160]

    def get_activity(self) -> str:
        with self._activity_lock:
            return self.current_activity

    def _hud_prefs_path(self) -> Path:
        return self.service.state_root / "hud_prefs.json"

    def get_hud_prefs(self) -> dict[str, Any]:
        p = self._hud_prefs_path()
        if not p.exists():
            return clamp_prefs(None).to_dict()
        try:
            data = json.loads(p.read_text(encoding="utf-8"))
            return clamp_prefs(data if isinstance(data, dict) else None).to_dict()
        except (OSError, ValueError, TypeError):
            return clamp_prefs(None).to_dict()

    def update_hud_prefs(self, patch: dict[str, Any]) -> dict[str, Any]:
        merged = self.get_hud_prefs()
        for k in (
            "x",
            "y",
            "width",
            "expanded_height",
            "theme",
            "lang",
            "control_mode",
            "resource_mode",
            "browser_mode",
            "wechat_mode",
        ):
            if k in patch:
                merged[k] = patch[k]
        cleaned = clamp_prefs(merged).to_dict()
        self.service.set_modes(
            control_mode=cleaned.get("control_mode"),
            resource_mode=cleaned.get("resource_mode"),
            browser_mode=cleaned.get("browser_mode"),
            wechat_mode=cleaned.get("wechat_mode"),
        )
        p = self._hud_prefs_path()
        p.parent.mkdir(parents=True, exist_ok=True)
        tmp = p.with_suffix(".tmp")
        tmp.write_text(json.dumps(cleaned, ensure_ascii=False, indent=2), encoding="utf-8")
        tmp.replace(p)
        return cleaned

    def run_in_browser_thread(self, fn: Any, *args: Any, **kwargs: Any) -> Any:
        """Keep sync_playwright calls pinned to one dedicated OS thread."""
        return self._browser_executor.submit(fn, *args, **kwargs).result()

    def close(self) -> None:
        try:
            self._browser_executor.submit(self.service.session.close).result(timeout=5)
        except Exception:
            pass
        self._browser_executor.shutdown(wait=False)

    def get_state(self) -> dict[str, Any]:
        doc = collect_environment_report().to_dict()
        return {
            "doctor": {
                "os": f"{doc['os_name']} {doc['os_release']}",
                "python_version": doc["python_version"],
                "browsers": doc.get("browsers", {}),
            },
            "brain": self.brain_store.get_public_config(),
            "budget": self.service.budget_status(),
            "kill_switch": self.service.kill_switch.status(),
            "session_state": self.service.session.state.value,
            "pause_info": (
                {
                    "reason": self.service.session.pause_info.reason,
                    "url": self.service.session.pause_info.url,
                    "pending_action": self.service.session.pause_info.pending_action,
                }
                if self.service.session.pause_info
                else None
            ),
            "feishu": self.service.feishu_status(),
            "recipes": self.service.recipe_list(),
            "has_wechat_capture": self.service._last_wechat_capture is not None,
            "activity": self.get_activity(),
            "modes": self.service.get_modes(),
            "channel_modes": self.service.get_channel_modes(),
            "plugins": _build_plugin_snippets(),
        }

    def render_index_html(self) -> bytes:
        raw = _STATIC_HTML.read_text(encoding="utf-8")
        injected = raw.replace("__BOB_PILOT_TOKEN__", self.session_token)
        return injected.encode("utf-8")

    def render_hud_html(self) -> bytes:
        raw = _HUD_HTML.read_text(encoding="utf-8")
        injected = raw.replace("__BOB_PILOT_TOKEN__", self.session_token)
        return injected.encode("utf-8")


def create_http_server(
    app: BobPilotUiApp,
    *,
    host: str = "127.0.0.1",
    port: int = 18790,
) -> http.server.ThreadingHTTPServer:
    if host not in _LOOPBACK_HOSTS:
        raise ValueError(f"Refusing to bind UI server to non-loopback host: {host!r}")

    class _Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, fmt: str, *args) -> None:  # noqa: A002
            return

        def _send_json(self, code: int, payload: dict[str, Any]) -> None:
            body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
            self.send_response(code)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def _check_host(self) -> bool:
            host_hdr = (self.headers.get("Host") or "").strip().lower()
            allowed_hosts = {
                f"127.0.0.1:{self.server.server_address[1]}",
                f"localhost:{self.server.server_address[1]}",
                "127.0.0.1",
                "localhost",
            }
            if host_hdr and host_hdr not in allowed_hosts:
                self._send_json(403, {"ok": False, "error": "forbidden: invalid Host header"})
                return False
            return True

        def _check_auth(self) -> bool:
            if not self._check_host():
                return False
            origin = (self.headers.get("Origin") or "").strip().lower()
            if origin:
                allowed_origins = {
                    f"http://127.0.0.1:{self.server.server_address[1]}",
                    f"http://localhost:{self.server.server_address[1]}",
                }
                if origin not in allowed_origins:
                    self._send_json(403, {"ok": False, "error": "forbidden: cross-origin request rejected"})
                    return False
            provided = self.headers.get("X-BobPilot-Token", "")
            if not provided or not hmac.compare_digest(
                provided.encode("utf-8"), app.session_token.encode("utf-8")
            ):
                self._send_json(403, {"ok": False, "error": "forbidden: invalid session token"})
                return False
            return True

        def _read_json(self, *, max_bytes: int = 2 * 1024 * 1024) -> dict[str, Any]:
            length = int(self.headers.get("Content-Length", "0") or "0")
            if length > max_bytes:
                raise ValueError("Request body too large")
            if length <= 0:
                return {}
            data = json.loads(self.rfile.read(length).decode("utf-8"))
            if not isinstance(data, dict):
                raise ValueError("JSON body must be an object")
            return data

        def do_GET(self) -> None:  # noqa: N802
            if not self._check_host():
                return
            if self.path == "/" or self.path.startswith("/?"):
                body = app.render_index_html()
                self.send_response(200)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.send_header("Cache-Control", "no-store")
                self.send_header("X-Frame-Options", "DENY")
                self.send_header("X-Content-Type-Options", "nosniff")
                self.send_header(
                    "Content-Security-Policy",
                    "default-src 'self'; img-src 'self' data:; media-src 'self' blob:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; frame-ancestors 'none'",
                )
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
                return

            if self.path == "/hud" or self.path.startswith("/hud?"):
                body = app.render_hud_html()
                self.send_response(200)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.send_header("Cache-Control", "no-store")
                self.send_header("X-Frame-Options", "DENY")
                self.send_header("X-Content-Type-Options", "nosniff")
                self.send_header(
                    "Content-Security-Policy",
                    "default-src 'self'; img-src 'self' data:; media-src 'self' blob:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; frame-ancestors 'none'",
                )
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
                return

            if self.path == "/api/state":
                if not self._check_auth():
                    return
                self._send_json(200, app.get_state())
                return

            if self.path == "/api/hud/prefs":
                if not self._check_auth():
                    return
                self._send_json(200, app.get_hud_prefs())
                return

            if self.path == "/api/activity":
                if not self._check_auth():
                    return
                self._send_json(200, {"ok": True, "activity": app.get_activity()})
                return

            self._send_json(404, {"ok": False, "error": "not_found"})

        def do_POST(self) -> None:  # noqa: N802
            if not self._check_auth():
                try:
                    raw_len = int(self.headers.get("Content-Length", "0") or 0)
                    if 0 < raw_len <= 65536:
                        self.rfile.read(raw_len)
                except Exception:
                    pass
                return
            try:
                max_len = 8 * 1024 * 1024 if self.path == "/api/voice/transcribe" else 2 * 1024 * 1024
                body = self._read_json(max_bytes=max_len)
            except Exception as exc:
                self._send_json(400, {"ok": False, "error": str(exc)})
                return

            if self.path == "/api/modes":
                patch = {}
                for k in ("control_mode", "resource_mode", "browser_mode", "wechat_mode"):
                    if k in body:
                        patch[k] = body[k]
                prefs = app.update_hud_prefs(patch)
                self._send_json(
                    200,
                    {
                        "ok": True,
                        "modes": {
                            "control_mode": prefs["control_mode"],
                            "resource_mode": prefs["resource_mode"],
                        },
                        "channel_modes": {
                            "browser_mode": prefs["browser_mode"],
                            "wechat_mode": prefs["wechat_mode"],
                        },
                    },
                )
                return

            if self.path == "/api/actions/launch-clean-edge":
                url = str(body.get("url", "https://www.youtube.com/") or "https://www.youtube.com/")
                try:
                    port_num = int(body.get("port", 9222))
                except (TypeError, ValueError):
                    port_num = 9222
                self._send_json(200, app.service.launch_clean_edge(url=url, port=port_num))
                return

            if self.path == "/api/chat/cancel":
                cancelled = app.cancel_active_chat()
                app.set_activity("")
                self._send_json(200, {"ok": True, "cancelled": cancelled})
                return

            if self.path == "/api/chat/reset":
                app.agent_loop.clear_history()
                self._send_json(200, {"ok": True})
                return

            if self.path == "/api/control/tool":
                tool_name = str(body.get("tool", "") or "").strip()
                raw_args = body.get("args")
                tool_args = raw_args if isinstance(raw_args, dict) else {}
                if not tool_name:
                    self._send_json(400, {"ok": False, "error": "tool name is required"})
                    return
                try:
                    result = app.run_in_browser_thread(app.agent_loop._dispatch_tool, tool_name, tool_args)
                    self._send_json(200, {"ok": True, "tool": tool_name, "result": result})
                except Exception as exc:
                    err = sanitize_text(str(exc))
                    self._send_json(200, {"ok": False, "tool": tool_name, "error": err})
                return

            if self.path == "/api/voice/transcribe":
                b64_audio = str(body.get("audio_base64", "") or "").strip()
                mime_type = str(body.get("mime_type", "audio/webm") or "audio/webm")
                if not b64_audio:
                    self._send_json(400, {"ok": False, "status": "empty_audio", "error": "audio_base64 is required"})
                    return
                try:
                    audio_bytes = base64.b64decode(b64_audio, validate=False)
                except Exception:
                    self._send_json(400, {"ok": False, "status": "invalid_audio", "error": "Invalid base64 audio"})
                    return
                press = app.voice_ptt.press_ptt()
                if not press.ok:
                    self._send_json(200, {"ok": False, "status": "ptt_blocked", "error": press.reason})
                    return
                captured: dict[str, Any] = {}

                def _stt(raw_bytes: bytes) -> str:
                    res = app.brain_client.transcribe_audio(raw_bytes, mime_type=mime_type)
                    captured.update(res)
                    if not res.get("ok"):
                        raise RuntimeError(str(res.get("error", "stt_failed")))
                    return str(res.get("transcript", ""))

                rel = app.voice_ptt.release_ptt(audio_bytes, _stt)
                if not rel.ok:
                    self._send_json(
                        200,
                        {
                            "ok": False,
                            "status": captured.get("status", "stt_error"),
                            "error": captured.get("error", rel.reason),
                        },
                    )
                    return
                self._send_json(
                    200,
                    {
                        "ok": True,
                        "status": "ok",
                        "transcript": rel.transcript,
                        "provider": captured.get("provider", ""),
                        "model": captured.get("model", ""),
                        "cost_usd": captured.get("cost_usd", 0.0),
                    },
                )
                return

            if self.path == "/api/chat/stream":
                message = str(body.get("message", ""))
                attach_wechat = bool(body.get("attach_last_wechat_image", False))
                img_bytes = None
                if attach_wechat and app.service._last_wechat_capture is not None:
                    img_bytes = app.service._last_wechat_capture.png_bytes

                ev_queue: queue.Queue[tuple[str, dict[str, Any]] | None] = queue.Queue()
                cancel_ev = app.start_chat_cancel_token()

                def _emit_sse(event_name: str, payload: dict[str, Any]) -> None:
                    ev_queue.put((event_name, payload))

                def _worker() -> None:
                    app.set_activity("正在思考下一步...")
                    _emit_sse("progress", {"text": "正在思考下一步..."})
                    try:
                        res = app.run_in_browser_thread(
                            app.agent_loop.run,
                            message,
                            image_png_bytes=img_bytes,
                            on_progress=app.set_activity,
                            on_event=lambda ev: _emit_sse(str(ev.get("type", "progress")), ev),
                            cancel_event=cancel_ev,
                        )
                        _emit_sse("final", res)
                    except Exception as exc:
                        err = sanitize_text(str(exc))
                        _emit_sse(
                            "final",
                            {"ok": False, "status": "server_error", "reply": f"执行出错：{err}", "error": err},
                        )
                    finally:
                        app.finish_chat_cancel_token(cancel_ev)
                        app.set_activity("")
                        ev_queue.put(None)

                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream; charset=utf-8")
                self.send_header("Cache-Control", "no-store")
                self.send_header("Connection", "close")
                self.end_headers()

                threading.Thread(target=_worker, daemon=True, name="bobpilot-sse").start()
                while True:
                    item = ev_queue.get()
                    if item is None:
                        break
                    ev_name, data = item
                    chunk = f"event: {ev_name}\ndata: {json.dumps(data, ensure_ascii=False)}\n\n".encode("utf-8")
                    try:
                        self.wfile.write(chunk)
                        self.wfile.flush()
                    except (BrokenPipeError, ConnectionResetError, OSError):
                        cancel_ev.set()
                        break
                return

            if self.path == "/api/hud/prefs":
                try:
                    self._send_json(200, {"ok": True, **app.update_hud_prefs(body)})
                except Exception as exc:
                    self._send_json(400, {"ok": False, "error": sanitize_text(str(exc))})
                return

            if self.path == "/api/brain":
                try:
                    pub = app.brain_store.update_config(
                        provider=str(body.get("provider", "openai")),
                        model=str(body.get("model", "")),
                        base_url=str(body.get("base_url", "")),
                        api_key=str(body["api_key"]) if "api_key" in body and body["api_key"] is not None else None,
                        clear_key=bool(body.get("clear_key", False)),
                        supports_vision=body["supports_vision"] if "supports_vision" in body else None,
                    )
                    self._send_json(200, {"ok": True, "brain": pub})
                except Exception as exc:
                    self._send_json(400, {"ok": False, "error": str(exc)})
                return

            if self.path == "/api/brain/test":
                self._send_json(200, app.brain_client.test_connection())
                return

            if self.path == "/api/chat":
                message = str(body.get("message", ""))
                attach_wechat = bool(body.get("attach_last_wechat_image", False))
                img_bytes = None
                if attach_wechat and app.service._last_wechat_capture is not None:
                    img_bytes = app.service._last_wechat_capture.png_bytes
                app.set_activity("正在思考下一步...")
                cancel_ev = app.start_chat_cancel_token()
                try:
                    res = app.run_in_browser_thread(
                        app.agent_loop.run,
                        message,
                        image_png_bytes=img_bytes,
                        on_progress=app.set_activity,
                        cancel_event=cancel_ev,
                    )
                    self._send_json(200, res)
                except Exception as exc:
                    err = sanitize_text(str(exc))
                    self._send_json(
                        200,
                        {"ok": False, "status": "server_error", "reply": f"执行出错：{err}", "error": err},
                    )
                finally:
                    app.finish_chat_cancel_token(cancel_ev)
                    app.set_activity("")
                return

            if self.path == "/api/actions/wechat-capture":
                try:
                    res = app.service.wechat_capture_readonly(
                        window_title_hint="微信",
                        wait_seconds=float(body.get("wait_seconds", 3.0)),
                        include_ocr=bool(body.get("include_ocr", True)),
                        include_base64=True,
                    )
                    self._send_json(200, res)
                except Exception as exc:
                    err = sanitize_text(str(exc))
                    self._send_json(200, {"ok": False, "status": "error", "message": err})
                return

            if self.path == "/api/actions/wechat-crop":
                try:
                    cx = int(body.get("x", 0))
                    cy = int(body.get("y", 0))
                    cw = int(body.get("w", 100))
                    ch = int(body.get("h", 100))
                except (TypeError, ValueError):
                    self._send_json(400, {"ok": False, "error": "x, y, w, h must be integers"})
                    return
                res = app.service.wechat_crop_last_capture(
                    x=cx,
                    y=cy,
                    w=cw,
                    h=ch,
                    filename=str(body.get("filename", "wechat_crop.png")),
                )
                self._send_json(200 if res.get("ok") else 400, res)
                return

            if self.path == "/api/actions/clipboard-draft":
                res = app.service.clipboard_stage_draft(text=str(body.get("text", "")))
                self._send_json(200, res)
                return

            if self.path == "/api/actions/browser-open":
                url = str(body.get("url", "https://www.feishu.cn/messenger/"))
                profile = str(body.get("profile", "work"))
                try:
                    res = app.run_in_browser_thread(
                        app.service.browser_open, profile_name=profile, url=url, headless=False
                    )
                    self._send_json(200, res)
                except Exception as exc:
                    err = sanitize_text(str(exc))
                    self._send_json(200, {"ok": False, "status": "error", "message": err})
                return

            if self.path == "/api/actions/hitl-resume":
                # Local authenticated human UI button supplies the private server-side token.
                continue_task = bool(body.get("continue_task", False))

                def _resume_on_pw_thread() -> dict[str, Any]:
                    tok = app.service.session.peek_resume_token_for_local_human()
                    res = app.service.web_executor.resume(resume_token=tok, require_token=True)
                    if res.ok and continue_task and app.agent_loop.get_pending_hitl_task() is not None:
                        cont = app.agent_loop.continue_after_hitl(on_progress=app.set_activity)
                        return {
                            "ok": bool(cont.get("ok", False)),
                            "status": str(cont.get("status", "ok")),
                            "message": res.message,
                            "continued": True,
                            "reply": str(cont.get("reply", "")),
                            "tool_events": cont.get("tool_events", []),
                            "approval_card": cont.get("approval_card"),
                        }
                    return {
                        "ok": res.ok,
                        "status": res.status,
                        "message": res.message,
                        "continued": False,
                        "has_pending_task": app.agent_loop.get_pending_hitl_task() is not None,
                    }

                try:
                    self._send_json(200, app.run_in_browser_thread(_resume_on_pw_thread))
                except Exception as exc:
                    err = sanitize_text(str(exc))
                    self._send_json(200, {"ok": False, "status": "error", "message": err})
                return

            if self.path == "/api/actions/kill-switch":
                mode = str(body.get("mode", "status"))
                reason = str(body.get("reason", "ui_emergency_stop"))
                res = app.service.kill_switch_op(mode=mode, reason=reason, allow_reset=True)
                self._send_json(200, {"ok": True, "kill_switch": res})
                return

            self._send_json(404, {"ok": False, "error": "not_found"})

    return http.server.ThreadingHTTPServer((host, int(port)), _Handler)


def _open_app_window(url: str) -> None:
    """Open a clean chromeless Edge/Chrome app window on Windows, else default browser."""
    if sys.platform == "win32":
        for exe in ("msedge.exe", "chrome.exe"):
            path = shutil.which(exe)
            if not path:
                for base in (r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", r"C:\Program Files\Google\Chrome\Application\chrome.exe"):
                    if Path(base).is_file() and exe.split(".")[0] in base.lower():
                        path = base
                        break
            if path:
                try:
                    subprocess.Popen([path, f"--app={url}"])
                    return
                except OSError:
                    continue
    webbrowser.open(url)


def serve_ui(*, port: int = 18790, open_window: bool = True, mode: str = "hud") -> int:
    app = BobPilotUiApp()
    server = create_http_server(app, host="127.0.0.1", port=port)
    actual_port = server.server_address[1]
    full_url = f"http://127.0.0.1:{actual_port}/"
    hud_url = f"http://127.0.0.1:{actual_port}/hud"
    clean_mode = str(mode or "hud").lower()
    write_runtime_handle(app.service.state_root, url=full_url, hud_url=hud_url, token=app.session_token)

    if clean_mode == "hud" and open_window:
        print(f"BobPilot 旋转原子球悬浮桌宠已启动：{hud_url}（按 Alt+Space 呼出/隐藏，右键打开设置）")
        srv_thread = threading.Thread(target=server.serve_forever, daemon=True, name="bobpilot-http")
        srv_thread.start()
        try:
            launched = launch_hud_window(
                hud_url,
                full_url=full_url,
                prefs_getter=app.get_hud_prefs,
                prefs_saver=app.update_hud_prefs,
                open_full_fn=_open_app_window,
            )
            if not launched:
                print("未检测到可用的 WebView2/pywebview 运行时，已自动回退到完整桌面窗口。")
                _open_app_window(full_url)
                srv_thread.join()
        except KeyboardInterrupt:
            print("\n正在安全关闭 BobPilot...")
        finally:
            remove_runtime_handle(app.service.state_root)
            server.shutdown()
            app.close()
            server.server_close()
        return 0

    print(f"BobPilot 可视化界面已启动：{full_url}（仅本机 127.0.0.1 可访问，Ctrl+C 退出）")
    if open_window:
        threading.Timer(0.4, lambda: _open_app_window(full_url)).start()
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("\n正在安全关闭 BobPilot...")
    finally:
        remove_runtime_handle(app.service.state_root)
        app.close()
        server.server_close()
    return 0
