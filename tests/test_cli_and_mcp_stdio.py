"""CLI smoke tests and real subprocess MCP stdio JSON-RPC handshake test."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import unittest
from pathlib import Path

_SRC_DIR = str(Path(__file__).resolve().parents[1] / "src")


class CliAndMcpStdioTests(unittest.TestCase):
    def test_cli_feishu_and_budget_status(self) -> None:
        env = os.environ.copy()
        env["PYTHONPATH"] = _SRC_DIR
        for subcmd in ("feishu-status", "budget-status", "recipe-list"):
            proc = subprocess.run(
                [sys.executable, "-X", "utf8", "-m", "bob_pilot.cli", subcmd],
                env=env,
                capture_output=True,
                text=True,
                encoding="utf-8",
                timeout=15,
            )
            self.assertEqual(proc.returncode, 0, msg=proc.stderr)
            json.loads(proc.stdout)

    def test_cli_wechat_check_wait_zero_runs_cleanly(self) -> None:
        env = os.environ.copy()
        env["PYTHONPATH"] = _SRC_DIR
        proc = subprocess.run(
            [sys.executable, "-X", "utf8", "-m", "bob_pilot.cli", "wechat-check", "--wait-seconds", "0"],
            env=env,
            capture_output=True,
            text=True,
            encoding="utf-8",
            timeout=15,
        )
        self.assertEqual(proc.returncode, 0, msg=proc.stderr)
        self.assertIn("微信只读检测结果", proc.stdout)

    def test_real_mcp_stdio_handshake_and_tools_list(self) -> None:
        env = os.environ.copy()
        env["PYTHONPATH"] = _SRC_DIR
        proc = subprocess.Popen(
            [sys.executable, "-X", "utf8", "-m", "bob_pilot.mcp_server.server"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            env=env,
        )
        try:
            assert proc.stdin is not None and proc.stdout is not None
            init_req = {
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": {"name": "bob-pilot-test", "version": "0.1.0"},
                },
            }
            proc.stdin.write(json.dumps(init_req) + "\n")
            proc.stdin.flush()
            init_resp = json.loads(proc.stdout.readline())
            self.assertEqual(init_resp.get("id"), 1)
            self.assertIn("result", init_resp)

            proc.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n")
            proc.stdin.write(json.dumps({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}) + "\n")
            proc.stdin.flush()
            tools_resp = json.loads(proc.stdout.readline())
            self.assertEqual(tools_resp.get("id"), 2)
            tool_names = {t["name"] for t in tools_resp["result"]["tools"]}
            expected = {
                "pilot_doctor",
                "pilot_policy_check",
                "pilot_kill_switch",
                "pilot_browser_open",
                "pilot_browser_snapshot",
                "pilot_browser_act",
                "pilot_hitl_resume",
                "pilot_wechat_capture_readonly",
                "pilot_wechat_crop_image",
                "pilot_clipboard_stage_draft",
                "pilot_audit_tail",
                "pilot_desktop_capture_diff",
                "pilot_feishu_status",
                "pilot_recipe_list",
                "pilot_recipe_replay",
                "pilot_budget_status",
            }
            self.assertTrue(expected.issubset(tool_names), msg=f"Missing tools: {expected - tool_names}")
        finally:
            if proc.stdin:
                proc.stdin.close()
            if proc.stdout:
                proc.stdout.close()
            if proc.stderr:
                proc.stderr.close()
            proc.terminate()
            proc.wait(timeout=5)


if __name__ == "__main__":
    unittest.main()
