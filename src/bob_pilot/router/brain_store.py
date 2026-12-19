"""Secure BYOK multi-provider Brain configuration store and OpenAI-compatible client.

Supported presets:
- openai (ChatGPT / OpenAI API, vision capable)
- gemini (Google Gemini OpenAI-compatible endpoint, vision capable)
- deepseek (DeepSeek API, text/OCR/AXTree mode)
- custom (Any user-provided http(s) OpenAI-compatible endpoint)

Hard invariants:
- API keys are stored ONLY in the local user state dir JSON file (never .env, never repo).
- `get_public_config()` NEVER returns the raw API key (only `has_key` + masked preview).
- No automatic reads of environment variables or `.env` files.
"""

from __future__ import annotations

import base64
import json
import uuid
from dataclasses import dataclass
from pathlib import Path
from typing import Any
from urllib.parse import urlparse

from bob_pilot.perception.desktop_vision import downscale_image
from bob_pilot.security.audit import sanitize_text
from bob_pilot.security.policy import BudgetLedger

BRAIN_PRESETS: dict[str, dict[str, Any]] = {
    "openai": {
        "id": "openai",
        "label": "OpenAI API (ChatGPT)",
        "base_url": "https://api.openai.com/v1",
        "default_model": "gpt-4o-mini",
        "supports_vision": True,
    },
    "gemini": {
        "id": "gemini",
        "label": "Google Gemini API",
        "base_url": "https://generativelanguage.googleapis.com/v1beta/openai/",
        "default_model": "gemini-2.5-flash",
        "supports_vision": True,
    },
    "deepseek": {
        "id": "deepseek",
        "label": "DeepSeek API",
        "base_url": "https://api.deepseek.com/v1",
        "default_model": "deepseek-chat",
        "supports_vision": False,
    },
    "custom": {
        "id": "custom",
        "label": "Custom OpenAI-Compatible",
        "base_url": "",
        "default_model": "",
        "supports_vision": True,
    },
}


def mask_api_key(key: str) -> str:
    """Return a non-recoverable masked preview of an API key."""
    if not key:
        return ""
    if len(key) >= 10:
        return f"{key[:4]}••••{key[-4:]}"
    return "••••"


def _validate_base_url(url: str) -> str:
    cleaned = url.strip()
    if not cleaned:
        return ""
    parsed = urlparse(cleaned)
    scheme = parsed.scheme.lower()
    host = (parsed.hostname or "").lower()
    if scheme not in {"http", "https"} or not parsed.netloc:
        raise ValueError(f"Invalid base_url (must be http/https): {cleaned!r}")
    if scheme == "http" and host not in {"127.0.0.1", "localhost", "::1"}:
        raise ValueError("Remote custom base_url must use https:// to protect API keys")
    return cleaned


def _origin_of(url: str) -> str:
    parsed = urlparse(url)
    if not parsed.scheme or not parsed.netloc:
        return ""
    return f"{parsed.scheme.lower()}://{parsed.netloc.lower()}"


def _scrub_secret(msg: str, secret: str) -> str:
    out = sanitize_text(msg)
    if secret and len(secret) >= 4:
        out = out.replace(secret, "[REDACTED]")
    return out


@dataclass(frozen=True)
class BrainConfig:
    provider: str = "openai"
    model: str = "gpt-4o-mini"
    base_url: str = "https://api.openai.com/v1"
    api_key: str = ""
    supports_vision: bool = True

    def to_public_dict(self) -> dict[str, Any]:
        return {
            "provider": self.provider,
            "model": self.model,
            "base_url": self.base_url,
            "supports_vision": self.supports_vision,
            "has_key": bool(self.api_key),
            "key_masked": mask_api_key(self.api_key),
            "presets": list(BRAIN_PRESETS.values()),
        }


