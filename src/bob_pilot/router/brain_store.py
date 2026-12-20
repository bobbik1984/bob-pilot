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
from bob_pilot.security.policy import BudgetLedger, TaskBudgetState

BRAIN_PRESETS: dict[str, dict[str, Any]] = {
    "openai": {
        "id": "openai",
        "label": "OpenAI API (ChatGPT)",
        "base_url": "https://api.openai.com/v1",
        "default_model": "gpt-6.2-sol",
        "supports_vision": True,
        "recommended_models": [
            {
                "id": "gpt-6.2-sol",
                "label": "GPT-6.2 Sol",
                "tier": "recommended",
                "supports_vision": True,
                "hint": "均衡主力 · 视觉/Agent ($1.5/$6)",
            },
            {
                "id": "gpt-6.1-terra",
                "label": "GPT-6.1 Terra",
                "tier": "computer_use",
                "supports_vision": True,
                "hint": "Computer Use 专精 · 低延迟视觉 ($1/$5)",
            },
            {
                "id": "gpt-6.3-astra",
                "label": "GPT-6.3 Astra",
                "tier": "flagship",
                "supports_vision": True,
                "hint": "旗舰长任务 · 多模态 ($8/$40)",
            },
        ],
    },
    "gemini": {
        "id": "gemini",
        "label": "Google Gemini API",
        "base_url": "https://generativelanguage.googleapis.com/v1beta/openai/",
        "default_model": "gemini-4-hydrogen",
        "supports_vision": True,
        "recommended_models": [
            {
                "id": "gemini-4-hydrogen",
                "label": "Gemini 4 Hydrogen",
                "tier": "recommended",
                "supports_vision": True,
                "hint": "极速高性价比 · 视觉 ($1.5/$7.5)",
            },
            {
                "id": "gemini-4-helium",
                "label": "Gemini 4 Helium",
                "tier": "fast",
                "supports_vision": True,
                "hint": "低延迟多模态 · 视觉 ($2/$10)",
            },
            {
                "id": "gemini-4-neon",
                "label": "Gemini 4 Neon",
                "tier": "balanced",
                "supports_vision": True,
                "hint": "高速均衡主力 · 视觉 ($3/$15)",
            },
            {
                "id": "gemini-4-carbon",
                "label": "Gemini 4 Carbon",
                "tier": "flagship",
                "supports_vision": True,
                "hint": "旗舰深度推理 · 视觉 ($4/$20)",
            },
        ],
    },
    "deepseek": {
        "id": "deepseek",
        "label": "DeepSeek API",
        "base_url": "https://api.deepseek.com/v1",
        "default_model": "deepseek-flash",
        "supports_vision": False,
        "recommended_models": [
            {
                "id": "deepseek-flash",
                "label": "DeepSeek V4.1 Flash",
                "tier": "recommended",
                "supports_vision": False,
                "hint": "Agent/工具强化 · 文本+OCR (¥1/¥2)",
            },
            {
                "id": "deepseek-v4-pro",
                "label": "DeepSeek V4 Pro",
                "tier": "pro",
                "supports_vision": False,
                "hint": "高阶推理 · 文本+OCR (¥3/¥6)",
            },
        ],
    },
    "custom": {
        "id": "custom",
        "label": "Custom OpenAI-Compatible",
        "base_url": "",
        "default_model": "",
        "supports_vision": True,
        "recommended_models": [],
    },
}

_MODEL_PRICING_PER_1M: dict[str, tuple[float, float]] = {
    "gpt-6.2-sol": (1.5, 6.0),
    "gpt-6.1-terra": (1.0, 5.0),
    "gpt-6.3-astra": (8.0, 40.0),
    "gemini-4-hydrogen": (1.5, 7.5),
    "gemini-4-helium": (2.0, 10.0),
    "gemini-4-neon": (3.0, 15.0),
    "gemini-4-carbon": (4.0, 20.0),
    "deepseek-flash": (0.15, 0.30),
    "deepseek-v4-pro": (0.45, 0.90),
}


def compute_usage_cost_usd(model: str, prompt_tokens: int, completion_tokens: int) -> float:
    """Estimate real USD cost from token counts using workspace model registry rates."""
    key = str(model or "").strip().lower()
    in_rate, out_rate = _MODEL_PRICING_PER_1M.get(key, (2.0, 10.0))
    pt = max(0, int(prompt_tokens or 0))
    ct = max(0, int(completion_tokens or 0))
    return round((pt * in_rate + ct * out_rate) / 1_000_000.0, 6)


