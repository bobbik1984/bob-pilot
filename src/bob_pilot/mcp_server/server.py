"""Localhost-only stdio Desktop MCP Server for BobPilot.

All tools route through the same deterministic ActionGate, KillSwitch, and sanitized AuditLogger.
NO network port is opened externally; Antigravity / Codex CLI connect over stdio.
"""

from __future__ import annotations

import json
import os
import time
from pathlib import Path
from typing import Any

from bob_pilot.doctor import collect_environment_report
from bob_pilot.executor.web_executor import WebExecutor
from bob_pilot.host.safety import KillSwitch, default_foreground_probe
from bob_pilot.perception.browser_session import BrowserSessionManager, SessionState
from bob_pilot.perception.desktop_vision import FrameDiffTracker, capture_region_png
from bob_pilot.perception.feishu_connector import FeishuDualTrackAdapter
from bob_pilot.perception.wechat_copilot import (
    ALLOWED_WECHAT_PROCESSES,
    capture_window_in_memory,
    find_visible_window_rect,
    stage_draft_to_clipboard,
)
from bob_pilot.runtime.recipes import RecipeReplayer, RecipeStore
from bob_pilot.security.audit import AuditLogger
from bob_pilot.security.policy import ActionGate, ActionRequest, BudgetLedger, load_policy


def _default_state_root() -> Path:
    env_root = os.environ.get("BOB_PILOT_STATE_DIR")
    if env_root:
        return Path(env_root)
    local_app = os.environ.get("LOCALAPPDATA")
    if local_app:
        return Path(local_app) / "bob-pilot"
    return Path.home() / ".bob-pilot"


