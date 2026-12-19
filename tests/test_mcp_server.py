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

    def test_fastmcp_server_builds(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            server = build_mcp_server(svc)
            self.assertEqual(server.name, "bob-pilot")


if __name__ == "__main__":
    unittest.main()
