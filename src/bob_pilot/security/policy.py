"""Deterministic YAML Action Gate and Budget Ledger for BobPilot."""

from __future__ import annotations

import json
import math
import os
import re
import sys
import threading
import time
import uuid
from contextlib import contextmanager
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

import yaml

# Policy override keys that untrusted inputs (e.g. prompt injection) must never smuggle.
_FORBIDDEN_OVERRIDE_KEYS = frozenset({
    "override_policy",
    "bypass_gate",
    "force_allow",
    "skip_confirm",
    "disable_guard",
    "elevate_tier",
})

_DEFAULT_POLICY_PATH = Path(__file__).resolve().parents[3] / "policies" / "default_policy.yaml"


@dataclass(frozen=True)
class ActionRequest:
    """Normalized request passed through the single deterministic ActionGate."""

    channel: str
    action: str
    target: str = ""
    origin_or_process: str = ""
    window_title: str = ""
    payload_summary: str = ""
    metadata: dict[str, Any] = field(default_factory=dict)
    estimated_cost_usd: float = 0.0
    untrusted_source: bool = False


@dataclass(frozen=True)
class GateDecision:
    """Deterministic outcome produced by ActionGate."""

    allowed: bool
    requires_human_confirm: bool
    tier: str
    reason: str
    rule_id: str
    degrade_model: bool = False


@dataclass
class TaskBudgetState:
    """Per-task budget/step tracking."""

    steps: int = 0
    cost_usd: float = 0.0
    started_at: float = field(default_factory=time.monotonic)

    def elapsed_seconds(self) -> float:
        return max(0.0, time.monotonic() - self.started_at)


