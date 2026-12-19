"""Unit tests for the zero-GPU PTT voice controller."""

from __future__ import annotations

import unittest

from bob_pilot.host.safety import KillSwitch
from bob_pilot.host.voice_ptt import VoicePttController, VoiceState


class VoicePttTests(unittest.TestCase):
    def test_full_ptt_cycle_and_follow_up_auto_sleep(self) -> None:
        ks = KillSwitch()
        ctrl = VoicePttController(ks, follow_up_seconds=10.0)
        self.assertEqual(ctrl.state, VoiceState.IDLE)

        p = ctrl.press_ptt(now=100.0)
        self.assertTrue(p.ok)
        self.assertEqual(ctrl.state, VoiceState.LISTENING_PTT)

        r = ctrl.release_ptt(b"pcm16", lambda _b: "打开飞书网页版", now=101.0)
        self.assertTrue(r.ok)
        self.assertEqual(r.transcript, "打开飞书网页版")
        self.assertEqual(ctrl.state, VoiceState.FOLLOW_UP_WINDOW)
        self.assertTrue(ctrl.check_follow_up_active(now=105.0))
        self.assertFalse(ctrl.check_follow_up_active(now=115.0))
        self.assertEqual(ctrl.state, VoiceState.IDLE)

    def test_tts_half_duplex_ducking_blocks_ptt(self) -> None:
        ctrl = VoicePttController(KillSwitch())
        ctrl.enter_tts_playback()
        p = ctrl.press_ptt()
        self.assertFalse(p.ok)
        self.assertEqual(p.state, VoiceState.MUTED_TTS_DUCKING)
        ctrl.exit_tts_playback(now=10.0)
        self.assertEqual(ctrl.state, VoiceState.IDLE)

    def test_kill_switch_blocks_ptt(self) -> None:
        ks = KillSwitch()
        ks.trigger("double_esc")
        ctrl = VoicePttController(ks)
        p = ctrl.press_ptt()
        self.assertFalse(p.ok)
        self.assertEqual(ctrl.state, VoiceState.IDLE)


if __name__ == "__main__":
    unittest.main()
