"""Unit tests for the compliant Feishu dual-track connector."""

from __future__ import annotations

import os
import unittest
from unittest.mock import patch

from bob_pilot.perception.feishu_connector import FeishuDualTrackAdapter, detect_feishu_channel


class FeishuConnectorTests(unittest.TestCase):
    def test_desktop_gui_always_denied(self) -> None:
        adapter = FeishuDualTrackAdapter()
        d = adapter.check_desktop_gui_gate("click_element")
        self.assertFalse(d.allowed)
        self.assertEqual(d.rule_id, "feishu_no_desktop_gui")

    def test_send_message_requires_human_confirm(self) -> None:
        adapter = FeishuDualTrackAdapter()
        blocked = adapter.check_send_gate(target="team_chat", summary="hello", human_confirmed=False)
        self.assertFalse(blocked.allowed)
        self.assertTrue(blocked.requires_human_confirm)
        allowed = adapter.check_send_gate(target="team_chat", summary="hello", human_confirmed=True)
        self.assertTrue(allowed.allowed)

    def test_detect_channel_fallback_and_api(self) -> None:
        with patch.dict(os.environ, {}, clear=True), patch("shutil.which", return_value=None):
            st = detect_feishu_channel()
            self.assertEqual(st.active_track, "web_client")
            self.assertFalse(st.desktop_gui_allowed)

        with patch.dict(os.environ, {"FEISHU_APP_ID": "cli_test"}, clear=True), patch("shutil.which", return_value=None):
            st = detect_feishu_channel()
            self.assertEqual(st.active_track, "web_client")
            self.assertFalse(st.api_credentials_ready)

        with patch.dict(os.environ, {"FEISHU_APP_ID": "cli_test", "FEISHU_APP_SECRET": "sec_test"}, clear=True):
            st = detect_feishu_channel()
            self.assertEqual(st.active_track, "official_api")
            self.assertTrue(st.api_credentials_ready)


if __name__ == "__main__":
    unittest.main()
