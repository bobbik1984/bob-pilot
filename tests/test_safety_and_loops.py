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


if __name__ == "__main__":
    unittest.main()