class BrainConfigStore:
    """Atomic UTF-8 JSON persistence for BYOK Brain settings."""

    def __init__(self, config_path: Path) -> None:
        self.config_path = Path(config_path)

    def load(self) -> BrainConfig:
        if not self.config_path.exists():
            return BrainConfig()
        try:
            data = json.loads(self.config_path.read_text(encoding="utf-8"))
            if not isinstance(data, dict):
                return BrainConfig()
            provider = str(data.get("provider", "openai"))
            if provider not in BRAIN_PRESETS:
                provider = "custom"
            preset = BRAIN_PRESETS[provider]
            return BrainConfig(
                provider=provider,
                model=str(data.get("model") or preset["default_model"]),
                base_url=str(data.get("base_url") or preset["base_url"]),
                api_key=str(data.get("api_key", "")),
                supports_vision=bool(data.get("supports_vision", preset["supports_vision"])),
            )
        except (OSError, ValueError, TypeError):
            return BrainConfig()

    def get_public_config(self) -> dict[str, Any]:
        return self.load().to_public_dict()

    def update_config(
        self,
        *,
        provider: str,
        model: str = "",
        base_url: str = "",
        api_key: str | None = None,
        clear_key: bool = False,
        supports_vision: bool | None = None,
    ) -> dict[str, Any]:
        if provider not in BRAIN_PRESETS:
            raise ValueError(f"Unsupported provider: {provider!r}")
        current = self.load()
        preset = BRAIN_PRESETS[provider]

        final_model = model.strip() or preset["default_model"] or current.model
        raw_url = base_url.strip() or preset["base_url"]
        final_url = _validate_base_url(raw_url)
        if not final_url:
            raise ValueError("base_url is required for custom provider")

        if clear_key:
            final_key = ""
        elif api_key is not None and api_key.strip():
            final_key = api_key.strip()
        elif provider == current.provider and _origin_of(final_url) == _origin_of(current.base_url):
            final_key = current.api_key
        else:
            # Never carry a stored key across provider or base_url origin changes.
            final_key = ""

        final_vision = bool(preset["supports_vision"]) if supports_vision is None else bool(supports_vision)

        cfg = BrainConfig(
            provider=provider,
            model=final_model,
            base_url=final_url,
            api_key=final_key,
            supports_vision=final_vision,
        )
        self.config_path.parent.mkdir(parents=True, exist_ok=True)
        tmp_path = self.config_path.with_suffix(f"{self.config_path.suffix}.{uuid.uuid4().hex[:8]}.tmp")
        tmp_path.write_text(
            json.dumps(
                {
                    "provider": cfg.provider,
                    "model": cfg.model,
                    "base_url": cfg.base_url,
                    "api_key": cfg.api_key,
                    "supports_vision": cfg.supports_vision,
                },
                ensure_ascii=False,
                indent=2,
            ),
            encoding="utf-8",
        )
        tmp_path.replace(self.config_path)
        return cfg.to_public_dict()


def _shrink_png_for_vision(png_bytes: bytes, max_long_edge: int = 1280) -> bytes:
    import io

    from PIL import Image

    img = Image.open(io.BytesIO(png_bytes)).convert("RGB")
    img = downscale_image(img, max_long_edge=max_long_edge)
    buf = io.BytesIO()
    img.save(buf, format="PNG")
    return buf.getvalue()


class BrainClient:
    """OpenAI-compatible multi-provider client gated by BudgetLedger."""

    def __init__(self, store: BrainConfigStore, budget_ledger: BudgetLedger) -> None:
        self.store = store
        self.budget_ledger = budget_ledger

    def chat_with_tools(
        self,
        messages: list[dict[str, Any]],
        tools: list[dict[str, Any]] | None = None,
        *,
        image_png_bytes: bytes | None = None,
        estimated_cost_usd: float = 0.005,
        timeout: float = 30.0,
    ) -> dict[str, Any]:
        cfg = self.store.load()
        if not cfg.api_key:
            return {"ok": False, "error": "No API key configured for the selected Brain provider"}

        allowed, _degrade, reason = self.budget_ledger.check(estimated_cost_usd)
        if not allowed:
            return {"ok": False, "error": f"Blocked by budget guard: {reason}"}

        try:
            req_messages = list(messages)
            if image_png_bytes and cfg.supports_vision and req_messages:
                shrunk = _shrink_png_for_vision(image_png_bytes, max_long_edge=1280)
                b64 = base64.b64encode(shrunk).decode("ascii")
                last = dict(req_messages[-1])
                text_part = str(last.get("content", ""))
                last["content"] = [
                    {"type": "text", "text": text_part},
                    {"type": "image_url", "image_url": {"url": f"data:image/png;base64,{b64}"}},
                ]
                req_messages[-1] = last

            from openai import OpenAI

            client = OpenAI(api_key=cfg.api_key, base_url=cfg.base_url, timeout=timeout)
            kwargs: dict[str, Any] = {"model": cfg.model, "messages": req_messages}
            if tools:
                kwargs["tools"] = tools

            resp = client.chat.completions.create(**kwargs)
            choice = resp.choices[0].message
            tool_calls = []
            for tc in getattr(choice, "tool_calls", None) or []:
                tool_calls.append(
                    {
                        "id": str(tc.id),
                        "name": str(tc.function.name),
                        "arguments": str(tc.function.arguments or "{}"),
                    }
                )
            self.budget_ledger.record_spend(estimated_cost_usd)
            return {
                "ok": True,
                "content": str(choice.content or ""),
                "tool_calls": tool_calls,
                "provider": cfg.provider,
                "model": cfg.model,
            }
        except Exception as exc:
            return {"ok": False, "error": _scrub_secret(str(exc), cfg.api_key)}

    def test_connection(self, *, timeout: float = 15.0) -> dict[str, Any]:
        """Explicit user-triggered connectivity check (never runs automatically)."""
        cfg = self.store.load()
        if not cfg.api_key:
            return {"ok": False, "error": "Please enter and save an API Key first."}
        try:
            from openai import OpenAI

            client = OpenAI(api_key=cfg.api_key, base_url=cfg.base_url, timeout=timeout)
            resp = client.models.list()
            sample = sorted(m.id for m in resp.data)[:10]
            return {
                "ok": True,
                "provider": cfg.provider,
                "model": cfg.model,
                "sample_models": sample,
            }
        except Exception as exc:
            return {"ok": False, "error": _scrub_secret(str(exc), cfg.api_key)}
