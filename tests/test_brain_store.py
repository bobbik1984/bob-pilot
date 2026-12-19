"""Unit tests for BrainConfigStore and BrainClient masking/budget/vision behavior."""

from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from bob_pilot.router.brain_store import BrainConfigStore, mask_api_key


class BrainStoreTests(unittest.TestCase):
    def test_mask_api_key(self) -> None:
        self.assertEqual(mask_api_key(""), "")
        self.assertEqual(mask_api_key("short"), "••••")
        self.assertEqual(mask_api_key("sk-1234567890abcd"), "sk-1••••abcd")

    def test_update_preserves_key_and_never_leaks_raw(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            store = BrainConfigStore(Path(td) / "brain_config.json")
            pub = store.update_config(provider="gemini", api_key="AIzaSyFakeKey123456")
            self.assertTrue(pub["has_key"])
            self.assertNotIn("AIzaSyFakeKey123456", str(pub))
            self.assertTrue(pub["supports_vision"])

            # Partial update on SAME provider & origin preserves key intact.
            pub2 = store.update_config(provider="gemini", model="gemini-2.5-pro")
            self.assertTrue(pub2["has_key"])
            self.assertEqual(store.load().api_key, "AIzaSyFakeKey123456")

            # Switching provider WITHOUT providing a new key clears old key (prevents key exfiltration).
            pub3 = store.update_config(provider="deepseek", model="deepseek-chat")
            self.assertFalse(pub3["has_key"])
            self.assertFalse(pub3["supports_vision"])
            self.assertEqual(store.load().api_key, "")

            # Remote plaintext HTTP custom URL rejected.
            with self.assertRaises(ValueError):
                store.update_config(provider="custom", base_url="http://remote.example.com/v1", model="x")

    def test_rejects_invalid_base_url(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            store = BrainConfigStore(Path(td) / "brain_config.json")
            with self.assertRaises(ValueError):
                store.update_config(provider="custom", base_url="file:///etc/passwd", model="x")


if __name__ == "__main__":
    unittest.main()