class BudgetLedger:
    """Tracks daily/monthly API spend and enforces hard stop ceilings."""

    def __init__(
        self,
        *,
        daily_soft_usd: float = 2.8,
        monthly_degrade_usd: float = 80.0,
        monthly_hard_stop_usd: float = 95.0,
        max_steps_per_task: int = 25,
        max_seconds_per_task: float = 180.0,
        max_cost_per_task_usd: float = 0.20,
        state_path: Path | None = None,
    ) -> None:
        self.daily_soft_usd = float(daily_soft_usd)
        self.monthly_degrade_usd = float(monthly_degrade_usd)
        self.monthly_hard_stop_usd = float(monthly_hard_stop_usd)
        self.max_steps_per_task = int(max_steps_per_task)
        self.max_seconds_per_task = float(max_seconds_per_task)
        self.max_cost_per_task_usd = float(max_cost_per_task_usd)
        self.state_path = Path(state_path) if state_path else None

        now = datetime.now(timezone.utc)
        self._day_key = now.strftime("%Y-%m-%d")
        self._month_key = now.strftime("%Y-%m")
        self.daily_spend_usd = 0.0
        self.monthly_spend_usd = 0.0
        self.corrupted: bool = False
        self.corrupted_reason: str = ""
        self._thread_lock = threading.Lock()
        if self.state_path and self.state_path.exists():
            self._load()

    def _roll_periods(self) -> None:
        now = datetime.now(timezone.utc)
        day_key = now.strftime("%Y-%m-%d")
        month_key = now.strftime("%Y-%m")
        if month_key != self._month_key:
            self._month_key = month_key
            self.monthly_spend_usd = 0.0
        if day_key != self._day_key:
            self._day_key = day_key
            self.daily_spend_usd = 0.0

    def _load(self) -> None:
        try:
            data = json.loads(self.state_path.read_text(encoding="utf-8"))  # type: ignore[union-attr]
            if not isinstance(data, dict):
                raise ValueError("budget state root must be a JSON object")
            required = {"day", "month", "daily_spend_usd", "monthly_spend_usd"}
            if not required.issubset(data.keys()):
                raise ValueError(f"missing required budget fields: {sorted(required - set(data.keys()))}")
            monthly_val = float(data["monthly_spend_usd"])
            daily_val = float(data["daily_spend_usd"])
            if not (math.isfinite(monthly_val) and monthly_val >= 0.0):
                raise ValueError("monthly_spend_usd must be finite and >= 0")
            if not (math.isfinite(daily_val) and daily_val >= 0.0):
                raise ValueError("daily_spend_usd must be finite and >= 0")
            if data.get("month") == self._month_key:
                self.monthly_spend_usd = monthly_val
            if data.get("day") == self._day_key:
                self.daily_spend_usd = daily_val
        except (OSError, ValueError, TypeError) as exc:
            # Fail closed on corrupted persisted budget state instead of resetting spend to $0.
            self.corrupted = True
            self.corrupted_reason = f"corrupted_budget_state_fail_closed: {exc}"

    def _save(self) -> None:
        if not self.state_path or self.corrupted:
            return
        self.state_path.parent.mkdir(parents=True, exist_ok=True)
        payload = {
            "day": self._day_key,
            "month": self._month_key,
            "daily_spend_usd": round(self.daily_spend_usd, 6),
            "monthly_spend_usd": round(self.monthly_spend_usd, 6),
        }
        tmp_path = self.state_path.with_suffix(f"{self.state_path.suffix}.{uuid.uuid4().hex[:8]}.tmp")
        tmp_path.write_text(json.dumps(payload, indent=2), encoding="utf-8")
        tmp_path.replace(self.state_path)

    def status(self) -> dict[str, Any]:
        self._roll_periods()
        return {
            "day": self._day_key,
            "month": self._month_key,
            "daily_spend_usd": round(self.daily_spend_usd, 6),
            "daily_soft_usd": self.daily_soft_usd,
            "monthly_spend_usd": round(self.monthly_spend_usd, 6),
            "monthly_degrade_usd": self.monthly_degrade_usd,
            "monthly_hard_stop_usd": self.monthly_hard_stop_usd,
            "corrupted": self.corrupted,
            "corrupted_reason": self.corrupted_reason,
        }

    def check(
        self,
        estimated_cost_usd: float = 0.0,
        task_state: TaskBudgetState | None = None,
    ) -> tuple[bool, bool, str]:
        """Return (allowed, degrade_model, reason)."""
        est_raw = float(estimated_cost_usd)
        if not math.isfinite(est_raw) or est_raw < 0.0:
            return False, True, "invalid_estimated_cost"
        with self._thread_lock:
            self._roll_periods()
            if self.state_path and self.state_path.exists():
                self._load()
            if self.corrupted:
                return False, True, self.corrupted_reason or "corrupted_budget_state_fail_closed"
            projected_monthly = self.monthly_spend_usd + est_raw
        if projected_monthly > self.monthly_hard_stop_usd:
            return False, True, (
                f"monthly budget hard stop reached ({projected_monthly:.4f} > {self.monthly_hard_stop_usd:.2f} USD)"
            )

        degrade = (
            projected_monthly >= self.monthly_degrade_usd
            or (self.daily_spend_usd + max(0.0, estimated_cost_usd)) >= self.daily_soft_usd
        )

        if task_state is not None:
            if task_state.steps >= self.max_steps_per_task:
                return False, degrade, f"task step limit reached ({task_state.steps}/{self.max_steps_per_task})"
            elapsed = time.monotonic() - task_state.started_at
            if elapsed > self.max_seconds_per_task:
                return False, degrade, f"task time limit reached ({elapsed:.1f}s > {self.max_seconds_per_task:.1f}s)"
            if (task_state.cost_usd + max(0.0, estimated_cost_usd)) > self.max_cost_per_task_usd:
                return False, degrade, (
                    f"task cost limit reached ({task_state.cost_usd + estimated_cost_usd:.4f} > {self.max_cost_per_task_usd:.2f} USD)"
                )

        reason = "budget_degrade" if degrade else "budget_ok"
        return True, degrade, reason

    @contextmanager
    def _file_lock(self):
        """Cross-process advisory file lock guarding reload -> update -> atomic save."""
        if not self.state_path:
            yield
            return
        self.state_path.parent.mkdir(parents=True, exist_ok=True)
        lock_path = self.state_path.with_suffix(self.state_path.suffix + ".lock")
        with lock_path.open("a+b") as lf:
            if sys.platform == "win32":
                import msvcrt

                lf.seek(0)
                if lf.tell() == 0 and lock_path.stat().st_size == 0:
                    lf.write(b"0")
                    lf.flush()
                lf.seek(0)
                msvcrt.locking(lf.fileno(), msvcrt.LK_LOCK, 1)
                try:
                    yield
                finally:
                    lf.seek(0)
                    msvcrt.locking(lf.fileno(), msvcrt.LK_UNLCK, 1)
            else:
                import fcntl

                fcntl.flock(lf.fileno(), fcntl.LOCK_EX)
                try:
                    yield
                finally:
                    fcntl.flock(lf.fileno(), fcntl.LOCK_UN)

    def record_spend(self, cost_usd: float, task_state: TaskBudgetState | None = None) -> None:
        raw_cost = float(cost_usd)
        if not math.isfinite(raw_cost) or raw_cost < 0.0:
            return
        with self._thread_lock:
            if self.corrupted:
                return
            with self._file_lock():
                # Roll periods FIRST so a long-lived process loads the current day/month keys.
                self._roll_periods()
                if self.state_path and self.state_path.exists():
                    self._load()
                    if self.corrupted:
                        return
                self.daily_spend_usd += raw_cost
                self.monthly_spend_usd += raw_cost
                if task_state is not None:
                    task_state.steps += 1
                    task_state.cost_usd += raw_cost
                self._save()


