"""HTTP tests for BobPilot's loopback-only visible desktop UI server."""

from __future__ import annotations

import json
import tempfile
import threading
import unittest
import urllib.error
import urllib.request
from pathlib import Path

from bob_pilot.mcp_server.server import BobPilotMcpService
from bob_pilot.router.brain_store import BrainConfigStore
from bob_pilot.ui.server import BobPilotUiApp, create_http_server


class UiServerTests(unittest.TestCase):
    def setUp(self) -> None:
        self._td = tempfile.TemporaryDirectory()
        root = Path(self._td.name)
        self.svc = BobPilotMcpService(state_root=root)
        self.store = BrainConfigStore(root / "brain.json")
        self.app = BobPilotUiApp(service=self.svc, brain_store=self.store)
        self.server = create_http_server(self.app, host="127.0.0.1", port=0)
        self.base_url = f"http://127.0.0.1:{self.server.server_address[1]}"
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def tearDown(self) -> None:
        self.app.close()
        self.server.shutdown()
        self.server.server_close()
        self._td.cleanup()

    def _req(self, path: str, *, method: str = "GET", body: dict | None = None, token: str | None = None):
        headers = {}
        if token is not None:
            headers["X-BobPilot-Token"] = token
        data = None
        if body is not None:
            data = json.dumps(body).encode("utf-8")
            headers["Content-Type"] = "application/json"
        req = urllib.request.Request(f"{self.base_url}{path}", data=data, headers=headers, method=method)
        try:
            with urllib.request.urlopen(req, timeout=5) as resp:
                return resp.status, resp.read().decode("utf-8")
        except urllib.error.HTTPError as err:
            return err.code, err.read().decode("utf-8")

    def test_refuses_non_loopback_bind(self) -> None:
        with self.assertRaises(ValueError):
            create_http_server(self.app, host="0.0.0.0", port=0)

    def test_refuses_dns_rebinding_host_header(self) -> None:
        req = urllib.request.Request(f"{self.base_url}/", headers={"Host": "evil.example:18790"})
        with self.assertRaises(urllib.error.HTTPError) as ctx:
            urllib.request.urlopen(req, timeout=5)
        self.assertEqual(ctx.exception.code, 403)

    def test_index_serves_and_api_requires_token(self) -> None:
        code, html = self._req("/")
        self.assertEqual(code, 200)
        self.assertIn("BobPilot", html)
        self.assertIn(self.app.session_token, html)

        code_no_tok, _ = self._req("/api/state")
        self.assertEqual(code_no_tok, 403)

        code_ok, raw = self._req("/api/state", token=self.app.session_token)
        self.assertEqual(code_ok, 200)
        st = json.loads(raw)
        self.assertIn("brain", st)
        self.assertEqual(st["brain"]["model"], "gpt-6.2-sol")
        self.assertTrue(all("recommended_models" in p for p in st["brain"]["presets"]))
        self.assertIn("deepseek_harness", st["plugins"])

    def test_brain_update_masks_key_and_kill_switch_toggles(self) -> None:
        code, raw = self._req(
            "/api/brain",
            method="POST",
            body={"provider": "gemini", "api_key": "AIzaSecretValue123456"},
            token=self.app.session_token,
        )
        self.assertEqual(code, 200)
        self.assertNotIn("AIzaSecretValue123456", raw)
        self.assertTrue(json.loads(raw)["brain"]["has_key"])

        code_ks, _ = self._req(
            "/api/actions/kill-switch",
            method="POST",
            body={"mode": "trigger"},
            token=self.app.session_token,
        )
        self.assertEqual(code_ks, 200)
        self.assertTrue(self.svc.kill_switch.is_triggered)

        code_ks2, _ = self._req(
            "/api/actions/kill-switch",
            method="POST",
            body={"mode": "reset"},
            token=self.app.session_token,
        )
        self.assertEqual(code_ks2, 200)
        self.assertFalse(self.svc.kill_switch.is_triggered)

    def test_wechat_crop_rejects_traversal(self) -> None:
        import io
        from PIL import Image
        from bob_pilot.perception.wechat_copilot import CaptureResult

        img = Image.new("RGB", (200, 100), color=(10, 20, 30))
        buf = io.BytesIO()
        img.save(buf, format="PNG")
        self.svc._last_wechat_capture = CaptureResult(
            ok=True, message="ok", width=200, height=100, png_bytes=buf.getvalue()
        )

        bad_code, _ = self._req(
            "/api/actions/wechat-crop",
            method="POST",
            body={"x": 0, "y": 0, "w": 50, "h": 50, "filename": "../evil.png"},
            token=self.app.session_token,
        )
        self.assertEqual(bad_code, 400)

        ok_code, raw = self._req(
            "/api/actions/wechat-crop",
            method="POST",
            body={"x": 10, "y": 10, "w": 50, "h": 40, "filename": "ok_crop.png"},
            token=self.app.session_token,
        )
        self.assertEqual(ok_code, 200)
        self.assertTrue(json.loads(raw)["ok"])

    def test_browser_thread_affinity_is_stable(self) -> None:
        t1 = self.app.run_in_browser_thread(threading.get_ident)
        t2 = self.app.run_in_browser_thread(threading.get_ident)
        self.assertEqual(t1, t2)

    def test_activity_endpoint_and_chat_error_payload(self) -> None:
        from unittest.mock import patch

        code_no_tok, _ = self._req("/api/activity")
        self.assertEqual(code_no_tok, 403)

        self.app.set_activity("正在执行 browser_open...")
        code_ok, raw = self._req("/api/activity", token=self.app.session_token)
        self.assertEqual(code_ok, 200)
        self.assertEqual(json.loads(raw)["activity"], "正在执行 browser_open...")

        with patch.object(self.app.agent_loop, "run", side_effect=RuntimeError("boom context lost")):
            code_chat, raw_chat = self._req(
                "/api/chat",
                method="POST",
                body={"message": "测试"},
                token=self.app.session_token,
            )
        self.assertEqual(code_chat, 200)
        payload = json.loads(raw_chat)
        self.assertFalse(payload["ok"])
        self.assertEqual(payload["status"], "server_error")
        self.assertIn("boom context lost", payload["reply"])
        self.assertEqual(self.app.get_activity(), "")

    def test_hud_page_and_prefs_endpoints(self) -> None:
        code_hud, html = self._req("/hud")
        self.assertEqual(code_hud, 200)
        self.assertIn(self.app.session_token, html)
        self.assertIn("bob-atom-orb", html)
        self.assertIn("orb-fib", html)
        self.assertIn("orb-controls", html)
        self.assertIn("killBtn", html)
        self.assertIn("closeBtn", html)
        self.assertIn("micBtn", html)
        self.assertIn("ctxMenu", html)
        self.assertIn("cancelWorkBtn", html)
        self.assertIn("/api/chat/stream", html)
        self.assertNotIn('id="themeBtn"', html)
        self.assertNotIn('id="langBtn"', html)
        self.assertNotIn('id="modeBtn"', html)
        self.assertNotIn("orb-mist", html)
        self.assertIn("background: transparent", html)
        self.assertNotIn("Alt+Space", html)
        self.assertIn("pywebview-drag-region", html)

        code_no_tok, _ = self._req("/api/hud/prefs")
        self.assertEqual(code_no_tok, 403)

        code_save, raw_save = self._req(
            "/api/hud/prefs",
            method="POST",
            body={"theme": "dark", "lang": "en", "width": 9999, "expanded_height": 100},
            token=self.app.session_token,
        )
        self.assertEqual(code_save, 200)
        saved = json.loads(raw_save)
        self.assertEqual(saved["theme"], "dark")
        self.assertEqual(saved["lang"], "en")
        self.assertEqual(saved["width"], 760)
        self.assertEqual(saved["expanded_height"], 260)

        code_get, raw_get = self._req("/api/hud/prefs", token=self.app.session_token)
        self.assertEqual(code_get, 200)
        self.assertEqual(json.loads(raw_get)["theme"], "dark")

    def test_modes_cancel_voice_and_sse_stream_endpoints(self) -> None:
        import base64
        from unittest.mock import patch

        code_m, raw_m = self._req(
            "/api/modes",
            method="POST",
            body={"control_mode": "tutor", "resource_mode": "eco"},
            token=self.app.session_token,
        )
        self.assertEqual(code_m, 200)
        modes = json.loads(raw_m)["modes"]
        self.assertEqual(modes, {"control_mode": "tutor", "resource_mode": "eco"})
        self.assertEqual(self.svc.get_modes(), {"control_mode": "tutor", "resource_mode": "eco"})

        code_c, raw_c = self._req("/api/chat/cancel", method="POST", body={}, token=self.app.session_token)
        self.assertEqual(code_c, 200)
        self.assertTrue(json.loads(raw_c)["ok"])

        with patch.object(
            self.app.brain_client,
            "transcribe_audio",
            return_value={"ok": True, "transcript": "测试语音", "provider": "gemini", "model": "gemini-4-hydrogen", "cost_usd": 0.001},
        ):
            code_v, raw_v = self._req(
                "/api/voice/transcribe",
                method="POST",
                body={"audio_base64": base64.b64encode(b"fake-webm").decode("ascii"), "mime_type": "audio/webm"},
                token=self.app.session_token,
            )
        self.assertEqual(code_v, 200)
        v_res = json.loads(raw_v)
        self.assertTrue(v_res["ok"])
        self.assertEqual(v_res["transcript"], "测试语音")

        def _fake_run(_msg, *, on_progress=None, on_event=None, **_kw):
            if on_progress:
                on_progress("正在截屏查看...")
            if on_event:
                on_event({"type": "tool", "tool": "desktop_capture_screen", "ok": True, "status": "ok"})
            return {"ok": True, "status": "ok", "reply": "已完成壁纸更换", "tool_events": []}

        with patch.object(self.app.agent_loop, "run", side_effect=_fake_run):
            code_s, raw_s = self._req(
                "/api/chat/stream",
                method="POST",
                body={"message": "换壁纸"},
                token=self.app.session_token,
            )
        self.assertEqual(code_s, 200)
        self.assertIn("event: progress", raw_s)
        self.assertIn("event: tool", raw_s)
        self.assertIn("event: final", raw_s)
        self.assertIn("已完成壁纸更换", raw_s)

    def test_runtime_handle_and_control_tool_endpoint(self) -> None:
        from bob_pilot.ui.server import remove_runtime_handle, write_runtime_handle

        handle_path = write_runtime_handle(
            self.svc.state_root,
            url=self.base_url,
            hud_url=f"{self.base_url}/hud",
            token=self.app.session_token,
        )
        self.assertTrue(handle_path.exists())
        loaded = json.loads(handle_path.read_text(encoding="utf-8"))
        self.assertEqual(loaded["token"], self.app.session_token)
        remove_runtime_handle(self.svc.state_root)
        self.assertFalse(handle_path.exists())

        code_no_tok, _ = self._req("/api/control/tool", method="POST", body={"tool": "budget_status"})
        self.assertEqual(code_no_tok, 403)

        code_bad, _ = self._req("/api/control/tool", method="POST", body={}, token=self.app.session_token)
        self.assertEqual(code_bad, 400)

        code_ok, raw_ok = self._req(
            "/api/control/tool",
            method="POST",
            body={"tool": "budget_status", "args": {}},
            token=self.app.session_token,
        )
        self.assertEqual(code_ok, 200)
        payload = json.loads(raw_ok)
        self.assertTrue(payload["ok"])
        self.assertEqual(payload["tool"], "budget_status")
        self.assertIn("monthly_spend_usd", payload["result"])

    def test_chat_reset_endpoint_requires_token_and_clears_history(self) -> None:
        code_no_tok, _ = self._req("/api/chat/reset", method="POST", body={})
        self.assertEqual(code_no_tok, 403)

        self.app.agent_loop._remember_turn("旧问题", "旧回答")
        self.assertTrue(len(self.app.agent_loop._history) > 0)
        code_ok, raw_ok = self._req("/api/chat/reset", method="POST", body={}, token=self.app.session_token)
        self.assertEqual(code_ok, 200)
        self.assertTrue(json.loads(raw_ok)["ok"])
        self.assertEqual(self.app.agent_loop._history, [])

    def test_channel_modes_and_launch_clean_edge_endpoints(self) -> None:
        from unittest.mock import patch

        code_no_tok, _ = self._req("/api/actions/launch-clean-edge", method="POST", body={})
        self.assertEqual(code_no_tok, 403)

        code_m, raw_m = self._req(
            "/api/modes",
            method="POST",
            body={"browser_mode": "user_edge", "wechat_mode": "draft_assist"},
            token=self.app.session_token,
        )
        self.assertEqual(code_m, 200)
        payload = json.loads(raw_m)
        self.assertEqual(payload["modes"], {"control_mode": "copilot", "resource_mode": "balanced"})
        self.assertEqual(payload["channel_modes"], {"browser_mode": "user_edge", "wechat_mode": "draft_assist"})
        self.assertEqual(self.svc.action_gate.wechat_mode, "draft_assist")

        with patch.object(
            self.svc,
            "launch_clean_edge",
            return_value={"ok": True, "status": "launched", "cdp_url": "http://127.0.0.1:9222"},
        ):
            code_e, raw_e = self._req(
                "/api/actions/launch-clean-edge",
                method="POST",
                body={"url": "https://www.youtube.com/"},
                token=self.app.session_token,
            )
        self.assertEqual(code_e, 200)
        self.assertTrue(json.loads(raw_e)["ok"])


if __name__ == "__main__":
    unittest.main()
