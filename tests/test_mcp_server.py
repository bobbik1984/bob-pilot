"""Unit tests for BobPilotMcpService and FastMCP tool registration."""

from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from bob_pilot.mcp_server.server import BobPilotMcpService, build_mcp_server


class McpServerTests(unittest.TestCase):
    def test_service_policy_kill_switch_and_audit(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            doc = svc.doctor()
            self.assertIn("python_version", doc)

            blocked = svc.policy_check(channel="desktop", action="wechat_uia_traverse")
            self.assertFalse(blocked["allowed"])
            self.assertEqual(blocked["tier"], "forbidden")

            allowed = svc.policy_check(channel="web", action="page_snapshot")
            self.assertTrue(allowed["allowed"])

            ks_on = svc.kill_switch_op(mode="trigger", reason="test_stop")
            self.assertTrue(ks_on["triggered"])
            stopped = svc.browser_open(profile_name="work", headless=True)
            self.assertFalse(stopped["ok"])
            self.assertEqual(stopped["status"], "emergency_stopped")

            # MCP callers cannot reset an operator emergency stop without allow_reset.
            denied_reset = svc.kill_switch_op(mode="reset")
            self.assertTrue(denied_reset["triggered"])
            self.assertIn("error", denied_reset)

            # Local human control resets it.
            ks_off = svc.kill_switch_op(mode="reset", allow_reset=True)
            self.assertFalse(ks_off["triggered"])

            entries = svc.audit_tail(limit=10)
            self.assertGreaterEqual(len(entries), 3)

    def test_web_executor_goto_timeout_returns_structured_status(self) -> None:
        from unittest.mock import MagicMock

        from bob_pilot.executor.web_executor import WebExecutor
        from bob_pilot.host.safety import KillSwitch
        from bob_pilot.perception.browser_session import SessionState
        from bob_pilot.security.audit import AuditLogger
        from bob_pilot.security.policy import ActionGate

        with tempfile.TemporaryDirectory() as td:
            fake_page = MagicMock()
            fake_page.url = "https://example.com"
            fake_page.title.return_value = "Example"
            fake_page.goto.side_effect = TimeoutError("timed out")

            fake_session = MagicMock()
            fake_session.state = SessionState.RUNNING
            fake_session.page = fake_page
            fake_session.context_id = "ctx-1"
            fake_session.page_id = "pg-1"

            ex = WebExecutor(
                session=fake_session,
                action_gate=ActionGate(),
                kill_switch=KillSwitch(),
                audit_logger=AuditLogger(Path(td) / "audit.jsonl"),
            )
            res = ex.goto("https://example.com/slow", timeout_ms=1000)
            self.assertFalse(res.ok)
            self.assertEqual(res.status, "timeout")
            self.assertIn("browser stays open", res.message)

    def test_hitl_resume_requires_single_use_token_over_mcp(self) -> None:
        from unittest.mock import MagicMock

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            fake_page = MagicMock()
            fake_page.url = "https://example.com/captcha"
            fake_page.title.return_value = "Verify"
            svc.session._context = MagicMock()
            svc.session._page = fake_page
            svc.session.context_id = "ctx-1"
            svc.session.page_id = "pg-1"
            svc.session.pause_for_human("captcha")
            local_token = svc.session.peek_resume_token_for_local_human()

            denied = svc.hitl_resume(resume_token="")
            self.assertFalse(denied["ok"])
            self.assertEqual(denied["status"], "denied")

            wrong = svc.hitl_resume(resume_token="wrong-token")
            self.assertFalse(wrong["ok"])

            ok = svc.hitl_resume(resume_token=local_token)
            self.assertTrue(ok["ok"])

    def test_fastmcp_server_builds(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            server = build_mcp_server(svc)
            self.assertEqual(server.name, "bob-pilot")

    def test_desktop_click_respects_observe_and_tutor_modes(self) -> None:
        from unittest.mock import patch

        from bob_pilot.executor.desktop_actuator import DesktopWindowInfo

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            fake_win = DesktopWindowInfo(
                hwnd=222,
                title="Settings",
                process_name="ApplicationFrameHost.exe",
                pid=900,
                left=0,
                top=0,
                right=1000,
                bottom=800,
                is_minimized=False,
                is_foreground=True,
            )
            svc.set_modes(control_mode="observe", resource_mode="eco")
            with patch("bob_pilot.mcp_server.server.get_window_info", return_value=fake_win):
                r_obs = svc.desktop_click(x_norm=500, y_norm=500, hwnd=222)
            self.assertFalse(r_obs["ok"])
            self.assertEqual(r_obs["status"], "mode_observe_only")

            svc.set_modes(control_mode="tutor")
            shown: list[tuple] = []
            with (
                patch("bob_pilot.mcp_server.server.get_window_info", return_value=fake_win),
                patch("bob_pilot.mcp_server.server.show_tutor_overlay", side_effect=lambda *a, **k: shown.append((a, k))),
            ):
                r_tut = svc.desktop_click(x_norm=500, y_norm=500, hwnd=222, target_label="个性化")
            self.assertTrue(r_tut["ok"])
            self.assertEqual(r_tut["status"], "tutor_guided")
            self.assertEqual(len(shown), 1)

            # Shallow UIA inspection hard-refuses WeChat.
            wechat_win = DesktopWindowInfo(
                hwnd=333,
                title="微信",
                process_name="Weixin.exe",
                pid=901,
                left=0,
                top=0,
                right=800,
                bottom=700,
                is_minimized=False,
                is_foreground=True,
            )
            with patch("bob_pilot.mcp_server.server.get_window_info", return_value=wechat_win):
                r_wc = svc.desktop_inspect_ui(hwnd=333)
            self.assertFalse(r_wc["ok"])
            self.assertEqual(r_wc["status"], "denied")

    def test_cdp_loopback_validation_and_non_destructive_detach(self) -> None:
        from unittest.mock import MagicMock

        from bob_pilot.perception.browser_session import BrowserSessionManager, SessionState, validate_loopback_cdp_url

        self.assertEqual(validate_loopback_cdp_url("http://127.0.0.1:9222"), "http://127.0.0.1:9222")
        self.assertEqual(validate_loopback_cdp_url("ws://localhost:9222/devtools/browser/abc"), "ws://localhost:9222/devtools/browser/abc")
        with self.assertRaises(ValueError):
            validate_loopback_cdp_url("http://evil.example.com:9222")

        with tempfile.TemporaryDirectory() as td:
            mgr = BrowserSessionManager(Path(td))
            fake_ctx = MagicMock()
            fake_page = MagicMock()
            fake_ctx.new_page.return_value = fake_page
            mgr._context = fake_ctx
            mgr._page = fake_page
            mgr._cdp_owned_page = fake_page
            mgr._playwright = MagicMock()
            mgr.cdp_attached = True
            mgr.background = True
            mgr.state = SessionState.RUNNING

            mgr.adopt_page(fake_page)
            fake_page.bring_to_front.assert_not_called()

            mgr.close()
            fake_page.close.assert_called_once()
            fake_ctx.close.assert_not_called()

    def test_fastmcp_browser_tools_run_off_event_loop_on_single_pw_thread(self) -> None:
        import asyncio
        import threading
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            server = build_mcp_server(svc)
            calls: list[tuple[str, int, bool]] = []
            main_tid = threading.get_ident()

            def _record(name: str):
                def _stub(*_args, **_kwargs):
                    try:
                        asyncio.get_running_loop()
                        has_loop = True
                    except RuntimeError:
                        has_loop = False
                    calls.append((name, threading.get_ident(), has_loop))
                    return {"ok": True, "status": "ok", "tool": name}

                return _stub

            async def _exercise() -> None:
                await server.call_tool("pilot_browser_open", {"url": "https://www.kdocs.cn/"})
                await server.call_tool("pilot_browser_snapshot", {"max_elements": 20})
                await server.call_tool("pilot_browser_act", {"action": "scroll", "dy": 300})

            with (
                patch.object(svc, "browser_open", side_effect=_record("open")),
                patch.object(svc, "browser_snapshot", side_effect=_record("snapshot")),
                patch.object(svc, "browser_act", side_effect=_record("act")),
            ):
                asyncio.run(_exercise())

            self.assertEqual([c[0] for c in calls], ["open", "snapshot", "act"])
            self.assertTrue(all(not has_loop for _, _, has_loop in calls))
            tids = {tid for _, tid, _ in calls}
            self.assertEqual(len(tids), 1)
            self.assertNotIn(main_tid, tids)


if __name__ == "__main__":
    unittest.main()