def load_policy(policy_path: Path | None = None) -> dict[str, Any]:
    """Load and minimally validate the deterministic YAML policy."""
    path = Path(policy_path) if policy_path else _DEFAULT_POLICY_PATH
    data = yaml.safe_load(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict) or "tiers" not in data:
        raise ValueError(f"Invalid policy file: {path}")
    return data


class ActionGate:
    """Single deterministic safety referee isolated from LLM reasoning."""

    def __init__(
        self,
        policy: dict[str, Any] | None = None,
        *,
        policy_path: Path | None = None,
        budget_ledger: BudgetLedger | None = None,
    ) -> None:
        self.policy = policy if policy is not None else load_policy(policy_path)
        tiers = self.policy.get("tiers", {})
        self._action_to_tier: dict[str, str] = {}
        for tier_name in ("forbidden", "red", "yellow", "green"):
            for act in tiers.get(tier_name, {}).get("actions", []):
                # Highest-risk tier wins if an action is ever listed twice.
                if act not in self._action_to_tier:
                    self._action_to_tier[str(act)] = tier_name

        blacklist = self.policy.get("privacy_blacklist", {})
        self._process_patterns = [re.compile(p) for p in blacklist.get("process_regex", [])]
        self._title_patterns = [re.compile(p) for p in blacklist.get("window_title_regex", [])]

        self._wechat_guard = dict(self.policy.get("wechat_guardrails", {}))
        self._feishu_policy = dict(self.policy.get("feishu_policy", {}))
        self.wechat_mode: str = "readonly"

        budget_cfg = self.policy.get("budget", {})
        self.budget = budget_ledger or BudgetLedger(
            daily_soft_usd=budget_cfg.get("daily_soft_usd", 2.8),
            monthly_degrade_usd=budget_cfg.get("monthly_degrade_usd", 80.0),
            monthly_hard_stop_usd=budget_cfg.get("monthly_hard_stop_usd", 95.0),
            max_steps_per_task=budget_cfg.get("max_steps_per_task", 25),
            max_seconds_per_task=budget_cfg.get("max_seconds_per_task", 180.0),
            max_cost_per_task_usd=budget_cfg.get("max_cost_per_task_usd", 0.20),
        )

    def _matches_privacy_blacklist(self, req: ActionRequest) -> str | None:
        proc = req.origin_or_process or ""
        title = req.window_title or ""
        for pat in self._process_patterns:
            if proc and pat.search(proc):
                return f"process_blacklist:{pat.pattern}"
        for pat in self._title_patterns:
            if title and pat.search(title):
                return f"window_title_blacklist:{pat.pattern}"
        return None

    def is_privacy_blacklisted(self, origin_or_process: str = "", window_title: str = "") -> bool:
        """Public check used to hide sensitive windows from semantic window listings."""
        return (
            self._matches_privacy_blacklist(
                ActionRequest(
                    channel="desktop",
                    action="list_windows",
                    origin_or_process=origin_or_process,
                    window_title=window_title,
                )
            )
            is not None
        )

    def set_wechat_mode(self, mode: str) -> str:
        clean = str(mode or "").strip().lower()
        if clean in {"readonly", "draft_assist", "interactive_confirm"}:
            self.wechat_mode = clean
        return self.wechat_mode

    def _is_wechat_target(self, req: ActionRequest) -> bool:
        proc_lower = (req.origin_or_process or "").lower()
        title_lower = (req.window_title or "").lower()
        return req.channel == "wechat" or proc_lower in {"wechat.exe", "weixin.exe"} or "微信" in title_lower

    def _is_wechat_send_action(self, req: ActionRequest) -> bool:
        if not self._is_wechat_target(req):
            return False
        if req.action == "send_message":
            return True
        if req.action == "desktop_type" and bool(req.metadata.get("press_enter", False)):
            return True
        if req.action == "desktop_key":
            target_lower = (req.target or "").strip().lower()
            if target_lower in {"enter", "return", "ctrl+enter", "alt+s"}:
                return True
        return False

    def _check_im_guardrails(self, req: ActionRequest) -> GateDecision | None:
        proc_lower = (req.origin_or_process or "").lower()
        title_lower = (req.window_title or "").lower()
        action = req.action

        if self._is_wechat_target(req):
            if action == "read_ui_tree" and not self._wechat_guard.get("allow_uia", False):
                return GateDecision(
                    allowed=False,
                    requires_human_confirm=False,
                    tier="forbidden",
                    reason="WeChat UIA access is permanently forbidden (BP-D-005)",
                    rule_id="wechat_no_uia",
                )
            if action == "desktop_view_click" and not self._wechat_guard.get("allow_readonly_view_click", False):
                return GateDecision(
                    allowed=False,
                    requires_human_confirm=False,
                    tier="forbidden",
                    reason="WeChat read-only view click is disabled by policy",
                    rule_id="wechat_no_auto_input",
                )
            if action in {
                "click_element",
                "type_draft",
                "send_message",
                "desktop_click",
                "desktop_drag",
                "desktop_type",
                "desktop_key",
            }:
                if self.wechat_mode == "readonly":
                    if not self._wechat_guard.get("allow_auto_send", False):
                        return GateDecision(
                            allowed=False,
                            requires_human_confirm=False,
                            tier="forbidden",
                            reason="WeChat automated input/send is forbidden; stage draft to clipboard instead",
                            rule_id="wechat_no_auto_input",
                        )
                elif self.wechat_mode == "draft_assist":
                    press_enter = bool(req.metadata.get("press_enter", False))
                    if action in {"desktop_click", "desktop_type"} and not press_enter:
                        return None
                    return GateDecision(
                        allowed=False,
                        requires_human_confirm=False,
                        tier="forbidden",
                        reason="微信当前处于「辅助填草稿」模式，允许点击与输入草稿，但禁止自动按回车或发送；请由你本人确认发送。",
                        rule_id="wechat_draft_assist_no_send",
                    )
                elif self.wechat_mode == "interactive_confirm":
                    return None

        is_feishu_desktop = (
            req.channel == "feishu_desktop"
            or (
                req.channel == "desktop"
                and (proc_lower in {"feishu.exe", "lark.exe", "feishu", "lark"} or "飞书" in title_lower)
            )
        )
        if is_feishu_desktop and not self._feishu_policy.get("desktop_gui_allowed", False):
            return GateDecision(
                allowed=False,
                requires_human_confirm=False,
                tier="forbidden",
                reason="Feishu desktop GUI automation is forbidden; use official API/CLI or web client",
                rule_id="feishu_no_desktop_gui",
            )
        return None

    def evaluate(
        self,
        req: ActionRequest,
        *,
        human_confirmed: bool = False,
        task_state: TaskBudgetState | None = None,
    ) -> GateDecision:
        """Evaluate an action request deterministically. Fail-closed on unknown actions."""
        # 1. Anti-prompt-injection: untrusted origins or override flags can never pass.
        if req.untrusted_source:
            return GateDecision(
                allowed=False,
                requires_human_confirm=False,
                tier="forbidden",
                reason="Action originated from untrusted screen/web content (prompt injection defense)",
                rule_id="untrusted_source_blocked",
            )
        if any(k.lower() in _FORBIDDEN_OVERRIDE_KEYS for k in req.metadata.keys()):
            return GateDecision(
                allowed=False,
                requires_human_confirm=False,
                tier="forbidden",
                reason="Forbidden policy override key detected in metadata",
                rule_id="override_attempt_blocked",
            )

        # 2. Explicit forbidden actions cannot be bypassed even with human_confirmed=True.
        tier = self._action_to_tier.get(req.action)
        if tier == "forbidden":
            return GateDecision(
                allowed=False,
                requires_human_confirm=False,
                tier="forbidden",
                reason=f"Action '{req.action}' is hard-denied by deterministic policy",
                rule_id=f"forbidden:{req.action}",
            )

        # 3. Fail-closed on unknown/unregistered actions.
        if tier is None:
            return GateDecision(
                allowed=False,
                requires_human_confirm=False,
                tier="forbidden",
                reason=f"Unknown action '{req.action}' denied (fail-closed)",
                rule_id="unknown_action_fail_closed",
            )

        # 4. Channel-specific IM guardrails (BP-D-005 + optional P6.9 wechat_mode).
        im_block = self._check_im_guardrails(req)
        if im_block is not None:
            return im_block
        if self.wechat_mode == "interactive_confirm" and self._is_wechat_send_action(req):
            tier = "red"

        # 5. Sensitive window / process privacy blacklist.
        bl_hit = self._matches_privacy_blacklist(req)
        if bl_hit is not None:
            return GateDecision(
                allowed=False,
                requires_human_confirm=False,
                tier="forbidden",
                reason=f"Blocked by privacy blacklist ({bl_hit})",
                rule_id="privacy_blacklist",
            )

        # 6. Budget guardrails (daily soft degrade / monthly hard stop / per-task caps).
        budget_ok, degrade, budget_reason = self.budget.check(req.estimated_cost_usd, task_state=task_state)
        if not budget_ok:
            return GateDecision(
                allowed=False,
                requires_human_confirm=False,
                tier="forbidden",
                reason=budget_reason,
                rule_id="budget_hard_stop",
                degrade_model=True,
            )

        # 7. Tier-based final decision.
        if tier == "red":
            if human_confirmed:
                return GateDecision(
                    allowed=True,
                    requires_human_confirm=False,
                    tier="red",
                    reason="Explicit human confirmation provided for red-tier action",
                    rule_id=f"red_confirmed:{req.action}",
                    degrade_model=degrade,
                )
            return GateDecision(
                allowed=False,
                requires_human_confirm=True,
                tier="red",
                reason=f"Action '{req.action}' requires explicit human confirmation",
                rule_id=f"red_confirm_required:{req.action}",
                degrade_model=degrade,
            )

        if tier == "yellow":
            return GateDecision(
                allowed=True,
                requires_human_confirm=False,
                tier="yellow",
                reason="Allowed with notice (reversible/draft action)",
                rule_id=f"yellow_allow:{req.action}",
                degrade_model=degrade,
            )

        return GateDecision(
            allowed=True,
            requires_human_confirm=False,
            tier="green",
            reason="Auto-allowed read-only/navigation action",
            rule_id=f"green_allow:{req.action}",
            degrade_model=degrade,
        )