_DEPRECATED_UNCONFIGURED_MODELS = frozenset(
    {"gpt-4o-mini", "gemini-2.5-flash", "gemini-2.5-pro", "deepseek-chat"}
)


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
    model: str = "gpt-6.2-sol"
    base_url: str = "https://api.openai.com/v1"
    api_key: str = ""
    supports_vision: bool = True
    configured_providers: tuple[str, ...] = ()

    def to_public_dict(self) -> dict[str, Any]:
        return {
            "provider": self.provider,
            "model": self.model,
            "base_url": self.base_url,
            "supports_vision": self.supports_vision,
            "has_key": bool(self.api_key),
            "key_masked": mask_api_key(self.api_key),
            "configured_providers": list(self.configured_providers),
            "presets": list(BRAIN_PRESETS.values()),
        }


def _slot_id(provider: str, base_url: str) -> str:
    return f"{provider}@{_origin_of(base_url)}"


def _configured_provider_names(provider_keys: dict[str, str]) -> tuple[str, ...]:
    names = {
        slot.split("@", 1)[0]
        for slot, val in provider_keys.items()
        if isinstance(slot, str) and "@" in slot and val
    }
    return tuple(sorted(names))


class BrainConfigStore:
    """Atomic UTF-8 JSON persistence for BYOK Brain settings with origin-scoped per-provider key slots."""

    def __init__(self, config_path: Path) -> None:
        self.config_path = Path(config_path)

    def _load_raw_dict(self) -> dict[str, Any]:
        if not self.config_path.exists():
            return {}
        try:
            data = json.loads(self.config_path.read_text(encoding="utf-8"))
            return data if isinstance(data, dict) else {}
        except (OSError, ValueError, TypeError):
            return {}

    def _extract_provider_keys(self, data: dict[str, Any]) -> dict[str, str]:
        slots: dict[str, str] = {}
        raw_slots = data.get("provider_keys")
        if isinstance(raw_slots, dict):
            for k, v in raw_slots.items():
                if isinstance(k, str) and "@" in k and isinstance(v, str) and v.strip():
                    slots[k] = v.strip()
        # Automatically migrate legacy single api_key into its provider@origin slot.
        legacy_key = str(data.get("api_key", "") or "").strip()
        if legacy_key:
            prov = str(data.get("provider", "openai"))
            if prov not in BRAIN_PRESETS:
                prov = "custom"
            url = str(data.get("base_url") or BRAIN_PRESETS[prov]["base_url"])
            legacy_slot = _slot_id(prov, url)
            slots.setdefault(legacy_slot, legacy_key)
        return slots

    def load(self) -> BrainConfig:
        data = self._load_raw_dict()
        if not data:
            return BrainConfig()
        provider = str(data.get("provider", "openai"))
        if provider not in BRAIN_PRESETS:
            provider = "custom"
        preset = BRAIN_PRESETS[provider]
        base_url = str(data.get("base_url") or preset["base_url"])
        slots = self._extract_provider_keys(data)
        api_key = slots.get(_slot_id(provider, base_url), "")
        model = str(data.get("model") or preset["default_model"])
        if not api_key and model in _DEPRECATED_UNCONFIGURED_MODELS and preset["default_model"]:
            model = str(preset["default_model"])
        return BrainConfig(
            provider=provider,
            model=model,
            base_url=base_url,
            api_key=api_key,
            supports_vision=bool(data.get("supports_vision", preset["supports_vision"])),
            configured_providers=_configured_provider_names(slots),
        )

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
        raw_data = self._load_raw_dict()
        slots = self._extract_provider_keys(raw_data)
        current = self.load()
        preset = BRAIN_PRESETS[provider]

        final_model = model.strip() or preset["default_model"] or current.model
        raw_url = base_url.strip() or preset["base_url"]
        final_url = _validate_base_url(raw_url)
        if not final_url:
            raise ValueError("base_url is required for custom provider")

        slot = _slot_id(provider, final_url)
        if clear_key:
            slots.pop(slot, None)
            final_key = ""
        elif api_key is not None and api_key.strip():
            final_key = api_key.strip()
            slots[slot] = final_key
        else:
            # Never carry a stored key across provider or base_url origin changes.
            final_key = slots.get(slot, "")

        final_vision = bool(preset["supports_vision"]) if supports_vision is None else bool(supports_vision)

        cfg = BrainConfig(
            provider=provider,
            model=final_model,
            base_url=final_url,
            api_key=final_key,
            supports_vision=final_vision,
            configured_providers=_configured_provider_names(slots),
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
                    "provider_keys": slots,
                },
                ensure_ascii=False,
                indent=2,
            ),
            encoding="utf-8",
        )
        tmp_path.replace(self.config_path)
        return cfg.to_public_dict()


