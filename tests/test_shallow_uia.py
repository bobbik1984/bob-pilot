"""Unit tests for the bounded, isolated shallow UIA helper."""

from __future__ import annotations

import subprocess
import unittest

from bob_pilot.perception.shallow_uia import (
    MAX_ALLOWED_CONTROLS,
    MAX_ALLOWED_DEPTH,
    query_shallow_controls,
)


class ShallowUiaTests(unittest.TestCase):
    def test_rejects_wechat_feishu_and_1password_before_worker(self) -> None:
        called = False

        def _should_not_run(*_args):
            nonlocal called
            called = True
            return {"ok": True, "controls": []}

        for proc, title in (
            ("Weixin.exe", "微信"),
            ("WeChat.exe", "微信"),
            ("Feishu.exe", "飞书"),
            ("1Password.exe", "1Password"),
        ):
            with self.subTest(proc=proc):
                res = query_shallow_controls(
                    hwnd=1234,
                    process_name=proc,
                    window_title=title,
                    runner=_should_not_run,
                )
                self.assertFalse(res.ok)
                self.assertEqual(res.status, "denied")
        self.assertFalse(called)

    def test_clamps_depth_and_controls_and_redacts_password(self) -> None:
        seen_args: dict[str, int | float] = {}

        def _fake_runner(_hwnd: int, d: int, c: int, t: float):
            seen_args["d"] = d
            seen_args["c"] = c
            seen_args["t"] = t
            return {
                "ok": True,
                "controls": [
                    {
                        "name": "PasswordBox",
                        "control_type": "EditControl",
                        "bbox": [0, 0, 100, 30],
                        "is_password": True,
                        "value": "SecretValue123",
                    },
                    {
                        "name": "OK",
                        "control_type": "ButtonControl",
                        "bbox": [10, 40, 80, 70],
                        "is_password": False,
                        "value": "",
                    },
                ],
            }

        res = query_shallow_controls(
            hwnd=1234,
            process_name="notepad.exe",
            window_title="Untitled",
            max_depth=99,
            max_controls=999,
            timeout_s=99.0,
            runner=_fake_runner,
        )
        self.assertTrue(res.ok)
        self.assertEqual(seen_args["d"], MAX_ALLOWED_DEPTH)
        self.assertEqual(seen_args["c"], MAX_ALLOWED_CONTROLS)
        self.assertEqual(res.controls[0].value, "[REDACTED_PASSWORD]")

    def test_timeout_handled_cleanly(self) -> None:
        def _timeout_runner(*_args):
            raise subprocess.TimeoutExpired(cmd="worker", timeout=1.0)

        res = query_shallow_controls(
            hwnd=1234,
            process_name="notepad.exe",
            runner=_timeout_runner,
        )
        self.assertFalse(res.ok)
        self.assertEqual(res.status, "timeout")


if __name__ == "__main__":
    unittest.main()
