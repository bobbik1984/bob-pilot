"""Even Realities G2 (640x350 monochrome green HUD) & Bob 1/X bridge protocol."""

from __future__ import annotations

import secrets
from dataclasses import dataclass
from typing import Any

from bob_pilot.host.safety import KillSwitch
from bob_pilot.security.audit import AuditLogger, sanitize_text

HUD_MAX_LINES = 3
HUD_MAX_CHARS_PER_LINE = 36


@dataclass(frozen=True)
class HudCard:
    lines: tuple[str, ...]
    approval_id: str = ""
    severity: str = "info"

    def to_text(self) -> str:
        return "\n".join(self.lines)


def _clamp_line(text: str, max_chars: int = HUD_MAX_CHARS_PER_LINE) -> str:
    clean = " ".join(sanitize_text(text).split())
    if len(clean) <= max_chars:
        return clean
    return clean[: max_chars - 1] + "…"


def format_g2_hud_card(
    title: str,
    body: str,
    hint: str = "轻触放行 | 双击急停",
    *,
    approval_id: str = "",
    severity: str = "info",
) -> HudCard:
    """Format a secret-scrubbed, strictly <=3-line, <=36-char/line card for Even G2."""
    lines = (
        _clamp_line(title),
        _clamp_line(body),
        _clamp_line(hint),
    )
    return HudCard(lines=lines[:HUD_MAX_LINES], approval_id=approval_id, severity=severity)


def _safe_digest_eq(a: str, b: str) -> bool:
    if not isinstance(a, str) or not isinstance(b, str) or not a or not b:
        return False
    return secrets.compare_digest(a.encode("utf-8"), b.encode("utf-8"))


class HudBridgeCoordinator:
    """Authenticated local bridge handling Even G2 temple taps, aborts, and voice commands."""

    def __init__(
        self,
        kill_switch: KillSwitch,
        audit_logger: AuditLogger,
        *,
        session_token: str | None = None,
    ) -> None:
        self.kill_switch = kill_switch
        self.audit_logger = audit_logger
        # Per-session bearer token (never written to audit logs in plaintext).
        self._session_token = session_token or secrets.token_urlsafe(24)
        self._pending_approval_id: str = ""
        self._pending_action: str = ""
        self._approved_actions: list[str] = []
        self._queued_voice_commands: list[str] = []

    @property
    def session_token(self) -> str:
        return self._session_token

    def build_approval_card(self, *, action: str, target: str, tier: str = "red") -> HudCard:
        if self.kill_switch.is_triggered:
            raise RuntimeError("Cannot issue approval card while emergency stop is active")
        approval_id = f"appr-{secrets.token_hex(6)}"
        self._pending_approval_id = approval_id
        self._pending_action = f"{action}:{target}"
        card = format_g2_hud_card(
            title=f"[BobPilot 审批] {tier.upper()}",
            body=f"{action}: {target}",
            hint="轻触放行 | 双击急停",
            approval_id=approval_id,
            severity=tier,
        )
        self.audit_logger.record("hud_approval_issued", approval_id=approval_id, tier=tier, action=action)
        return card

    def handle_event(
        self,
        *,
        token: str,
        event_type: str,
        approval_id: str = "",
        text: str = "",
    ) -> dict[str, Any]:
        if not _safe_digest_eq(token, self._session_token):
            self.audit_logger.record("hud_auth_denied", hud_event=event_type)
            return {"ok": False, "status": "unauthorized", "message": "Invalid HUD bridge session token"}

        if event_type in {"temple_double_tap", "abort"}:
            self.kill_switch.trigger("even_g2_double_tap_abort")
            self._pending_approval_id = ""
            self._pending_action = ""
            self._queued_voice_commands.clear()
            self.audit_logger.record("hud_abort_triggered", hud_event=event_type)
            return {"ok": True, "status": "emergency_stopped", "message": "Kill switch activated from HUD"}

        if self.kill_switch.is_triggered:
            self._pending_approval_id = ""
            self._pending_action = ""
            self._queued_voice_commands.clear()
            return {"ok": False, "status": "emergency_stopped", "message": "Emergency stop is active"}

        if event_type in {"temple_tap", "approve"}:
            if not self._pending_approval_id or not approval_id:
                return {"ok": False, "status": "no_pending_approval", "message": "No active approval request"}
            if not _safe_digest_eq(approval_id, self._pending_approval_id):
                return {"ok": False, "status": "approval_mismatch", "message": "Approval ID mismatch or expired"}
            approved = self._pending_action
            self._approved_actions.append(approved)
            self._pending_approval_id = ""
            self._pending_action = ""
            self.audit_logger.record("hud_approval_granted", approval_id=approval_id)
            return {"ok": True, "status": "approved", "approved": approved}

        if event_type == "voice_command":
            clean = sanitize_text(text).strip()
            if not clean:
                return {"ok": False, "status": "empty_command", "message": "Empty voice command"}
            self._queued_voice_commands.append(clean)
            self.audit_logger.record("hud_voice_queued", char_count=len(clean))
            return {"ok": True, "status": "queued", "char_count": len(clean)}

        return {"ok": False, "status": "unsupported_event", "message": f"Unknown event: {event_type}"}

    def pop_voice_commands(self) -> list[str]:
        cmds = list(self._queued_voice_commands)
        self._queued_voice_commands.clear()
        return cmds
