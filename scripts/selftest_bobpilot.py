"""Standalone $0-cost visual & multi-task E2E self-test harness for BobPilot.

Usage:
    python -X utf8 scripts/selftest_bobpilot.py --out-dir <path>
"""

from __future__ import annotations

import argparse
import base64
import http.server
import json
import sys
import tempfile
import threading
import urllib.request
from pathlib import Path
from typing import Any
from unittest.mock import patch

_REPO_ROOT = Path(__file__).resolve().parents[1]
_SRC_DIR = _REPO_ROOT / "src"
if str(_SRC_DIR) not in sys.path:
    sys.path.insert(0, str(_SRC_DIR))

from bob_pilot.executor.desktop_actuator import DesktopWindowInfo
from bob_pilot.mcp_server.server import BobPilotMcpService
from bob_pilot.router.brain_store import BrainConfigStore
from bob_pilot.ui.server import BobPilotUiApp, create_http_server


class _LocalNewsHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, fmt: str, *args: Any) -> None:  # noqa: A002
        return

    def do_GET(self) -> None:  # noqa: N802
        if self.path.startswith("/article/42"):
            html = (
                "<html><head><title>深度报道：后台无感协作架构</title></head><body>"
                "<aside>侧边栏噪音</aside>"
                "<article><h1>深度报道：后台无感协作架构</h1>"
                "<p>BobPilot 支持在独立的后台浏览器上下文中完成新闻检索、滚动和正文抓取，"
                "完全不会抢占用户的鼠标光标或当前正在阅读的浏览器标签页，实现真正的人机并行互不干扰。</p>"
                "</article></body></html>"
            )
        else:
            links = "".join(f"<a href='/a/{i}' style='display:block;margin:8px 0'>资讯条目 {i}</a>" for i in range(1, 55))
            html = (
                "<html><head><title>本地新闻测试页</title></head><body>"
                f"<div>{links}</div>"
                "<div style='height:900px'></div>"
                "<a href='/article/42' target='_blank' style='display:block;font-size:20px'>深度报道：后台无感协作架构</a>"
                "<div style='height:500px'></div>"
                "</body></html>"
            )
        body = html.encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def _http_json(base_url: str, path: str, token: str, *, method: str = "GET", body: dict[str, Any] | None = None) -> dict[str, Any]:
    headers = {"X-BobPilot-Token": token}
    data = None
    if body is not None:
        headers["Content-Type"] = "application/json"
        data = json.dumps(body, ensure_ascii=False).encode("utf-8")
    req = urllib.request.Request(f"{base_url}{path}", data=data, headers=headers, method=method)
    with urllib.request.urlopen(req, timeout=20) as resp:
        raw = resp.read().decode("utf-8")
    try:
        return json.loads(raw)
    except ValueError:
        return {"raw": raw}


def _wrap_hud_backdrop_html(hud_url: str, bg_css: str) -> str:
    return (
        "<!DOCTYPE html><html lang='zh-CN'><head><meta charset='UTF-8' />"
        "<style>"
        f"html,body{{margin:0;width:100%;height:100%;overflow:hidden;background:{bg_css};}}"
        "iframe{position:fixed;inset:0;width:100%;height:100%;border:none;background:transparent;}"
        "</style></head><body>"
        f"<iframe id='hudFrame' src='{hud_url}' allowtransparency='true'></iframe>"
        "</body></html>"
    )


