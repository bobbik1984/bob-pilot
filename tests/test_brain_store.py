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
            pub2 = store.update_config(provider="gemini", model="gemini-4-neon")
            self.assertTrue(pub2["has_key"])
            self.assertEqual(store.load().api_key, "AIzaSyFakeKey123456")

            # Switching provider WITHOUT providing a new key clears old key (prevents key exfiltration).
            pub3 = store.update_config(provider="deepseek", model="deepseek-flash")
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

    def test_defaults_and_recommended_models_are_2026_12_active(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            store = BrainConfigStore(Path(td) / "brain_config.json")
            cfg = store.load()
            self.assertEqual(cfg.model, "gpt-6.2-sol")
            presets = {p["id"]: p for p in store.get_public_config()["presets"]}
            self.assertEqual(
                [m["id"] for m in presets["openai"]["recommended_models"]],
                ["gpt-6.2-sol", "gpt-6.3-astra"],
            )
            self.assertEqual(
                [m["id"] for m in presets["gemini"]["recommended_models"]],
                ["gemini-4-hydrogen", "gemini-4-neon", "gemini-4-carbon"],
            )
            self.assertEqual(
                [m["id"] for m in presets["deepseek"]["recommended_models"]],
                ["deepseek-flash", "deepseek-v4-pro"],
            )
            self.assertEqual(presets["custom"]["recommended_models"], [])

    def test_deprecated_unconfigured_model_upgrades_on_load(self) -> None:
        import json

        with tempfile.TemporaryDirectory() as td:
            cfg_path = Path(td) / "brain_config.json"
            cfg_path.write_text(
                json.dumps(
                    {
                        "provider": "openai",
                        "model": "gpt-4o-mini",
                        "base_url": "https://api.openai.com/v1",
                        "api_key": "",
                        "supports_vision": True,
                    }
                ),
                encoding="utf-8",
            )
            store = BrainConfigStore(cfg_path)
            self.assertEqual(store.load().model, "gpt-6.2-sol")

            # Explicit saved key + custom model must be preserved untouched.
            cfg_path.write_text(
                json.dumps(
                    {
                        "provider": "openai",
                        "model": "gpt-4o-mini",
                        "base_url": "https://api.openai.com/v1",
                        "api_key": "sk-user-key-123456",
                        "supports_vision": True,
                    }
                ),
                encoding="utf-8",
            )
            self.assertEqual(store.load().model, "gpt-4o-mini")


if __name__ == "__main__":
    unittest.main()