class BobPilotMcpService:
    """Testable service backing every tool exposed by the Desktop MCP Server."""

    def __init__(self, state_root: Path | None = None, *, policy_path: Path | None = None) -> None:
        self.state_root = Path(state_root) if state_root else _default_state_root()
        policy_data = load_policy(policy_path)
        budget_cfg = policy_data.get("budget", {})
        self.budget_ledger = BudgetLedger(
            daily_soft_usd=budget_cfg.get("daily_soft_usd", 2.8),
            monthly_degrade_usd=budget_cfg.get("monthly_degrade_usd", 80.0),
            monthly_hard_stop_usd=budget_cfg.get("monthly_hard_stop_usd", 95.0),
            max_steps_per_task=budget_cfg.get("max_steps_per_task", 25),
            max_seconds_per_task=budget_cfg.get("max_seconds_per_task", 180.0),
            max_cost_per_task_usd=budget_cfg.get("max_cost_per_task_usd", 0.20),
            state_path=self.state_root / "budget_ledger.json",
        )
        self.action_gate = ActionGate(policy=policy_data, budget_ledger=self.budget_ledger)
        self.kill_switch = KillSwitch()
        self.audit_logger = AuditLogger(self.state_root / "logs" / "audit.jsonl")
        self.session = BrowserSessionManager(self.state_root)
        self.web_executor = WebExecutor(
            session=self.session,
            action_gate=self.action_gate,
            kill_switch=self.kill_switch,
            audit_logger=self.audit_logger,
        )
        self.frame_diff = FrameDiffTracker()
        self.feishu = FeishuDualTrackAdapter(action_gate=self.action_gate)
        self.recipe_store = RecipeStore(self.state_root / "recipes")
        self.recipe_replayer = RecipeReplayer(self.web_executor)

    def doctor(self) -> dict[str, Any]:
        return collect_environment_report().to_dict()

    def policy_check(
        self,
        *,
        channel: str,
        action: str,
        target: str = "",
        origin_or_process: str = "",
        window_title: str = "",
        human_confirmed: bool = False,
    ) -> dict[str, Any]:
        decision = self.action_gate.evaluate(
            ActionRequest(
                channel=channel,
                action=action,
                target=target,
                origin_or_process=origin_or_process,
                window_title=window_title,
            ),
            human_confirmed=human_confirmed,
        )
        self.audit_logger.record(
            "mcp_policy_check",
            channel=channel,
            action=action,
            allowed=decision.allowed,
            tier=decision.tier,
            rule_id=decision.rule_id,
        )
        return {
            "allowed": decision.allowed,
            "requires_human_confirm": decision.requires_human_confirm,
            "tier": decision.tier,
            "reason": decision.reason,
            "rule_id": decision.rule_id,
            "degrade_model": decision.degrade_model,
        }

    def kill_switch_op(self, *, mode: str = "status", reason: str = "", allow_reset: bool = False) -> dict[str, Any]:
        if mode == "trigger":
            self.kill_switch.trigger(reason or "mcp_triggered_stop")
            self.audit_logger.record("kill_switch_trigger", reason=self.kill_switch.reason)
        elif mode == "reset":
            if not allow_reset:
                self.audit_logger.record("kill_switch_reset_denied")
                return {
                    **self.kill_switch.status(),
                    "error": "MCP callers cannot reset an emergency stop; reset via local human control.",
                }
            self.kill_switch.reset()
            self.audit_logger.record("kill_switch_reset")
        return self.kill_switch.status()

    def browser_open(
        self,
        *,
        profile_name: str = "work",
        url: str = "",
        headless: bool = False,
        timeout_ms: int = 45000,
    ) -> dict[str, Any]:
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        if self.session.state == SessionState.PAUSED_FOR_HUMAN:
            return {
                "ok": False,
                "status": "paused_for_human",
                "message": "Cannot reopen browser while paused for human handoff",
            }
        self.session.open(profile_name=profile_name, headless=headless)
        self.audit_logger.record("browser_open", profile=profile_name, channel=self.session.channel_used)
        if url:
            res = self.web_executor.goto(url, timeout_ms=timeout_ms)
            return {"ok": res.ok, "status": res.status, "message": res.message, "data": res.data}
        return {"ok": True, "status": "ok", "channel": self.session.channel_used, "profile": profile_name}

    def browser_snapshot(self, *, max_elements: int = 60) -> dict[str, Any]:
        res = self.web_executor.snapshot(max_elements=max_elements)
        return {"ok": res.ok, "status": res.status, "message": res.message, "data": res.data}

    def browser_act(
        self,
        *,
        action: str,
        som_id: int | None = None,
        text: str = "",
        url: str = "",
        dy: int = 500,
        human_confirmed: bool = False,
    ) -> dict[str, Any]:
        if action == "goto":
            res = self.web_executor.goto(url)
        elif action == "click_som" and som_id is not None:
            res = self.web_executor.click_som(som_id, human_confirmed=human_confirmed)
        elif action == "type_som" and som_id is not None:
            res = self.web_executor.type_som(som_id, text)
        elif action == "scroll":
            res = self.web_executor.scroll(dy)
        elif action == "capture_roi" and som_id is not None:
            res = self.web_executor.capture_roi(som_id)
        else:
            return {"ok": False, "status": "invalid_args", "message": f"Unsupported or incomplete action: {action}"}
        return {"ok": res.ok, "status": res.status, "message": res.message, "data": res.data}

    def hitl_resume(self, *, resume_token: str = "") -> dict[str, Any]:
        res = self.web_executor.resume(resume_token=resume_token or None, require_token=True)
        return {"ok": res.ok, "status": res.status, "message": res.message, "data": res.data}

    def wechat_capture_readonly(self, *, window_title_hint: str = "微信", wait_seconds: float = 0.0) -> dict[str, Any]:
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}

        clamped_wait = max(0.0, min(10.0, float(wait_seconds)))
        if clamped_wait > 0.0:
            time.sleep(clamped_wait)

        rect = find_visible_window_rect((window_title_hint, "WeChat"))
        if rect is None:
            return {"ok": False, "status": "window_not_found", "message": "Visible WeChat window not found"}

        # Fail closed on unverifiable OR non-WeChat executable identity.
        if not rect.process_name or rect.pid <= 0 or rect.process_name.lower() not in ALLOWED_WECHAT_PROCESSES:
            self.audit_logger.record("wechat_capture_denied", rule_id="wechat_process_unverified_or_mismatch")
            return {
                "ok": False,
                "status": "denied",
                "message": f"Matched window process '{rect.process_name}' is missing or not an allowed WeChat executable",
            }

        # Require WeChat to be the active foreground window so overlapping windows are not captured.
        fg = default_foreground_probe()
        if fg.is_elevated or (fg.hwnd and fg.hwnd != rect.hwnd):
            self.audit_logger.record("wechat_capture_denied", rule_id="wechat_not_foreground_or_occluded")
            return {
                "ok": False,
                "status": "denied",
                "message": (
                    "WeChat window must be in the foreground (not occluded); "
                    "switch focus to WeChat (e.g. click WeChat during --wait-seconds countdown) and retry"
                ),
            }

        # Evaluate BOTH actual matched process and window title against ActionGate before capturing pixels.
        decision = self.action_gate.evaluate(
            ActionRequest(
                channel="wechat",
                action="wechat_capture_readonly",
                origin_or_process=rect.process_name,
                window_title=rect.title,
            )
        )
        if not decision.allowed:
            self.audit_logger.record("wechat_capture_denied", rule_id=decision.rule_id)
            return {"ok": False, "status": "denied", "message": decision.reason}

        cap = capture_window_in_memory(rect)
        self.audit_logger.record(
            "wechat_capture_readonly",
            width=cap.width,
            height=cap.height,
            bytes=len(cap.png_bytes),
            saved_to_disk=cap.saved_to_disk,
        )
        return {
            "ok": cap.ok,
            "width": cap.width,
            "height": cap.height,
            "bytes": len(cap.png_bytes),
            "saved_to_disk": cap.saved_to_disk,
        }

    def clipboard_stage_draft(self, *, text: str) -> dict[str, Any]:
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        decision = self.action_gate.evaluate(
            ActionRequest(channel="clipboard", action="clipboard_stage_draft")
        )
        if not decision.allowed:
            return {"ok": False, "status": "denied", "message": decision.reason}
        res = stage_draft_to_clipboard(text)
        self.audit_logger.record("clipboard_stage_draft", ok=res.ok, char_count=res.char_count)
        return {
            "ok": res.ok,
            "message": res.message,
            "char_count": res.char_count,
            "privacy_flags_set": list(res.privacy_flags_set),
            "user_action_required": res.user_action_required,
        }

    def audit_tail(self, *, limit: int = 20) -> list[dict[str, Any]]:
        return self.audit_logger.tail(limit=limit)

    def desktop_capture_diff(self, *, max_long_edge: int = 1280) -> dict[str, Any]:
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        fg = default_foreground_probe()
        if fg.is_elevated:
            self.audit_logger.record("desktop_capture_denied", rule_id="foreground_elevated")
            return {"ok": False, "status": "denied", "message": "Foreground window is elevated or unverifiable"}
        fg_title = ""
        if fg.hwnd:
            fg_rect = find_visible_window_rect(("",))
            if fg_rect and fg_rect.hwnd == fg.hwnd:
                fg_title = fg_rect.title
        decision = self.action_gate.evaluate(
            ActionRequest(
                channel="desktop",
                action="capture_window",
                origin_or_process=fg.process_name or "unknown.exe",
                window_title=fg_title,
            )
        )
        if not decision.allowed:
            return {"ok": False, "status": "denied", "message": decision.reason}
        frame = capture_region_png(max_long_edge=max_long_edge)
        diff = self.frame_diff.check(frame.phash_hex)
        self.audit_logger.record(
            "desktop_capture_diff",
            backend=frame.backend,
            width=frame.width,
            height=frame.height,
            bytes=len(frame.png_bytes),
            changed=diff.changed,
            hamming_distance=diff.hamming_distance,
        )
        return {
            "ok": True,
            "backend": frame.backend,
            "width": frame.width,
            "height": frame.height,
            "bytes": len(frame.png_bytes),
            "phash": frame.phash_hex,
            "changed": diff.changed,
            "hamming_distance": diff.hamming_distance,
        }

    def feishu_status(self) -> dict[str, Any]:
        return self.feishu.status()

    def recipe_list(self) -> list[dict[str, Any]]:
        return self.recipe_store.list_recipes()

    def recipe_replay(self, *, recipe_name: str, params_json: str = "{}") -> dict[str, Any]:
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        if not self.session.is_open:
            return {"ok": False, "status": "browser_closed", "message": "Open a browser session before replaying a recipe"}
        try:
            params = json.loads(params_json or "{}")
            if not isinstance(params, dict):
                return {"ok": False, "status": "invalid_params", "message": "params_json must be a JSON object"}
            recipe = self.recipe_store.load(recipe_name)
            res = self.recipe_replayer.replay(recipe, {str(k): str(v) for k, v in params.items()})
        except Exception as exc:
            self.audit_logger.record("recipe_replay", recipe=recipe_name, ok=False, error=str(exc))
            return {"ok": False, "status": "error", "message": str(exc)}
        self.audit_logger.record("recipe_replay", recipe=recipe_name, ok=res.get("ok", False))
        return res

    def budget_status(self) -> dict[str, Any]:
        return self.budget_ledger.status()


