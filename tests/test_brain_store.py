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
                ["gpt-6.2-sol", "gpt-6.1-terra", "gpt-6.3-astra"],
            )
            self.assertEqual(
                [m["id"] for m in presets["gemini"]["recommended_models"]],
                ["gemini-4-hydrogen", "gemini-4-helium", "gemini-4-neon", "gemini-4-carbon"],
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

    def test_chat_with_tools_preserves_thought_signature_and_appends_user_image_after_tool(self) -> None:
        import io
        from types import SimpleNamespace
        from unittest.mock import patch

        from openai.types.chat import ChatCompletionMessage
        from PIL import Image

        from bob_pilot.router.brain_store import BrainClient
        from bob_pilot.security.policy import BudgetLedger

        img = Image.new("RGB", (64, 64), color=(10, 20, 30))
        buf = io.BytesIO()
        img.save(buf, format="PNG")
        png_bytes = buf.getvalue()

        captured_kwargs: list[dict] = []
        fake_msg = ChatCompletionMessage.model_validate(
            {
                "role": "assistant",
                "content": None,
                "tool_calls": [
                    {
                        "id": "call_sig_1",
                        "type": "function",
                        "function": {"name": "wechat_capture_readonly", "arguments": "{}"},
                        "extra_content": {"google": {"thought_signature": "SIG_XYZ_999"}},
                    }
                ],
            }
        )

        class _FakeCompletions:
            def create(self, **kwargs):
                captured_kwargs.append(kwargs)
                return SimpleNamespace(choices=[SimpleNamespace(message=fake_msg)])

        class _FakeOpenAI:
            def __init__(self, **_kwargs):
                self.chat = SimpleNamespace(completions=_FakeCompletions())

        with tempfile.TemporaryDirectory() as td:
            store = BrainConfigStore(Path(td) / "brain_config.json")
            store.update_config(provider="gemini", model="gemini-4-hydrogen", api_key="AIzaFakeKey123456")
            client = BrainClient(store, BudgetLedger())
            messages = [
                {"role": "system", "content": "sys"},
                {"role": "user", "content": "看微信"},
                {"role": "tool", "tool_call_id": "call_0", "content": "{\"ok\": true}"},
            ]
            with patch("openai.OpenAI", _FakeOpenAI):
                res = client.chat_with_tools(messages, image_png_bytes=png_bytes)

            self.assertTrue(res["ok"])
            self.assertEqual(
                res["tool_calls"][0]["extra_content"]["google"]["thought_signature"],
                "SIG_XYZ_999",
            )
            self.assertEqual(
                res["assistant_message"]["tool_calls"][0]["extra_content"]["google"]["thought_signature"],
                "SIG_XYZ_999",
            )
            sent_messages = captured_kwargs[0]["messages"]
            # Must NOT mutate the `role: "tool"` message; must append a new `role: "user"` multimodal message.
            self.assertEqual(sent_messages[2]["role"], "tool")
            self.assertIsInstance(sent_messages[2]["content"], str)
            self.assertEqual(sent_messages[-1]["role"], "user")
            self.assertEqual(sent_messages[-1]["content"][1]["type"], "image_url")

    def test_compute_usage_cost_and_transcribe_audio_mocks(self) -> None:
        import io
        import json
        from types import SimpleNamespace
        from unittest.mock import patch

        from bob_pilot.router.brain_store import BrainClient, compute_usage_cost_usd
        from bob_pilot.security.policy import BudgetLedger

        # Gemini 4 Helium: $2/1M input, $10/1M output.
        self.assertAlmostEqual(compute_usage_cost_usd("gemini-4-helium", 1000, 500), 0.007, places=6)

        with tempfile.TemporaryDirectory() as td:
            store = BrainConfigStore(Path(td) / "brain_config.json")
            ledger = BudgetLedger()
            client = BrainClient(store, ledger)

            # DeepSeek reports graceful unsupported STT error.
            store.update_config(provider="deepseek", api_key="sk-ds-fake123456")
            r_ds = client.transcribe_audio(b"audio-bytes")
            self.assertFalse(r_ds["ok"])
            self.assertEqual(r_ds["status"], "stt_unsupported_provider")

            # Gemini STT via header x-goog-api-key.
            store.update_config(provider="gemini", model="gemini-4-hydrogen", api_key="AIzaFakeKey123456")
            seen_headers: dict[str, str] = {}

            class _FakeResp:
                def __enter__(self):
                    return self

                def __exit__(self, *_a):
                    return False

                def read(self):
                    return json.dumps(
                        {
                            "candidates": [{"content": {"parts": [{"text": "帮我换一张壁纸"}]}}],
                            "usageMetadata": {"promptTokenCount": 500, "candidatesTokenCount": 100},
                        }
                    ).encode("utf-8")

            def _fake_urlopen(req, timeout=30.0):
                seen_headers.update(dict(req.header_items()))
                self.assertNotIn("AIzaFakeKey123456", req.full_url)
                return _FakeResp()

            with patch("urllib.request.urlopen", side_effect=_fake_urlopen):
                r_gem = client.transcribe_audio(b"webm-fake")
            self.assertTrue(r_gem["ok"])
            self.assertEqual(r_gem["transcript"], "帮我换一张壁纸")
            self.assertGreater(ledger.monthly_spend_usd, 0.0)

            # OpenAI STT via audio.transcriptions.create.
            store.update_config(provider="openai", model="gpt-6.2-sol", api_key="sk-oa-fake123456")

            class _FakeOpenAI:
                def __init__(self, **_kw):
                    self.audio = SimpleNamespace(
                        transcriptions=SimpleNamespace(
                            create=lambda **_args: SimpleNamespace(text="打开系统设置")
                        )
                    )

            with patch("openai.OpenAI", _FakeOpenAI):
                r_oa = client.transcribe_audio(b"webm-fake")
            self.assertTrue(r_oa["ok"])
            self.assertEqual(r_oa["transcript"], "打开系统设置")

    def test_per_provider_key_slots_isolate_and_preserve(self) -> None:
        from bob_pilot.router.brain_store import compute_usage_cost_usd

        self.assertAlmostEqual(compute_usage_cost_usd("gpt-6.1-terra", 1000, 1000), 0.006, places=6)

        with tempfile.TemporaryDirectory() as td:
            store = BrainConfigStore(Path(td) / "brain_config.json")
            store.update_config(provider="gemini", model="gemini-4-helium", api_key="AIzaGeminiKey111111")
            pub_ds = store.update_config(provider="deepseek", model="deepseek-flash")
            self.assertFalse(pub_ds["has_key"])
            self.assertEqual(store.load().api_key, "")

            pub_oa = store.update_config(provider="openai", model="gpt-6.1-terra", api_key="sk-OpenAIKey222222")
            self.assertTrue(pub_oa["has_key"])
            self.assertEqual(pub_oa["configured_providers"], ["gemini", "openai"])

            pub_gem = store.update_config(provider="gemini", model="gemini-4-helium")
            self.assertTrue(pub_gem["has_key"])
            self.assertEqual(store.load().api_key, "AIzaGeminiKey111111")
            self.assertNotIn("sk-OpenAIKey222222", str(pub_gem))


if __name__ == "__main__":
    unittest.main()
