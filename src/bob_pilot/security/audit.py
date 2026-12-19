"""Sanitized append-only JSONL audit logger for BobPilot."""

from __future__ import annotations

import json
import re
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from urllib.parse import urlparse, urlunparse

# Patterns redacted before any record is persisted to disk.
_SECRET_PATTERNS: tuple[tuple[re.Pattern[str], str], ...] = (
    (re.compile(r"\bsk-[A-Za-z0-9_-]{10,}\b"), "[REDACTED_API_KEY]"),
    (re.compile(r"(?i)\bBearer\s+[A-Za-z0-9._\-+/=]{8,}"), "Bearer [REDACTED_TOKEN]"),
    (re.compile(r"(?i)(password|passwd|pwd|secret|api[_-]?key|access[_-]?token)\s*([=:])\s*['\"]?[^\s'\",;&}]{3,}['\"]?"), r"\1\2[REDACTED]"),
)

_SENSITIVE_KEYS = frozenset({
    "password",
    "passwd",
    "pwd",
    "secret",
    "api_key",
    "apikey",
    "access_token",
    "refresh_token",
    "authorization",
    "cookie",
    "set-cookie",
})


def strip_url_for_audit(url: str) -> str:
    """Keep only scheme://host/path for audit logs; drop credentials, query, and fragment."""
    if not url:
        return ""
    parsed = urlparse(url)
    if not parsed.scheme or not parsed.netloc:
        return sanitize_text(url)
    host = parsed.hostname or ""
    if parsed.port is not None:
        host = f"{host}:{parsed.port}"
    return urlunparse((parsed.scheme, host, parsed.path, "", "", ""))


def sanitize_text(text: str) -> str:
    """Scrub API keys, bearer tokens, and inline passwords from text."""
    result = text
    for pattern, replacement in _SECRET_PATTERNS:
        result = pattern.sub(replacement, result)
    return result


def sanitize_value(value: Any) -> Any:
    """Recursively sanitize dicts, lists, and strings for safe audit persistence."""
    if isinstance(value, str):
        return sanitize_text(value)
    if isinstance(value, dict):
        cleaned: dict[str, Any] = {}
        for k, v in value.items():
            key_str = str(k)
            key_lower = key_str.lower()
            if key_lower in _SENSITIVE_KEYS:
                cleaned[key_str] = "[REDACTED]"
            elif key_lower in {"url", "target_url"} and isinstance(v, str):
                cleaned[key_str] = strip_url_for_audit(v)
            else:
                cleaned[key_str] = sanitize_value(v)
        return cleaned
    if isinstance(value, (list, tuple)):
        return [sanitize_value(item) for item in value]
    return value


class AuditLogger:
    """Append-only UTF-8 JSONL audit log with automatic secret redaction."""

    def __init__(self, log_path: Path) -> None:
        self.log_path = Path(log_path)

    def record(self, event_type: str, **fields: Any) -> dict[str, Any]:
        entry: dict[str, Any] = {
            "ts": datetime.now(timezone.utc).isoformat(),
            "event": event_type,
            **sanitize_value(fields),
        }
        self.log_path.parent.mkdir(parents=True, exist_ok=True)
        line = json.dumps(entry, ensure_ascii=False)
        with self.log_path.open("a", encoding="utf-8") as f:
            f.write(line + "\n")
        return entry

    def tail(self, limit: int = 20) -> list[dict[str, Any]]:
        if limit <= 0 or not self.log_path.exists():
            return []
        lines = self.log_path.read_text(encoding="utf-8").splitlines()
        out: list[dict[str, Any]] = []
        for raw in lines[-limit:]:
            raw = raw.strip()
            if not raw:
                continue
            try:
                parsed = json.loads(raw)
                if isinstance(parsed, dict):
                    out.append(parsed)
            except json.JSONDecodeError:
                continue
        return out
