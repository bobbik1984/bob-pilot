"""Unit tests for the Even Realities G2 HUD bridge protocol."""

from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from bob_pilot.host.hud_bridge import (
    HUD_MAX_CHARS_PER_LINE,
    HUD_MAX_LINES,
    HudBridgeCoordinator,
    format_g2_hud_card,
)
from bob_pilot.host.safety import KillSwitch
from bob_pilot.security.audit import AuditLogger


class HudBridgeTests(unittest.TestCase):
    def test_hud_card_respects_bounds_and_redacts_secrets(self) -> None:
        card = format_g2_hud_card(
            title="[BobPilot 审批] RED " + "X" * 50,
            body="token=sk-1234567890abcdef " + "说明" * 25,
            hint="轻触放行 | 双击急停",
        )
        self.assertLessEqual(len(card.lines), HUD_MAX_LINES)
        for line in card.lines:
            self.assertLessEqual(len(line), HUD_MAX_CHARS_PER_LINE)
        self.assertNotIn("sk-1234567890abcdef", card.to_text())

    def test_bridge_auth_approve_abort_and_voice_queue(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            ks = KillSwitch()
            bridge = HudBridgeCoordinator(ks, AuditLogger(Path(td) / "audit.jsonl"))

            # Unauthorized caller rejected.
            bad = bridge.handle_event(token="wrong", event_type="temple_double_tap")
            self.assertFalse(bad["ok"])
            self.assertFalse(ks.is_triggered)

            # Approval flow.
            card = bridge.build_approval_card(action="submit_form", target="expense", tier="red")
            mismatch = bridge.handle_event(token=bridge.session_token, event_type="temple_tap", approval_id="appr-bad")
            self.assertFalse(mismatch["ok"])
            ok = bridge.handle_event(token=bridge.session_token, event_type="temple_tap", approval_id=card.approval_id)
            self.assertTrue(ok["ok"])
            self.assertEqual(ok["status"], "approved")

            # Voice command queue (sanitized).
            v = bridge.handle_event(
                token=bridge.session_token,
                event_type="voice_command",
                text="总结一下 Bearer secret1234567890",
            )
            self.assertTrue(v["ok"])
            cmds = bridge.pop_voice_commands()
            self.assertEqual(len(cmds), 1)
            self.assertNotIn("secret1234567890", cmds[0])

            # Double-tap triggers emergency stop immediately.
            abort = bridge.handle_event(token=bridge.session_token, event_type="temple_double_tap")
            self.assertTrue(abort["ok"])
            self.assertTrue(ks.is_triggered)


if __name__ == "__main__":
    unittest.main()