def _shrink_png_for_vision(png_bytes: bytes, max_long_edge: int = 1600) -> bytes:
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
        max_long_edge: int = 1280,
        task_state: TaskBudgetState | None = None,
        timeout: float = 90.0,
    ) -> dict[str, Any]:
        cfg = self.store.load()
        if not cfg.api_key:
            return {"ok": False, "error": "No API key configured for the selected Brain provider"}

        allowed, degrade, reason = self.budget_ledger.check(estimated_cost_usd, task_state=task_state)
        if not allowed:
            return {"ok": False, "error": f"Blocked by budget guard: {reason}"}

        try:
            req_messages = list(messages)
            if image_png_bytes and cfg.supports_vision and req_messages:
                shrunk = _shrink_png_for_vision(image_png_bytes, max_long_edge=max(640, int(max_long_edge)))
                b64 = base64.b64encode(shrunk).decode("ascii")
                img_part = {"type": "image_url", "image_url": {"url": f"data:image/png;base64,{b64}"}}
                if req_messages[-1].get("role") == "user":
                    last = dict(req_messages[-1])
                    text_part = str(last.get("content", ""))
                    last["content"] = [{"type": "text", "text": text_part}, img_part]
                    req_messages[-1] = last
                else:
                    req_messages.append(
                        {
                            "role": "user",
                            "content": [
                                {
                                    "type": "text",
                                    "text": "以下是刚获取的窗口截图，请结合上方工具返回结果回答用户的问题。",
                                },
                                img_part,
                            ],
                        }
                    )

            from openai import OpenAI

            client = OpenAI(api_key=cfg.api_key, base_url=cfg.base_url, timeout=timeout)
            kwargs: dict[str, Any] = {"model": cfg.model, "messages": req_messages}
            if tools:
                kwargs["tools"] = tools
                # OpenAI's /v1/chat/completions requires reasoning_effort='none' with function tools on gpt-6.1-terra.
                if cfg.provider == "openai" and "terra" in cfg.model.lower():
                    kwargs["reasoning_effort"] = "none"

            resp = client.chat.completions.create(**kwargs)
            choice = resp.choices[0].message
            tool_calls = []
            for tc in getattr(choice, "tool_calls", None) or []:
                tc_dict: dict[str, Any] = {
                    "id": str(tc.id),
                    "name": str(tc.function.name),
                    "arguments": str(tc.function.arguments or "{}"),
                }
                tc_extra = getattr(tc, "extra_content", None)
                if tc_extra is None:
                    model_extra = getattr(tc, "model_extra", None)
                    if isinstance(model_extra, dict):
                        tc_extra = model_extra.get("extra_content")
                if tc_extra is not None:
                    tc_dict["extra_content"] = tc_extra
                tool_calls.append(tc_dict)

            usage_obj = getattr(resp, "usage", None)
            prompt_toks = int(getattr(usage_obj, "prompt_tokens", 0) or 0) if usage_obj is not None else 0
            comp_toks = int(getattr(usage_obj, "completion_tokens", 0) or 0) if usage_obj is not None else 0
            if prompt_toks > 0 or comp_toks > 0:
                billed_cost = compute_usage_cost_usd(cfg.model, prompt_toks, comp_toks)
            else:
                billed_cost = float(estimated_cost_usd)
            self.budget_ledger.record_spend(billed_cost)

            result: dict[str, Any] = {
                "ok": True,
                "content": str(choice.content or ""),
                "tool_calls": tool_calls,
                "provider": cfg.provider,
                "model": cfg.model,
                "cost_usd": billed_cost,
                "budget_degraded": bool(degrade),
                "usage": {
                    "prompt_tokens": prompt_toks,
                    "completion_tokens": comp_toks,
                    "total_tokens": prompt_toks + comp_toks,
                },
            }
            if hasattr(choice, "model_dump"):
                dumped = choice.model_dump(exclude_none=True)
                if isinstance(dumped, dict) and dumped:
                    dumped["role"] = "assistant"
                    if dumped.get("annotations") == []:
                        dumped.pop("annotations", None)
                    result["assistant_message"] = dumped
            reasoning_content = getattr(choice, "reasoning_content", None)
            if reasoning_content is not None:
                result["reasoning_content"] = reasoning_content
            choice_extra = getattr(choice, "extra_content", None)
            if choice_extra is None:
                choice_model_extra = getattr(choice, "model_extra", None)
                if isinstance(choice_model_extra, dict):
                    choice_extra = choice_model_extra.get("extra_content")
            if choice_extra is not None:
                result["extra_content"] = choice_extra
            return result
        except Exception as exc:
            return {"ok": False, "error": _scrub_secret(str(exc), cfg.api_key)}

    def transcribe_audio(
        self,
        audio_bytes: bytes,
        *,
        mime_type: str = "audio/webm",
        filename: str = "speech.webm",
        timeout: float = 30.0,
    ) -> dict[str, Any]:
        """Transcribe recorded voice audio using the configured BYOK Gemini or OpenAI provider."""
        if not audio_bytes:
            return {"ok": False, "status": "empty_audio", "error": "录音内容为空"}
        cfg = self.store.load()
        if not cfg.api_key:
            return {"ok": False, "status": "brain_not_configured", "error": "尚未配置大脑 API Key，无法转写语音。"}
        allowed, _degrade, reason = self.budget_ledger.check(0.002)
        if not allowed:
            return {"ok": False, "status": "budget_hard_stop", "error": f"Blocked by budget guard: {reason}"}

        clean_mime = str(mime_type or "audio/webm").split(";", 1)[0].strip().lower() or "audio/webm"
        try:
            if cfg.provider == "deepseek":
                return {
                    "ok": False,
                    "status": "stt_unsupported_provider",
                    "error": "当前 DeepSeek 接口不支持音频转写，请在设置中切换到 Gemini / OpenAI，或直接打字输入。",
                }

            if cfg.provider == "gemini":
                import urllib.request

                url = f"https://generativelanguage.googleapis.com/v1beta/models/{cfg.model}:generateContent"
                payload = {
                    "contents": [
                        {
                            "parts": [
                                {
                                    "text": "请准确将这段语音转写为纯文本，保留中英文标点，不要添加任何解释或前缀。",
                                },
                                {
                                    "inline_data": {
                                        "mime_type": clean_mime,
                                        "data": base64.b64encode(audio_bytes).decode("ascii"),
                                    }
                                },
                            ]
                        }
                    ]
                }
                req = urllib.request.Request(
                    url,
                    data=json.dumps(payload, ensure_ascii=False).encode("utf-8"),
                    headers={
                        "Content-Type": "application/json",
                        "x-goog-api-key": cfg.api_key,
                    },
                    method="POST",
                )
                with urllib.request.urlopen(req, timeout=timeout) as resp:
                    body = json.loads(resp.read().decode("utf-8"))
                candidates = body.get("candidates") or []
                parts = ((candidates[0].get("content") or {}).get("parts") or []) if candidates else []
                transcript = "".join(str(p.get("text", "")) for p in parts).strip()
                um = body.get("usageMetadata") or {}
                pt = int(um.get("promptTokenCount", 0) or 0)
                ct = int(um.get("candidatesTokenCount", 0) or 0)
                cost = compute_usage_cost_usd(cfg.model, pt, ct) if (pt or ct) else 0.002
                self.budget_ledger.record_spend(cost)
                return {
                    "ok": True,
                    "transcript": transcript,
                    "provider": cfg.provider,
                    "model": cfg.model,
                    "cost_usd": cost,
                }

            import io

            from openai import OpenAI

            client = OpenAI(api_key=cfg.api_key, base_url=cfg.base_url, timeout=timeout)
            resp = client.audio.transcriptions.create(
                model="whisper-1",
                file=(filename, io.BytesIO(audio_bytes), clean_mime),
            )
            transcript = str(getattr(resp, "text", "") or "").strip()
            self.budget_ledger.record_spend(0.003)
            return {
                "ok": True,
                "transcript": transcript,
                "provider": cfg.provider,
                "model": "whisper-1",
                "cost_usd": 0.003,
            }
        except Exception as exc:
            return {"ok": False, "status": "stt_error", "error": _scrub_secret(str(exc), cfg.api_key)}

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
