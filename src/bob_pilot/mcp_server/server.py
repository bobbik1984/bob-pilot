"""Localhost-only stdio Desktop MCP Server for BobPilot.

All tools route through the same deterministic ActionGate, KillSwitch, and sanitized AuditLogger.
NO network port is opened externally; Antigravity / Codex CLI connect over stdio.
"""

from __future__ import annotations

import base64
import json
import os
import time
from pathlib import Path
from typing import Any

from bob_pilot.doctor import collect_environment_report
from bob_pilot.executor.desktop_actuator import (
    DesktopActuator,
    DesktopWindowInfo,
    ensure_dpi_aware,
    focus_desktop_window,
    get_window_info,
    list_desktop_windows,
)
from bob_pilot.executor.web_executor import WebExecutor
from bob_pilot.host.safety import KillSwitch, default_foreground_probe
from bob_pilot.perception.browser_session import BrowserSessionManager, SessionState
from bob_pilot.perception.desktop_vision import FrameDiffTracker, capture_region_png, downscale_image, extract_ocr_text_winrt
from bob_pilot.perception.feishu_connector import FeishuDualTrackAdapter
from bob_pilot.perception.wechat_copilot import (
    ALLOWED_WECHAT_PROCESSES,
    CaptureResult,
    capture_window_in_memory,
    crop_png_bytes,
    find_visible_window_rect,
    save_crop_safely,
    stage_draft_to_clipboard,
)
from bob_pilot.runtime.recipes import RecipeReplayer, RecipeStore
from bob_pilot.security.audit import AuditLogger, sanitize_text
from bob_pilot.security.policy import ActionGate, ActionRequest, BudgetLedger, load_policy
from bob_pilot.ui.hud_window import stealth_hud_for_capture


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
        self._last_wechat_capture: CaptureResult | None = None
        ensure_dpi_aware()
        self.desktop_actuator = DesktopActuator(self.kill_switch)
        self._last_desktop_capture: tuple[DesktopWindowInfo, bytes] | None = None
        self._last_desktop_zoom_png: bytes | None = None

    def clear_wechat_cache(self) -> None:
        self._last_wechat_capture = None

    def _shrink_png(self, png_bytes: bytes, max_long_edge: int = 1280) -> bytes:
        import io

        from PIL import Image

        img = Image.open(io.BytesIO(png_bytes)).convert("RGB")
        img = downscale_image(img, max_long_edge=max_long_edge)
        buf = io.BytesIO()
        img.save(buf, format="PNG")
        return buf.getvalue()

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
        target_url = url.strip()
        if target_url and "://" not in target_url:
            target_url = f"https://{target_url}"

        reused = (
            self.session.is_open
            and self.session.profile_name == profile_name
            and self.session.headless == bool(headless)
        )
        if reused:
            try:
                self.session.page.bring_to_front()
            except Exception:
                pass
        else:
            self.session.open(profile_name=profile_name, headless=headless)
            self.audit_logger.record("browser_open", profile=profile_name, channel=self.session.channel_used)

        if target_url:
            res = self.web_executor.goto(target_url, timeout_ms=timeout_ms)
            return {"ok": res.ok, "status": res.status, "message": res.message, "data": res.data}
        return {"ok": True, "status": "ok", "channel": self.session.channel_used, "profile": profile_name, "reused": reused}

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

    def wechat_capture_readonly(
        self,
        *,
        window_title_hint: str = "微信",
        wait_seconds: float = 0.0,
        include_ocr: bool = False,
        include_base64: bool = False,
    ) -> dict[str, Any]:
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

        # Require WeChat to be the active foreground window (strict HWND + PID match).
        fg = default_foreground_probe()
        if fg.is_elevated or fg.hwnd != rect.hwnd or (fg.pid and rect.pid and fg.pid != rect.pid):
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

        with stealth_hud_for_capture():
            cap = capture_window_in_memory(rect)
        self._last_wechat_capture = cap

        ocr_text = ""
        if include_ocr and cap.ok and cap.png_bytes:
            ocr_res = extract_ocr_text_winrt(cap.png_bytes)
            if ocr_res.ok:
                ocr_text = sanitize_text(ocr_res.text)[:2000]

        self.audit_logger.record(
            "wechat_capture_readonly",
            width=cap.width,
            height=cap.height,
            bytes=len(cap.png_bytes),
            saved_to_disk=cap.saved_to_disk,
            has_ocr=bool(ocr_text),
        )
        out: dict[str, Any] = {
            "ok": cap.ok,
            "width": cap.width,
            "height": cap.height,
            "bytes": len(cap.png_bytes),
            "saved_to_disk": cap.saved_to_disk,
        }
        if include_ocr:
            out["ocr_text"] = ocr_text
        if include_base64 and cap.ok and cap.png_bytes:
            shrunk = self._shrink_png(cap.png_bytes, max_long_edge=1280)
            out["image_base64"] = base64.b64encode(shrunk).decode("ascii")
        return out

    def wechat_crop_last_capture(
        self,
        *,
        x: int,
        y: int,
        w: int,
        h: int,
        filename: str = "wechat_crop.png",
    ) -> dict[str, Any]:
        """Crop a region from the latest in-memory WeChat capture and save safely to exports/."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        if self._last_wechat_capture is None or not self._last_wechat_capture.png_bytes:
            return {"ok": False, "status": "no_capture", "message": "No in-memory WeChat capture available; capture first"}
        decision = self.action_gate.evaluate(
            ActionRequest(channel="desktop", action="create_file", target=filename, origin_or_process="bob-pilot")
        )
        if not decision.allowed:
            return {"ok": False, "status": "denied", "message": decision.reason}
        try:
            cropped = crop_png_bytes(self._last_wechat_capture.png_bytes, x, y, w, h)
            saved = save_crop_safely(cropped, self.state_root / "exports", filename=filename)
        except Exception as exc:
            return {"ok": False, "status": "invalid_crop", "message": str(exc)}
        self.audit_logger.record("wechat_crop_saved", filename=saved.name, bytes=len(cropped))
        return {"ok": True, "filename": saved.name, "path": str(saved), "bytes": len(cropped)}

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

    def desktop_list_windows(self, *, max_windows: int = 30) -> dict[str, Any]:
        """List visible desktop windows with privacy-blacklisted windows filtered out."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        decision = self.action_gate.evaluate(ActionRequest(channel="desktop", action="list_windows"))
        if not decision.allowed:
            return {"ok": False, "status": "denied", "message": decision.reason}
        wins = list_desktop_windows(self.action_gate, max_windows=max_windows)
        self.audit_logger.record("desktop_list_windows", count=len(wins))
        return {"ok": True, "count": len(wins), "windows": [w.to_dict() for w in wins]}

    def desktop_focus_window(self, *, hwnd: int) -> dict[str, Any]:
        """Restore and bring a target window to the foreground (gated by ActionGate)."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        win = get_window_info(int(hwnd))
        if win is None:
            return {"ok": False, "status": "window_not_found", "message": f"Window {hwnd} not found"}
        decision = self.action_gate.evaluate(
            ActionRequest(
                channel="desktop",
                action="focus_window",
                origin_or_process=win.process_name,
                window_title=win.title,
            )
        )
        if not decision.allowed:
            self.audit_logger.record("desktop_focus_denied", hwnd=win.hwnd, rule_id=decision.rule_id)
            return {"ok": False, "status": "denied", "message": decision.reason}
        res = focus_desktop_window(win.hwnd)
        self.audit_logger.record("desktop_focus_window", hwnd=win.hwnd, ok=res.get("ok"), process=win.process_name)
        return res

    def desktop_capture_window(
        self,
        *,
        hwnd: int | None = None,
        focus_first: bool = True,
        max_long_edge: int = 1600,
    ) -> dict[str, Any]:
        """Capture a window (or current foreground window if hwnd is None) into memory."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        if hwnd is not None and focus_first:
            fres = self.desktop_focus_window(hwnd=int(hwnd))
            if not fres.get("ok"):
                return fres
        win = get_window_info(int(hwnd) if hwnd is not None else None)
        if win is None:
            return {"ok": False, "status": "window_not_found", "message": "Target desktop window not found"}
        decision = self.action_gate.evaluate(
            ActionRequest(
                channel="desktop",
                action="capture_window",
                origin_or_process=win.process_name,
                window_title=win.title,
            )
        )
        if not decision.allowed:
            self.audit_logger.record("desktop_capture_denied", hwnd=win.hwnd, rule_id=decision.rule_id)
            return {"ok": False, "status": "denied", "message": decision.reason}
        fg = default_foreground_probe()
        if fg.is_elevated:
            return {"ok": False, "status": "elevated_window", "message": "Elevated window requires manual handoff"}
        if fg.hwnd != win.hwnd:
            return {
                "ok": False,
                "status": "focus_lost",
                "message": "Target window is not foreground; pass focus_first=true or bring it to front",
            }
        with stealth_hud_for_capture():
            frame = capture_region_png(bbox=win.bbox, max_long_edge=max_long_edge)
        self._last_desktop_capture = (win, frame.png_bytes)
        self.audit_logger.record(
            "desktop_capture_window",
            hwnd=win.hwnd,
            process=win.process_name,
            width=frame.width,
            height=frame.height,
            bytes=len(frame.png_bytes),
        )
        return {
            "ok": True,
            "hwnd": win.hwnd,
            "title": win.title,
            "process_name": win.process_name,
            "width": frame.width,
            "height": frame.height,
            "bytes": len(frame.png_bytes),
            "saved_to_disk": False,
            "coord_system": "0..1000 normalized inside this window",
        }

    def desktop_zoom_crop(
        self,
        *,
        x1_norm: float,
        y1_norm: float,
        x2_norm: float,
        y2_norm: float,
    ) -> dict[str, Any]:
        """Zero-click high-res crop from the latest in-memory desktop capture (0..1000 coords)."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        if self._last_desktop_capture is None:
            return {"ok": False, "status": "no_capture", "message": "Capture a desktop window first"}
        import io
        from PIL import Image

        _win, png_bytes = self._last_desktop_capture
        img = Image.open(io.BytesIO(png_bytes)).convert("RGB")
        xa = max(0, min(img.width - 1, round((max(0.0, min(1000.0, float(x1_norm))) / 1000.0) * img.width)))
        xb = max(0, min(img.width, round((max(0.0, min(1000.0, float(x2_norm))) / 1000.0) * img.width)))
        ya = max(0, min(img.height - 1, round((max(0.0, min(1000.0, float(y1_norm))) / 1000.0) * img.height)))
        yb = max(0, min(img.height, round((max(0.0, min(1000.0, float(y2_norm))) / 1000.0) * img.height)))
        if xb <= xa or yb <= ya:
            return {"ok": False, "status": "invalid_crop", "message": "Crop box must have positive width and height"}
        cropped = crop_png_bytes(png_bytes, xa, ya, xb - xa, yb - ya)
        self._last_desktop_zoom_png = cropped
        self.audit_logger.record("desktop_zoom_crop", width=xb - xa, height=yb - ya, bytes=len(cropped))
        return {"ok": True, "width": xb - xa, "height": yb - ya, "bytes": len(cropped)}

    def desktop_view_click(
        self,
        *,
        hwnd: int,
        x_norm: float,
        y_norm: float,
        double_click: bool = False,
    ) -> dict[str, Any]:
        """Smooth human-paced Bezier glide + click halo + read-only view click at 0..1000 coords."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        win = get_window_info(int(hwnd))
        if win is None:
            return {"ok": False, "status": "window_not_found", "message": f"Window {hwnd} not found"}
        decision = self.action_gate.evaluate(
            ActionRequest(
                channel="desktop",
                action="desktop_view_click",
                target=f"hwnd:{win.hwnd} ({x_norm},{y_norm})",
                origin_or_process=win.process_name,
                window_title=win.title,
            )
        )
        if not decision.allowed:
            self.audit_logger.record("desktop_view_click_denied", hwnd=win.hwnd, rule_id=decision.rule_id)
            return {"ok": False, "status": "denied", "message": decision.reason}
        if not win.is_foreground:
            fres = focus_desktop_window(win.hwnd)
            if not fres.get("ok"):
                return fres
            win = get_window_info(win.hwnd) or win
        res = self.desktop_actuator.move_and_click(
            win.hwnd,
            win.bbox,
            x_norm,
            y_norm,
            double_click=double_click,
        )
        new_fg: DesktopWindowInfo | None = None
        if res.get("ok"):
            time.sleep(0.35)
            new_fg = get_window_info(None)
        self.audit_logger.record(
            "desktop_view_click",
            hwnd=win.hwnd,
            process=win.process_name,
            x_norm=round(float(x_norm), 1),
            y_norm=round(float(y_norm), 1),
            ok=res.get("ok"),
            status=res.get("status"),
        )
        return {**res, "new_foreground": new_fg.to_dict() if new_fg else None}

    def desktop_scroll(
        self,
        *,
        hwnd: int,
        dy: int = 500,
        x_norm: float = 500.0,
        y_norm: float = 500.0,
    ) -> dict[str, Any]:
        """Smoothly scroll inside a desktop window at normalized coordinates."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        win = get_window_info(int(hwnd))
        if win is None:
            return {"ok": False, "status": "window_not_found", "message": f"Window {hwnd} not found"}
        decision = self.action_gate.evaluate(
            ActionRequest(
                channel="desktop",
                action="desktop_scroll",
                origin_or_process=win.process_name,
                window_title=win.title,
            )
        )
        if not decision.allowed:
            return {"ok": False, "status": "denied", "message": decision.reason}
        if not win.is_foreground:
            fres = focus_desktop_window(win.hwnd)
            if not fres.get("ok"):
                return fres
            win = get_window_info(win.hwnd) or win
        res = self.desktop_actuator.scroll_at(win.hwnd, win.bbox, dy, x_norm=x_norm, y_norm=y_norm)
        self.audit_logger.record("desktop_scroll", hwnd=win.hwnd, dy=int(dy), ok=res.get("ok"))
        return res

    def desktop_press_escape(self, *, hwnd: int | None = None) -> dict[str, Any]:
        """Press strictly VK_ESCAPE to dismiss popup image viewers/overlays."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        win = get_window_info(int(hwnd) if hwnd is not None else None)
        decision = self.action_gate.evaluate(
            ActionRequest(
                channel="desktop",
                action="desktop_press_escape",
                origin_or_process=win.process_name if win else "",
                window_title=win.title if win else "",
            )
        )
        if not decision.allowed:
            return {"ok": False, "status": "denied", "message": decision.reason}
        res = self.desktop_actuator.press_escape(target_hwnd=int(hwnd) if hwnd is not None else None)
        self.audit_logger.record("desktop_press_escape", hwnd=hwnd, ok=res.get("ok"))
        return res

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
    def pilot_wechat_capture_readonly(
        window_title_hint: str = "微信",
        wait_seconds: float = 3.0,
        include_ocr: bool = True,
    ):
        """Capture visible WeChat window in-memory and return metadata + PNG image (zero UIA)."""
        from mcp.server.fastmcp import Image as McpImage

        meta = svc.wechat_capture_readonly(
            window_title_hint=window_title_hint,
            wait_seconds=wait_seconds,
            include_ocr=include_ocr,
            include_base64=False,
        )
        meta_json = json.dumps(meta, ensure_ascii=False)
        if meta.get("ok") and svc._last_wechat_capture is not None and svc._last_wechat_capture.png_bytes:
            shrunk = svc._shrink_png(svc._last_wechat_capture.png_bytes, max_long_edge=1280)
            return [meta_json, McpImage(data=shrunk, format="png")]
        return meta_json

    @mcp.tool()
    def pilot_wechat_crop_image(
        x: int,
        y: int,
        w: int,
        h: int,
        filename: str = "wechat_crop.png",
    ) -> str:
        """Crop a region from the latest in-memory WeChat capture into exports/ (zero clicks)."""
        return json.dumps(
            svc.wechat_crop_last_capture(x=x, y=y, w=w, h=h, filename=filename),
            ensure_ascii=False,
        )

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
    def pilot_desktop_list_windows(max_windows: int = 30) -> str:
        """List visible desktop windows with privacy-blacklisted entries hidden."""
        return json.dumps(svc.desktop_list_windows(max_windows=max_windows), ensure_ascii=False)

    @mcp.tool()
    def pilot_desktop_focus_window(hwnd: int) -> str:
        """Restore and bring a desktop window to the foreground (ActionGate checked)."""
        return json.dumps(svc.desktop_focus_window(hwnd=hwnd), ensure_ascii=False)

    @mcp.tool()
    def pilot_desktop_capture_window(hwnd: int | None = None, focus_first: bool = True, max_long_edge: int = 1600):
        """Capture a desktop window (or current foreground window) into memory and return PNG."""
        from mcp.server.fastmcp import Image as McpImage

        meta = svc.desktop_capture_window(hwnd=hwnd, focus_first=focus_first, max_long_edge=max_long_edge)
        meta_json = json.dumps(meta, ensure_ascii=False)
        if meta.get("ok") and svc._last_desktop_capture is not None:
            return [meta_json, McpImage(data=svc._last_desktop_capture[1], format="png")]
        return meta_json

    @mcp.tool()
    def pilot_desktop_zoom_crop(x1_norm: float, y1_norm: float, x2_norm: float, y2_norm: float):
        """Zero-click high-res crop from the latest in-memory desktop capture (0..1000 coords)."""
        from mcp.server.fastmcp import Image as McpImage

        meta = svc.desktop_zoom_crop(x1_norm=x1_norm, y1_norm=y1_norm, x2_norm=x2_norm, y2_norm=y2_norm)
        meta_json = json.dumps(meta, ensure_ascii=False)
        if meta.get("ok") and svc._last_desktop_zoom_png is not None:
            return [meta_json, McpImage(data=svc._last_desktop_zoom_png, format="png")]
        return meta_json

    @mcp.tool()
    def pilot_desktop_view_click(hwnd: int, x_norm: float, y_norm: float, double_click: bool = False) -> str:
        """Human-paced Bezier glide + halo + read-only view click inside a desktop window (0..1000 coords)."""
        return json.dumps(
            svc.desktop_view_click(hwnd=hwnd, x_norm=x_norm, y_norm=y_norm, double_click=double_click),
            ensure_ascii=False,
        )

    @mcp.tool()
    def pilot_desktop_scroll(hwnd: int, dy: int = 500, x_norm: float = 500.0, y_norm: float = 500.0) -> str:
        """Smoothly scroll inside a desktop window at normalized coordinates."""
        return json.dumps(
            svc.desktop_scroll(hwnd=hwnd, dy=dy, x_norm=x_norm, y_norm=y_norm),
            ensure_ascii=False,
        )

    @mcp.tool()
    def pilot_desktop_press_escape(hwnd: int | None = None) -> str:
        """Press strictly Esc to close popup image viewers/overlays."""
        return json.dumps(svc.desktop_press_escape(hwnd=hwnd), ensure_ascii=False)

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
