"""Unit tests for KillSwitch, DoubleEscDetector, FocusLocks, and StateLoopBreaker."""

from __future__ import annotations

import time
import unittest

from bob_pilot.host.safety import (
    DesktopFocusLock,
    DoubleEscDetector,
    EmergencyStopError,
    FocusLostError,
    ForegroundWindowInfo,
    KillSwitch,
    WebFocusLock,
)
from bob_pilot.runtime.loop_breaker import LoopStatus, StateLoopBreaker, compute_state_fingerprint


class SafetyAndLoopTests(unittest.TestCase):
    def test_kill_switch_stops_immediately(self) -> None:
        ks = KillSwitch()
        ks.assert_active()
        t0 = time.monotonic()
        ks.trigger("user_double_esc")
        elapsed_ms = (time.monotonic() - t0) * 1000.0
        self.assertLess(elapsed_ms, 200.0)
        self.assertTrue(ks.is_triggered)
        with self.assertRaises(EmergencyStopError):
            ks.assert_active()
        ks.reset()
        ks.assert_active()

    def test_double_esc_detector(self) -> None:
        det = DoubleEscDetector(window_ms=400)
        self.assertFalse(det.register_esc(now=1.0))
        self.assertTrue(det.register_esc(now=1.3))
        # Reset after firing.
        self.assertFalse(det.register_esc(now=1.4))
        # Outside window does not trigger.
        self.assertFalse(det.register_esc(now=2.0))

    def test_web_focus_lock_detects_origin_and_page_drift(self) -> None:
        lock = WebFocusLock(context_id="ctx-1", page_id="pg-1", expected_origin="https://app.example.com")
        lock.verify(current_context_id="ctx-1", current_page_id="pg-1", current_url="https://app.example.com/home")
        with self.assertRaises(FocusLostError):
            lock.verify(current_context_id="ctx-1", current_page_id="pg-2", current_url="https://app.example.com/home")
        with self.assertRaises(FocusLostError):
            lock.verify(current_context_id="ctx-1", current_page_id="pg-1", current_url="https://evil.example.net/")
        with self.assertRaises(FocusLostError):
            lock.verify(current_context_id="ctx-2", current_page_id="pg-1", current_url="https://app.example.com/home")

    def test_desktop_focus_lock_detects_focus_loss_and_elevation(self) -> None:
        lock = DesktopFocusLock(expected_hwnd=100, expected_pid=200, expected_process_name="notepad.exe")
        lock.verify(foreground_probe=lambda: ForegroundWindowInfo(hwnd=100, pid=200, process_name="notepad.exe"))
        with self.assertRaises(FocusLostError):
            lock.verify(foreground_probe=lambda: ForegroundWindowInfo(hwnd=999, pid=200, process_name="notepad.exe"))
        with self.assertRaises(FocusLostError):
            lock.verify(
                foreground_probe=lambda: ForegroundWindowInfo(
                    hwnd=100, pid=200, process_name="notepad.exe", is_elevated=True
                )
            )

    def test_loop_breaker_escalate_halt_and_aba(self) -> None:
        fp_a = compute_state_fingerprint("page1", "hello world")
        fp_b = compute_state_fingerprint("page1", "second view")
        breaker = StateLoopBreaker(escalate_after=2, halt_after=3, detect_aba=True)

        self.assertEqual(breaker.record(before_fp=fp_a, action_key="click:1", after_fp=fp_a).status, LoopStatus.OK)
        self.assertEqual(
            breaker.record(before_fp=fp_a, action_key="click:1", after_fp=fp_a).status, LoopStatus.ESCALATE
        )
        self.assertEqual(
            breaker.record(before_fp=fp_a, action_key="click:1", after_fp=fp_a).status, LoopStatus.HALT_STUCK
        )

        breaker.reset()
        self.assertEqual(breaker.record(before_fp=fp_a, action_key="nav:b", after_fp=fp_b).status, LoopStatus.OK)
        self.assertEqual(breaker.record(before_fp=fp_b, action_key="nav:a", after_fp=fp_a).status, LoopStatus.OK)
        res = breaker.record(before_fp=fp_a, action_key="nav:b", after_fp=fp_b)
        self.assertEqual(res.status, LoopStatus.HALT_ABA_CYCLE)

    def test_cross_process_kill_switch_shared_state(self) -> None:
        import tempfile
        from pathlib import Path

        from bob_pilot.mcp_server.server import BobPilotMcpService

        with tempfile.TemporaryDirectory() as td:
            svc_a = BobPilotMcpService(state_root=Path(td))
            svc_b = BobPilotMcpService(state_root=Path(td))
            self.assertFalse(svc_b.kill_switch.is_triggered)

            svc_a.kill_switch.trigger("ui_stop")
            self.assertTrue(svc_b.kill_switch.is_triggered)
            self.assertEqual(svc_b.kill_switch.reason, "ui_stop")
            blocked = svc_b.desktop_list_windows()
            self.assertFalse(blocked["ok"])
            self.assertEqual(blocked["status"], "emergency_stopped")

            svc_a.kill_switch.reset()
            self.assertFalse(svc_b.kill_switch.is_triggered)

    def test_control_mode_blocks_mutating_actions_across_channels(self) -> None:
        import tempfile
        from pathlib import Path
        from unittest.mock import patch

        from bob_pilot.mcp_server.server import BobPilotMcpService

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            for mode, expected_status in (("observe", "mode_observe_only"), ("tutor", "mode_tutor_only")):
                svc.set_modes(control_mode=mode)
                with (
                    patch.object(svc.web_executor, "type_som", side_effect=AssertionError("must not write")) as _t,
                    patch.object(svc.web_executor, "click_som", side_effect=AssertionError("must not click")) as _c,
                    patch.object(svc.web_executor, "goto", side_effect=AssertionError("must not navigate")) as _g,
                ):
                    r1 = svc.browser_act(action="type_som", som_id=1, text="draft")
                    r2 = svc.browser_act(action="click_som", som_id=1)
                    r3 = svc.browser_act(action="goto", url="https://example.com")
                self.assertEqual(r1["status"], expected_status)
                self.assertEqual(r2["status"], expected_status)
                self.assertEqual(r3["status"], expected_status)

                r_rec = svc.recipe_replay(recipe_name="demo")
                self.assertEqual(r_rec["status"], expected_status)
                r_clip = svc.clipboard_stage_draft(text="hello")
                self.assertEqual(r_clip["status"], expected_status)
                r_scroll = svc.desktop_scroll(hwnd=123)
                self.assertEqual(r_scroll["status"], expected_status)
                r_esc = svc.desktop_press_escape(hwnd=123)
                self.assertEqual(r_esc["status"], expected_status)

                if mode == "observe":
                    self.assertEqual(svc.desktop_focus_window(hwnd=123)["status"], "mode_observe_only")
                    self.assertEqual(svc.browser_open(url="https://example.com")["status"], "mode_observe_only")

    def test_compute_roi_changed_static_mark_and_banner(self) -> None:
        import io

        from PIL import Image, ImageDraw

        from bob_pilot.mcp_server.server import _compute_roi_changed

        def _png(img: Image.Image) -> bytes:
            buf = io.BytesIO()
            img.save(buf, format="PNG")
            return buf.getvalue()

        base = Image.new("RGB", (1000, 1000), (240, 240, 240))
        base_png = _png(base)

        # (a) Identical static screen -> False
        self.assertFalse(_compute_roi_changed(base_png, base_png, 500, 500))

        # (b) Small 10x10 mark flipped right at target (500, 500) -> True
        marked = base.copy()
        ImageDraw.Draw(marked).rectangle([495, 495, 505, 505], fill=(20, 20, 20))
        self.assertTrue(_compute_roi_changed(base_png, _png(marked), 500, 500))

        # (c) Unrelated banner flipped at top while target (500, 500) untouched -> False
        banner = base.copy()
        ImageDraw.Draw(banner).rectangle([0, 0, 999, 80], fill=(10, 10, 200))
        self.assertFalse(_compute_roi_changed(base_png, _png(banner), 500, 500))

    def test_idle_task_timeout_resets_only_when_idle(self) -> None:
        import tempfile
        from pathlib import Path
        from unittest.mock import patch

        from bob_pilot.executor.web_executor import ExecutionResult
        from bob_pilot.mcp_server.server import BobPilotMcpService
        from bob_pilot.router.brain_store import BrainConfigStore
        from bob_pilot.runtime.agent_loop import StandaloneAgentLoop

        class _OkBrain:
            def chat_with_tools(self, messages, tools=None, *, image_png_bytes=None):
                return {"ok": True, "content": "已恢复。", "tool_calls": []}

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="openai", api_key="sk-fake1234567890")

            # Idle > 180s with steps=0 resets on new agent_loop.run().
            svc.web_executor.task_state.started_at = time.monotonic() - 200.0
            svc.web_executor.task_state.steps = 0
            res = StandaloneAgentLoop(svc, store, brain_client=_OkBrain()).run("新任务")
            self.assertTrue(res["ok"])
            self.assertLess(svc.web_executor.task_state.elapsed_seconds(), 10.0)

            # Active mid-task (steps=3) must NOT reset on browser_open.
            svc.web_executor.task_state.started_at = time.monotonic() - 200.0
            svc.web_executor.task_state.steps = 3
            with (
                patch.object(svc.session, "open"),
                patch.object(
                    svc.web_executor,
                    "goto",
                    return_value=ExecutionResult(ok=False, status="denied", message="task time limit reached"),
                ),
            ):
                svc.browser_open(url="https://example.com")
            self.assertEqual(svc.web_executor.task_state.steps, 3)
            self.assertGreaterEqual(svc.web_executor.task_state.elapsed_seconds(), 190.0)

    def test_desktop_writer_lock_blocks_concurrent_writer_and_releases(self) -> None:
        import tempfile
        from pathlib import Path
        from unittest.mock import patch

        from bob_pilot.executor.desktop_actuator import DesktopWindowInfo
        from bob_pilot.host.safety import DesktopBusyError, DesktopWriterLock
        from bob_pilot.mcp_server.server import BobPilotMcpService

        with tempfile.TemporaryDirectory() as td:
            lock_path = Path(td) / "desktop_writer.lock"
            lock_a = DesktopWriterLock(lock_path)
            lock_b = DesktopWriterLock(lock_path)
            with lock_a.acquire("task_a"):
                with self.assertRaises(DesktopBusyError):
                    with lock_b.acquire("task_b"):
                        pass
            with lock_b.acquire("task_b"):
                pass

            # Service method returns desktop_busy cleanly when another lock holder owns the file.
            svc = BobPilotMcpService(state_root=Path(td))
            win = DesktopWindowInfo(
                hwnd=555,
                title="Notepad",
                process_name="notepad.exe",
                pid=999,
                left=0,
                top=0,
                right=800,
                bottom=600,
                is_minimized=False,
                is_foreground=True,
            )
            with lock_b.acquire("external"):
                with patch("bob_pilot.mcp_server.server.get_window_info", return_value=win):
                    res = svc.desktop_focus_window(hwnd=555)
            self.assertFalse(res["ok"])
            self.assertEqual(res["status"], "desktop_busy")

    def test_resource_mode_profiles_and_soft_degrade(self) -> None:
        import tempfile
        from pathlib import Path

        from bob_pilot.mcp_server.server import BobPilotMcpService

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            svc.set_modes(resource_mode="eco")
            eco = svc.get_resource_profile()
            self.assertEqual(eco["tier"], "eco")
            self.assertEqual(eco["max_long_edge"], 1024)
            self.assertEqual(eco["keep_last_screenshots"], 1)
            self.assertEqual(eco["max_turns"], 10)
            self.assertTrue(eco["prune_tools"])

            svc.set_modes(resource_mode="balanced")
            bal = svc.get_resource_profile()
            self.assertEqual(bal["tier"], "balanced")
            self.assertEqual(bal["max_long_edge"], 1440)
            self.assertEqual(bal["keep_last_screenshots"], 2)
            self.assertEqual(bal["max_turns"], 16)

            svc.set_modes(resource_mode="live")
            live = svc.get_resource_profile()
            self.assertEqual(live["tier"], "live")
            self.assertEqual(live["max_long_edge"], 1600)
            self.assertEqual(live["post_action_wait_s"], 0.18)

            degraded = svc.get_resource_profile(degraded=True)
            self.assertEqual(degraded["tier"], "eco")


if __name__ == "__main__":
    unittest.main()