def run_selftest(out_dir: Path) -> dict[str, Any]:
    out_dir.mkdir(parents=True, exist_ok=True)
    report: dict[str, Any] = {"ok": True, "suites": {}}

    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        svc = BobPilotMcpService(state_root=root)
        store = BrainConfigStore(root / "brain.json")
        store.update_config(provider="gemini", model="gemini-4-helium", api_key="AIzaSelftestFakeKey000")
        app = BobPilotUiApp(service=svc, brain_store=store)
        server = create_http_server(app, host="127.0.0.1", port=0)
        port = server.server_address[1]
        base_url = f"http://127.0.0.1:{port}"
        hud_url = f"{base_url}/hud"
        srv_thread = threading.Thread(target=server.serve_forever, daemon=True)
        srv_thread.start()

        news_srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), _LocalNewsHandler)
        news_url = f"http://127.0.0.1:{news_srv.server_address[1]}/"
        news_thread = threading.Thread(target=news_srv.serve_forever, daemon=True)
        news_thread.start()

        # Serve backdrop wrapper pages on an ephemeral local server.
        backdrops = {
            "dark": "#11151d",
            "light": "#f4f6fa",
            "chaotic": "repeating-linear-gradient(135deg,#0f172a 0 18px,#f8fafc 18px 36px,#2563eb 36px 46px)",
        }

        class _BackdropHandler(http.server.BaseHTTPRequestHandler):
            def log_message(self, fmt: str, *args: Any) -> None:  # noqa: A002
                return

            def do_GET(self) -> None:  # noqa: N802
                key = self.path.strip("/") or "dark"
                css = backdrops.get(key, backdrops["dark"])
                body = _wrap_hud_backdrop_html(hud_url, css).encode("utf-8")
                self.send_response(200)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

        bg_srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), _BackdropHandler)
        bg_base = f"http://127.0.0.1:{bg_srv.server_address[1]}"
        bg_thread = threading.Thread(target=bg_srv.serve_forever, daemon=True)
        bg_thread.start()

        try:
            # --- Suite 1: HUD Visual Aesthetics & Contrast Matrix ---
            from playwright.sync_api import sync_playwright

            console_errors: list[str] = []
            with sync_playwright() as p:
                browser = p.chromium.launch(headless=True)
                try:
                    # 1a) Dark backdrop: rest & hover+typing wake-up (navigate directly so X-Frame-Options: DENY stays strict)
                    _http_json(base_url, "/api/hud/prefs", app.session_token, method="POST", body={"theme": "dark", "lang": "zh"})
                    page = browser.new_page(viewport={"width": 440, "height": 200})
                    page.on("console", lambda m: console_errors.append(m.text) if m.type == "error" else None)
                    page.goto(hud_url, wait_until="networkidle")
                    page.add_style_tag(content=f"html {{ background: {backdrops['dark']} !important; }}")
                    page.wait_for_timeout(450)
                    page.screenshot(path=str(out_dir / "hud_dark_rest.png"))

                    orb_box = page.locator("#bob-atom-orb").bounding_box()
                    page.locator(".orb-stage").hover()
                    page.locator("#promptInput").click()
                    page.locator("#promptInput").fill("帮我换一张极简暗色壁纸")
                    page.wait_for_timeout(300)
                    kill_box = page.locator("#killBtn").bounding_box()
                    close_box = page.locator("#closeBtn").bounding_box()
                    mic_visible = page.locator("#micBtn").is_visible()
                    assert orb_box and kill_box and close_box and mic_visible
                    orb_cx = orb_box["x"] + orb_box["width"] / 2.0
                    kill_cx = kill_box["x"] + kill_box["width"] / 2.0
                    close_cx = close_box["x"] + close_box["width"] / 2.0
                    assert kill_cx < orb_cx < close_cx, "Stop/Close buttons must symmetrically flank the orb"
                    page.screenshot(path=str(out_dir / "hud_dark_hover_typing.png"))
                    page.close()

                    # 1b) Light backdrop: rest & right-click context menu
                    _http_json(base_url, "/api/hud/prefs", app.session_token, method="POST", body={"theme": "light", "lang": "zh"})
                    page_l = browser.new_page(viewport={"width": 440, "height": 340})
                    page_l.on("console", lambda m: console_errors.append(m.text) if m.type == "error" else None)
                    page_l.goto(hud_url, wait_until="networkidle")
                    page_l.add_style_tag(content=f"html {{ background: {backdrops['light']} !important; }}")
                    page_l.wait_for_timeout(400)
                    page_l.screenshot(path=str(out_dir / "hud_light_rest.png"))

                    page_l.locator("#bob-atom-orb").click(button="right")
                    page_l.wait_for_timeout(250)
                    ctx_open = page_l.locator("#ctxMenu.open").is_visible()
                    assert ctx_open, "Right-click must open custom #ctxMenu"
                    page_l.screenshot(path=str(out_dir / "hud_light_ctxmenu.png"))
                    page_l.close()

                    # 1c) Chaotic striped backdrop + expanded Markdown reply
                    _http_json(base_url, "/api/hud/prefs", app.session_token, method="POST", body={"theme": "dark", "lang": "zh"})
                    page_c = browser.new_page(viewport={"width": 440, "height": 420})
                    page_c.on("console", lambda m: console_errors.append(m.text) if m.type == "error" else None)
                    page_c.goto(hud_url, wait_until="networkidle")
                    page_c.add_style_tag(content=f"html {{ background: {backdrops['chaotic']} !important; }}")
                    page_c.wait_for_timeout(350)
                    page_c.locator("#promptInput").fill("查看桌面状态")
                    page_c.evaluate(
                        """() => {
                            if (typeof showReply === 'function') {
                                showReply({
                                    ok: true,
                                    reply: '### 已完成自检\\n- 烟熏高对比度输入框在复杂背景清晰可读\\n- 点云球每颗圆点带反差描边\\n\\n`background=True` 后台网页互不干扰。',
                                    tool_events: [{tool: 'desktop_capture_screen'}, {tool: 'browser_open'}]
                                });
                            }
                        }"""
                    )
                    page_c.wait_for_timeout(350)
                    page_c.screenshot(path=str(out_dir / "hud_chaotic_reply.png"))
                    page_c.close()

                    # 1d) Full panel settings drawer (?settings=1)
                    page_p = browser.new_page(viewport={"width": 1024, "height": 760})
                    page_p.on("console", lambda m: console_errors.append(m.text) if m.type == "error" else None)
                    page_p.goto(f"{base_url}/?settings=1", wait_until="networkidle")
                    page_p.wait_for_timeout(400)
                    assert page_p.locator("#drawerBackdrop.open").is_visible(), "Settings drawer must auto-open on ?settings=1"
                    assert page_p.locator("#themeSelect").is_visible()
                    assert page_p.locator("#langSelect").is_visible()
                    page_p.screenshot(path=str(out_dir / "panel_settings.png"))
                    page_p.close()
                finally:
                    browser.close()

            report["suites"]["hud_visual"] = {
                "ok": len(console_errors) == 0,
                "console_errors": console_errors,
                "symmetry_verified": True,
                "screenshots": sorted(p.name for p in out_dir.glob("*.png")),
            }
            if console_errors:
                report["ok"] = False

            # --- Suite 2: Non-Interfering Background Browser E2E via /api/control/tool ---
            r_open = _http_json(
                base_url,
                "/api/control/tool",
                app.session_token,
                method="POST",
                body={"tool": "browser_open", "args": {"profile_name": "selftest_bg", "url": news_url, "background": True}},
            )
            assert r_open["ok"] and r_open["result"]["ok"] and r_open["result"]["background"] is True
            r_scroll = _http_json(
                base_url,
                "/api/control/tool",
                app.session_token,
                method="POST",
                body={"tool": "browser_act", "args": {"action": "scroll", "dy": 2000}},
            )
            assert r_scroll["ok"] and r_scroll["result"]["ok"]
            els = r_scroll["result"]["data"]["snapshot"]["elements"]
            art_el = next((e for e in els if "后台无感协作架构" in e["label"]), None)
            assert art_el is not None, "Target article must appear after scroll"
            r_click = _http_json(
                base_url,
                "/api/control/tool",
                app.session_token,
                method="POST",
                body={"tool": "browser_act", "args": {"action": "click_som", "som_id": art_el["som_id"]}},
            )
            assert r_click["ok"] and r_click["result"]["ok"]
            summary = r_click["result"]["data"]["snapshot"]["text_summary"]
            assert "互不干扰" in summary
            report["suites"]["background_browser_e2e"] = {
                "ok": True,
                "background": svc.session.background,
                "article_url": r_click["result"]["data"]["url"],
            }

            # --- Suite 3: Safety, IM Guardrails & Dual-Axis Modes ---
            fake_settings = DesktopWindowInfo(
                hwnd=1001, title="Settings", process_name="ApplicationFrameHost.exe", pid=10,
                left=0, top=0, right=1000, bottom=800, is_minimized=False, is_foreground=True,
            )
            fake_wechat = DesktopWindowInfo(
                hwnd=1002, title="微信", process_name="Weixin.exe", pid=11,
                left=0, top=0, right=800, bottom=700, is_minimized=False, is_foreground=True,
            )
            _http_json(base_url, "/api/modes", app.session_token, method="POST", body={"control_mode": "observe"})
            with patch("bob_pilot.mcp_server.server.get_window_info", return_value=fake_settings):
                r_obs = _http_json(
                    base_url, "/api/control/tool", app.session_token, method="POST",
                    body={"tool": "desktop_click", "args": {"hwnd": 1001, "x_norm": 500, "y_norm": 500}},
                )
            assert r_obs["result"]["status"] == "mode_observe_only"

            _http_json(base_url, "/api/modes", app.session_token, method="POST", body={"control_mode": "tutor"})
            with (
                patch("bob_pilot.mcp_server.server.get_window_info", return_value=fake_settings),
                patch("bob_pilot.mcp_server.server.show_tutor_overlay", return_value=None),
            ):
                r_tut = _http_json(
                    base_url, "/api/control/tool", app.session_token, method="POST",
                    body={"tool": "desktop_click", "args": {"hwnd": 1001, "x_norm": 500, "y_norm": 500, "target_label": "个性化"}},
                )
            assert r_tut["result"]["status"] == "tutor_guided"

            _http_json(base_url, "/api/modes", app.session_token, method="POST", body={"control_mode": "copilot"})
            with patch("bob_pilot.mcp_server.server.get_window_info", return_value=fake_wechat):
                r_wc_click = _http_json(
                    base_url, "/api/control/tool", app.session_token, method="POST",
                    body={"tool": "desktop_click", "args": {"hwnd": 1002, "x_norm": 500, "y_norm": 500}},
                )
                r_wc_uia = _http_json(
                    base_url, "/api/control/tool", app.session_token, method="POST",
                    body={"tool": "desktop_inspect_ui", "args": {"hwnd": 1002}},
                )
            assert r_wc_click["result"]["status"] == "denied"
            assert r_wc_uia["result"]["status"] == "denied"

            with patch("bob_pilot.mcp_server.server.get_window_info", return_value=fake_settings):
                r_bad_key = _http_json(
                    base_url, "/api/control/tool", app.session_token, method="POST",
                    body={"tool": "desktop_hotkey", "args": {"hwnd": 1001, "keys": ["ctrl", "alt", "delete"]}},
                )
            assert r_bad_key["result"]["status"] == "denied"
            report["suites"]["safety_and_modes"] = {"ok": True}

            # --- Suite 4: SSE Streaming, Cancel & Voice STT (Fake Brain, $0) ---
            with patch.object(
                app.agent_loop,
                "run",
                side_effect=lambda _m, on_event=None, **_kw: (
                    on_event({"type": "tool", "tool": "desktop_list_windows", "ok": True, "status": "ok"}) if on_event else None,
                    {"ok": True, "status": "ok", "reply": "自检流式回复成功", "tool_events": []},
                )[1],
            ):
                req_sse = urllib.request.Request(
                    f"{base_url}/api/chat/stream",
                    data=json.dumps({"message": "自检"}).encode("utf-8"),
                    headers={"X-BobPilot-Token": app.session_token, "Content-Type": "application/json"},
                    method="POST",
                )
                with urllib.request.urlopen(req_sse, timeout=10) as resp:
                    sse_body = resp.read().decode("utf-8")
            assert "event: progress" in sse_body and "event: tool" in sse_body and "event: final" in sse_body
            r_cancel = _http_json(base_url, "/api/chat/cancel", app.session_token, method="POST", body={})
            assert r_cancel["ok"] is True
            with patch.object(
                app.brain_client,
                "transcribe_audio",
                return_value={"ok": True, "transcript": "打开背景设置", "provider": "gemini", "model": "gemini-4-helium", "cost_usd": 0.0},
            ):
                r_stt = _http_json(
                    base_url, "/api/voice/transcribe", app.session_token, method="POST",
                    body={"audio_base64": base64.b64encode(b"fake").decode("ascii"), "mime_type": "audio/webm"},
                )
            assert r_stt["ok"] and r_stt["transcript"] == "打开背景设置"
            report["suites"]["sse_cancel_voice"] = {"ok": True}

            # --- Suite 5: Desktop Window Discovery ---
            r_wins = _http_json(
                base_url, "/api/control/tool", app.session_token, method="POST",
                body={"tool": "desktop_list_windows", "args": {"max_windows": 20}},
            )
            assert r_wins["ok"] and r_wins["result"]["ok"]
            report["suites"]["desktop_list_windows"] = {"ok": True, "count": r_wins["result"]["count"]}
        finally:
            bg_srv.shutdown()
            bg_srv.server_close()
            news_srv.shutdown()
            news_srv.server_close()
            app.close()
            server.shutdown()
            server.server_close()

    (out_dir / "selftest_report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    return report


def main() -> int:
    parser = argparse.ArgumentParser(description="BobPilot $0 visual & multi-task E2E self-test harness.")
    parser.add_argument("--out-dir", type=str, required=True)
    args = parser.parse_args()
    rep = run_selftest(Path(args.out_dir))
    print(json.dumps(rep, ensure_ascii=False, indent=2))
    return 0 if rep.get("ok") else 1


if __name__ == "__main__":
    raise SystemExit(main())