def build_mcp_server(service: BobPilotMcpService | None = None):
    """Build a FastMCP stdio server registering all BobPilot tools."""
    from mcp.server.fastmcp import FastMCP

    svc = service or BobPilotMcpService()
    mcp = FastMCP("bob-pilot")

    @mcp.tool()
    def pilot_doctor() -> str:
        """Probe local Windows DPIv2, virtual desktop, browsers, CLI tools, and optional modules."""
        return json.dumps(svc.doctor(), ensure_ascii=False, indent=2)

    @mcp.tool()
    def pilot_policy_check(
        channel: str,
        action: str,
        target: str = "",
        origin_or_process: str = "",
        window_title: str = "",
        human_confirmed: bool = False,
    ) -> str:
        """Deterministically evaluate an action against BobPilot's YAML Action Gate."""
        return json.dumps(
            svc.policy_check(
                channel=channel,
                action=action,
                target=target,
                origin_or_process=origin_or_process,
                window_title=window_title,
                human_confirmed=human_confirmed,
            ),
            ensure_ascii=False,
        )

    @mcp.tool()
    def pilot_kill_switch(mode: str = "status", reason: str = "") -> str:
        """Inspect or trigger BobPilot's emergency stop kill switch (reset is local-human only)."""
        return json.dumps(svc.kill_switch_op(mode=mode, reason=reason, allow_reset=False), ensure_ascii=False)

    @mcp.tool()
    def pilot_browser_open(profile_name: str = "work", url: str = "", headless: bool = False) -> str:
        """Open an isolated persistent Edge/Chrome Work Profile and optionally navigate to URL."""
        return json.dumps(
            svc.browser_open(profile_name=profile_name, url=url, headless=headless),
            ensure_ascii=False,
        )

    @mcp.tool()
    def pilot_browser_snapshot(max_elements: int = 60) -> str:
        """Return a token-budgeted interactive AXTree/SoM snapshot with passwords redacted."""
        return json.dumps(svc.browser_snapshot(max_elements=max_elements), ensure_ascii=False)

    @mcp.tool()
    def pilot_browser_act(
        action: str,
        som_id: int | None = None,
        text: str = "",
        url: str = "",
        dy: int = 500,
    ) -> str:
        """Execute a gated web action (red-tier actions pause for local human confirmation)."""
        return json.dumps(
            svc.browser_act(
                action=action,
                som_id=som_id,
                text=text,
                url=url,
                dy=dy,
                human_confirmed=False,
            ),
            ensure_ascii=False,
        )

    @mcp.tool()
    def pilot_hitl_resume(resume_token: str = "") -> str:
        """Resume a paused browser session using a single-use local human resume_token."""
        return json.dumps(svc.hitl_resume(resume_token=resume_token), ensure_ascii=False)

    @mcp.tool()
    def pilot_wechat_capture_readonly(window_title_hint: str = "微信") -> str:
        """Capture metadata of the visible WeChat window in-memory (zero UIA, never auto-sends)."""
        return json.dumps(svc.wechat_capture_readonly(window_title_hint=window_title_hint), ensure_ascii=False)

    @mcp.tool()
    def pilot_clipboard_stage_draft(text: str) -> str:
        """Stage a reply draft into Windows clipboard with history/cloud-sync excluded."""
        return json.dumps(svc.clipboard_stage_draft(text=text), ensure_ascii=False)

    @mcp.tool()
    def pilot_audit_tail(limit: int = 20) -> str:
        """Read the latest sanitized JSONL audit log entries."""
        return json.dumps(svc.audit_tail(limit=limit), ensure_ascii=False, indent=2)

    @mcp.tool()
    def pilot_desktop_capture_diff(max_long_edge: int = 1280) -> str:
        """Capture virtual desktop diff metadata (phash + changed flag; no disk save)."""
        return json.dumps(svc.desktop_capture_diff(max_long_edge=max_long_edge), ensure_ascii=False)

    @mcp.tool()
    def pilot_feishu_status() -> str:
        """Show compliant Feishu dual-track status (official API/CLI vs web client)."""
        return json.dumps(svc.feishu_status(), ensure_ascii=False)

    @mcp.tool()
    def pilot_recipe_list() -> str:
        """List saved $0 deterministic web recipes."""
        return json.dumps(svc.recipe_list(), ensure_ascii=False)

    @mcp.tool()
    def pilot_recipe_replay(recipe_name: str, params_json: str = "{}") -> str:
        """Replay a saved web recipe at $0 LLM cost through ActionGate safety checks."""
        return json.dumps(svc.recipe_replay(recipe_name=recipe_name, params_json=params_json), ensure_ascii=False)

    @mcp.tool()
    def pilot_budget_status() -> str:
        """Inspect daily and monthly API spend ledger and hard-stop status."""
        return json.dumps(svc.budget_status(), ensure_ascii=False)

    return mcp


def main() -> None:
    server = build_mcp_server()
    server.run(transport="stdio")


if __name__ == "__main__":
    main()
