"""Localhost-only stdio Desktop MCP Server for BobPilot.

All tools route through the same deterministic ActionGate, KillSwitch, and sanitized AuditLogger.
NO network port is opened externally; Antigravity / Codex CLI connect over stdio.
"""

from __future__ import annotations

import asyncio
import atexit
import base64
import concurrent.futures
import functools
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
    get_virtual_screen_rect,
    get_window_at_point,
    get_window_info,
    list_desktop_windows,
    norm_to_screen_pixel,
    show_tutor_overlay,
)
from bob_pilot.executor.web_executor import WebExecutor
from bob_pilot.host.safety import DesktopBusyError, DesktopWriterLock, KillSwitch, default_foreground_probe
from urllib.parse import urlparse

from bob_pilot.perception.browser_session import (
    BrowserSessionManager,
    SessionState,
    launch_clean_edge_for_cdp,
    probe_loopback_cdp,
)
from bob_pilot.perception.desktop_vision import (
    FrameDiffTracker,
    capture_region_png,
    downscale_image,
    extract_ocr_text_winrt,
    hamming_distance_hex,
)
from bob_pilot.perception.feishu_connector import FeishuDualTrackAdapter
from bob_pilot.perception.shallow_uia import query_shallow_controls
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


_LOGIN_SENSITIVE_HOSTS = frozenset({
    "accounts.google.com",
    "youtube.com",
    "www.youtube.com",
    "mail.google.com",
    "drive.google.com",
    "docs.google.com",
    "feishu.cn",
    "www.feishu.cn",
    "github.com",
    "x.com",
    "twitter.com",
    "notion.so",
    "chatgpt.com",
    "claude.ai",
})

_OBSERVE_BLOCKED_ACTIONS = frozenset({
    "browser_open",
    "browser_goto",
    "browser_click_som",
    "browser_type_som",
    "browser_scroll",
    "recipe_replay",
    "clipboard_stage_draft",
    "desktop_focus_window",
    "desktop_scroll",
    "desktop_press_escape",
    "desktop_click",
    "desktop_view_click",
    "desktop_drag",
    "desktop_type",
    "desktop_hotkey",
})

_TUTOR_BLOCKED_ACTIONS = frozenset({
    "browser_goto",
    "browser_click_som",
    "browser_type_som",
    "browser_scroll",
    "recipe_replay",
    "clipboard_stage_draft",
    "desktop_scroll",
    "desktop_press_escape",
    "desktop_drag",
    "desktop_type",
    "desktop_hotkey",
})


def _compute_roi_changed(
    pre_png: bytes,
    post_png: bytes,
    x_norm: float,
    y_norm: float,
    *,
    radius_px: int = 24,
) -> bool | None:
    """Compare a local ROI box around (x_norm, y_norm) between same-scale pre/post PNG captures."""
    if not pre_png or not post_png:
        return None
    try:
        import io

        from PIL import Image, ImageChops

        pre_img = Image.open(io.BytesIO(pre_png)).convert("RGB")
        post_img = Image.open(io.BytesIO(post_png)).convert("RGB")
        if pre_img.size != post_img.size:
            return True
        w, h = pre_img.size
        cx = max(0, min(w - 1, int(round((max(0.0, min(1000.0, float(x_norm))) / 1000.0) * w))))
        cy = max(0, min(h - 1, int(round((max(0.0, min(1000.0, float(y_norm))) / 1000.0) * h))))
        r = max(4, int(radius_px))
        box = (max(0, cx - r), max(0, cy - r), min(w, cx + r), min(h, cy + r))
        if box[2] <= box[0] or box[3] <= box[1]:
            return None
        diff = ImageChops.difference(pre_img.crop(box), post_img.crop(box))
        pixels = list(diff.getdata())
        if not pixels:
            return False
        changed_pixels = 0
        channel_sum = 0
        for red, green, blue in pixels:
            max_ch = red if red >= green and red >= blue else (green if green >= blue else blue)
            if max_ch >= 15:
                changed_pixels += 1
            channel_sum += red + green + blue
        mean_diff = channel_sum / float(len(pixels) * 3)
        return changed_pixels >= 12 or mean_diff >= 1.5
    except Exception:
        return None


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
        self.kill_switch = KillSwitch(state_path=self.state_root / "kill_switch.json")
        self.desktop_writer_lock = DesktopWriterLock(self.state_root / "desktop_writer.lock")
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
        self._last_screen_capture: tuple[tuple[int, int, int, int], bytes, str] | None = None
        self._last_action_capture_png: bytes | None = None
        self._last_desktop_zoom_png: bytes | None = None
        self.control_mode: str = "copilot"
        self.resource_mode: str = "balanced"
        self.browser_mode: str = "auto"
        self.wechat_mode: str = "readonly"

    def get_modes(self) -> dict[str, str]:
        return {"control_mode": self.control_mode, "resource_mode": self.resource_mode}

    def get_channel_modes(self) -> dict[str, str]:
        return {"browser_mode": self.browser_mode, "wechat_mode": self.wechat_mode}

    def set_modes(
        self,
        *,
        control_mode: str | None = None,
        resource_mode: str | None = None,
        browser_mode: str | None = None,
        wechat_mode: str | None = None,
    ) -> dict[str, str]:
        if control_mode is not None:
            cm = str(control_mode).strip().lower()
            if cm in {"observe", "tutor", "copilot", "auto"}:
                self.control_mode = cm
        if resource_mode is not None:
            rm = str(resource_mode).strip().lower()
            if rm in {"eco", "balanced", "live"}:
                self.resource_mode = rm
        if browser_mode is not None:
            bm = str(browser_mode).strip().lower()
            if bm in {"auto", "user_edge", "cdp_edge", "isolated"}:
                self.browser_mode = bm
        if wechat_mode is not None:
            wm = str(wechat_mode).strip().lower()
            if wm in {"readonly", "draft_assist", "interactive_confirm"}:
                self.wechat_mode = wm
                self.action_gate.set_wechat_mode(wm)
        return self.get_modes()

    def launch_clean_edge(self, *, url: str = "https://www.youtube.com/", port: int = 9222) -> dict[str, Any]:
        """Launch a normal native Edge work window without --enable-automation flags."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        res = launch_clean_edge_for_cdp(self.state_root, port=port, start_url=url)
        self.audit_logger.record("launch_clean_edge", status=res.get("status"), ok=res.get("ok"))
        return res

    def get_resource_profile(self, *, degraded: bool = False) -> dict[str, Any]:
        """Return concrete execution budgets driven by resource_mode (forced to eco on soft degrade)."""
        tier = "eco" if degraded else self.resource_mode
        if tier == "eco":
            return {
                "tier": "eco",
                "max_long_edge": 1024,
                "keep_last_screenshots": 1,
                "max_turns": 10,
                "post_action_wait_s": 0.35,
                "prune_tools": True,
            }
        if tier == "live":
            return {
                "tier": "live",
                "max_long_edge": 1600,
                "keep_last_screenshots": 2,
                "max_turns": 24 if self.control_mode == "auto" else 20,
                "post_action_wait_s": 0.18,
                "prune_tools": False,
            }
        return {
            "tier": "balanced",
            "max_long_edge": 1440,
            "keep_last_screenshots": 2,
            "max_turns": 16,
            "post_action_wait_s": 0.30,
            "prune_tools": False,
        }

    def start_new_task(self) -> None:
        """Reset per-task step/time/cost bounds without closing the browser or clearing cookies."""
        self.web_executor.start_new_task()

    def _check_control_mode(self, action: str) -> dict[str, Any] | None:
        """Enforce control_mode uniformly across web, desktop, clipboard, and recipe channels."""
        if self.control_mode == "observe" and action in _OBSERVE_BLOCKED_ACTIONS:
            self.audit_logger.record("control_mode_blocked", mode="observe", action=action)
            return {
                "ok": False,
                "status": "mode_observe_only",
                "message": "当前处于「只看」模式，已阻止执行操作。可切换至「指引」或「协作」模式。",
            }
        if self.control_mode == "tutor" and action in _TUTOR_BLOCKED_ACTIONS:
            self.audit_logger.record("control_mode_blocked", mode="tutor", action=action)
            return {
                "ok": False,
                "status": "mode_tutor_only",
                "message": "当前处于「指引」模式，仅允许查看与屏幕高亮指引，未自动执行操作。",
            }
        return None

    def _capture_for_verify(
        self,
        hwnd: int | None = None,
        *,
        max_long_edge: int = 1600,
    ) -> tuple[bytes, str, tuple[int, int, int, int], DesktopWindowInfo | None]:
        """Capture window (or full virtual screen) in memory with HUD hidden."""
        win = get_window_info(hwnd) if hwnd else None
        bbox = win.bbox if (win is not None and not win.is_minimized) else get_virtual_screen_rect()
        with stealth_hud_for_capture():
            frame = capture_region_png(bbox=bbox, max_long_edge=max_long_edge)
        return frame.png_bytes, frame.phash_hex, bbox, win

    def _check_screen_target_allowed(
        self,
        action: str,
        *,
        px: int,
        py: int,
        target_label: str = "",
    ) -> tuple[bool, dict[str, Any] | None]:
        """Fail-closed ActionGate check on BOTH the window under (px, py) and the foreground window."""
        pt_win = get_window_at_point(px, py)
        fg_win = get_window_info(None)
        checked = [w for w in (pt_win, fg_win) if w is not None]
        if not checked:
            decision = self.action_gate.evaluate(
                ActionRequest(channel="desktop", action=action, target=target_label or f"screen({px},{py})")
            )
            if not decision.allowed:
                return False, {"ok": False, "status": "denied", "message": decision.reason}
            return True, None
        for w in checked:
            decision = self.action_gate.evaluate(
                ActionRequest(
                    channel="desktop",
                    action=action,
                    target=target_label or f"hwnd:{w.hwnd} ({px},{py})",
                    origin_or_process=w.process_name,
                    window_title=w.title,
                )
            )
            if not decision.allowed:
                self.audit_logger.record(f"{action}_denied", hwnd=w.hwnd, rule_id=decision.rule_id)
                return False, {"ok": False, "status": "denied", "message": decision.reason}
        return True, None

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
        background: bool = False,
        cdp_url: str = "",
        timeout_ms: int = 45000,
    ) -> dict[str, Any]:
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        mode_err = self._check_control_mode("browser_open")
        if mode_err is not None:
            return mode_err
        if self.session.state == SessionState.PAUSED_FOR_HUMAN:
            return {
                "ok": False,
                "status": "paused_for_human",
                "message": "Cannot reopen browser while paused for human handoff",
            }
        target_url = url.strip()
        if target_url and "://" not in target_url:
            target_url = f"https://{target_url}"

        clean_cdp = str(cdp_url or "").strip()
        if not clean_cdp:
            if self.browser_mode == "user_edge":
                return {
                    "ok": False,
                    "status": "use_user_edge_window",
                    "message": "当前浏览器模式为「直控我当前 Edge」，不另开独立浏览器。请调用 desktop_list_windows 找到用户的 msedge.exe 窗口，切过去后按 Ctrl+T、Ctrl+L 输入网址并视觉操作。",
                }
            if self.browser_mode in {"auto", "cdp_edge"}:
                detected_cdp = probe_loopback_cdp(9222)
                if detected_cdp:
                    clean_cdp = detected_cdp
                elif self.browser_mode == "cdp_edge":
                    return {
                        "ok": False,
                        "status": "cdp_edge_not_running",
                        "message": "未检测到正常 Edge 工作窗 (127.0.0.1:9222)。请先在设置里点击「打开正常 Edge 工作窗」登录一次，或切为「直控我当前 Edge」。",
                    }
                elif self.browser_mode == "auto" and not background and not headless and target_url:
                    host = (urlparse(target_url).hostname or "").lower()
                    if host in _LOGIN_SENSITIVE_HOSTS:
                        return {
                            "ok": False,
                            "status": "prefer_user_edge_for_login",
                            "message": "该站点需要个人登录态，独立测试浏览器可能被 Google 等登录风控拦截。请优先调用 desktop_list_windows 找到用户已打开的 msedge.exe 窗口并按 Ctrl+T / Ctrl+L 访问；或请用户在设置里点「打开正常 Edge 工作窗」登录一次。",
                        }
        reused = False
        if clean_cdp:
            if self.session.is_open and self.session.cdp_attached and self.session.cdp_url == clean_cdp:
                reused = True
                self.session.background = bool(background)
            else:
                self.session.attach_cdp(cdp_url=clean_cdp, open_new_tab=True, background=background)
                self.audit_logger.record("browser_attach_cdp", cdp_url=clean_cdp, background=bool(background))
        else:
            effective_headless = bool(headless or background)
            reused = (
                self.session.is_open
                and not self.session.cdp_attached
                and self.session.profile_name == profile_name
                and self.session.headless == effective_headless
            )
            if reused:
                self.session.background = bool(background)
                if not background:
                    try:
                        self.session.page.bring_to_front()
                    except Exception:
                        pass
            else:
                self.session.open(profile_name=profile_name, headless=effective_headless, background=background)
                self.audit_logger.record(
                    "browser_open",
                    profile=profile_name,
                    channel=self.session.channel_used,
                    background=bool(background),
                )

        if target_url:
            if (
                self.web_executor.task_state.steps == 0
                and self.web_executor.task_state.elapsed_seconds() >= self.budget_ledger.max_seconds_per_task
            ):
                self.web_executor.start_new_task()
            res = self.web_executor.goto(target_url, timeout_ms=timeout_ms)
            return {
                "ok": res.ok,
                "status": res.status,
                "message": res.message,
                "data": res.data,
                "background": self.session.background,
                "cdp_attached": self.session.cdp_attached,
            }
        return {
            "ok": True,
            "status": "ok",
            "channel": self.session.channel_used,
            "profile": profile_name,
            "reused": reused,
            "background": self.session.background,
            "cdp_attached": self.session.cdp_attached,
        }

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
        if action in {"goto", "click_som", "type_som", "scroll"}:
            mode_err = self._check_control_mode(f"browser_{action}")
            if mode_err is not None:
                return mode_err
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
        mode_err = self._check_control_mode("clipboard_stage_draft")
        if mode_err is not None:
            return mode_err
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
        mode_err = self._check_control_mode("desktop_focus_window")
        if mode_err is not None:
            return mode_err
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
        try:
            with self.desktop_writer_lock.acquire("desktop_focus_window"):
                res = focus_desktop_window(win.hwnd)
        except DesktopBusyError:
            return {
                "ok": False,
                "status": "desktop_busy",
                "message": "另一个 BobPilot 任务正在操控桌面，已避免并发抢夺鼠标。请稍后重试。",
            }
        self.audit_logger.record("desktop_focus_window", hwnd=win.hwnd, ok=res.get("ok"), process=win.process_name)
        return res

    def desktop_capture_window(
        self,
        *,
        hwnd: int | None = None,
        focus_first: bool = True,
        max_long_edge: int | None = None,
    ) -> dict[str, Any]:
        """Capture a window (or current foreground window if hwnd is None) into memory."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        edge = int(max_long_edge) if max_long_edge is not None else int(self.get_resource_profile()["max_long_edge"])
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
            frame = capture_region_png(bbox=win.bbox, max_long_edge=edge)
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
        if self.control_mode == "observe":
            return {
                "ok": False,
                "status": "mode_observe_only",
                "message": "当前处于「只看」模式，未执行点击。可切换至「指引」或「协作」模式。",
            }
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
        if self.control_mode == "tutor":
            px, py = norm_to_screen_pixel(win.bbox, x_norm, y_norm)
            show_tutor_overlay(px - 56, py - 24, px + 56, py + 24, label="请点击此处")
            return {
                "ok": True,
                "status": "tutor_guided",
                "message": "已在目标位置显示高亮框指引（未自动点击）。",
                "guided_px": [px, py],
            }
        prof = self.get_resource_profile()
        edge = int(prof["max_long_edge"])
        try:
            with self.desktop_writer_lock.acquire("desktop_view_click"):
                if not win.is_foreground:
                    fres = focus_desktop_window(win.hwnd)
                    if not fres.get("ok"):
                        return fres
                    win = get_window_info(win.hwnd) or win
                pre_png: bytes = b""
                pre_hash = ""
                try:
                    pre_png, pre_hash, _, _ = self._capture_for_verify(win.hwnd, max_long_edge=edge)
                except Exception:
                    pass
                res = self.desktop_actuator.move_and_click(
                    win.hwnd,
                    win.bbox,
                    x_norm,
                    y_norm,
                    double_click=double_click,
                )
                new_fg: DesktopWindowInfo | None = None
                diff_dist: int | None = None
                roi_changed: bool | None = None
                if res.get("ok"):
                    time.sleep(float(prof["post_action_wait_s"]))
                    new_fg = get_window_info(None)
                    try:
                        post_png, post_hash, _bbox, post_win = self._capture_for_verify(
                            new_fg.hwnd if new_fg else win.hwnd, max_long_edge=edge
                        )
                        self._last_action_capture_png = post_png
                        if post_win is not None:
                            self._last_desktop_capture = (post_win, post_png)
                        if pre_hash:
                            diff_dist = hamming_distance_hex(pre_hash, post_hash)
                        if pre_png:
                            roi_changed = _compute_roi_changed(pre_png, post_png, x_norm, y_norm)
                    except Exception:
                        pass
        except DesktopBusyError:
            return {
                "ok": False,
                "status": "desktop_busy",
                "message": "另一个 BobPilot 任务正在操控桌面，已避免并发抢夺鼠标。请稍后重试。",
            }
        self.audit_logger.record(
            "desktop_view_click",
            hwnd=win.hwnd,
            process=win.process_name,
            x_norm=round(float(x_norm), 1),
            y_norm=round(float(y_norm), 1),
            ok=res.get("ok"),
            status=res.get("status"),
            diff_distance=diff_dist,
            roi_changed=roi_changed,
        )
        out_res = {**res, "new_foreground": new_fg.to_dict() if new_fg else None}
        if diff_dist is not None:
            out_res["diff_distance"] = diff_dist
            out_res["screen_changed"] = diff_dist > 0
            out_res["roi_changed"] = roi_changed
            out_res["post_capture_attached"] = self._last_action_capture_png is not None
        return out_res

    def desktop_capture_screen(self, *, max_long_edge: int | None = None) -> dict[str, Any]:
        """Capture the full virtual desktop screen into memory (0..1000 screen coords)."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        edge = int(max_long_edge) if max_long_edge is not None else int(self.get_resource_profile()["max_long_edge"])
        fg = default_foreground_probe()
        if fg.is_elevated:
            self.audit_logger.record("desktop_capture_screen_denied", rule_id="foreground_elevated")
            return {"ok": False, "status": "denied", "message": "Foreground window is elevated or unverifiable"}
        fg_win = get_window_info(None)
        decision = self.action_gate.evaluate(
            ActionRequest(
                channel="desktop",
                action="capture_screen",
                origin_or_process=(fg_win.process_name if fg_win else fg.process_name) or "explorer.exe",
                window_title=fg_win.title if fg_win else "",
            )
        )
        if not decision.allowed:
            self.audit_logger.record("desktop_capture_screen_denied", rule_id=decision.rule_id)
            return {"ok": False, "status": "denied", "message": decision.reason}
        rect = get_virtual_screen_rect()
        with stealth_hud_for_capture():
            frame = capture_region_png(bbox=rect, max_long_edge=edge)
        self._last_screen_capture = (rect, frame.png_bytes, frame.phash_hex)
        self._last_action_capture_png = frame.png_bytes
        self.audit_logger.record(
            "desktop_capture_screen",
            width=frame.width,
            height=frame.height,
            bytes=len(frame.png_bytes),
        )
        return {
            "ok": True,
            "width": frame.width,
            "height": frame.height,
            "bytes": len(frame.png_bytes),
            "saved_to_disk": False,
            "coord_system": "0..1000 normalized across full screen",
            "foreground": fg_win.to_dict() if fg_win else None,
        }

    def desktop_inspect_ui(
        self,
        *,
        hwnd: int | None = None,
        max_depth: int = 2,
        max_controls: int = 25,
    ) -> dict[str, Any]:
        """Inspect bounded shallow UIA controls on standard non-IM Windows apps with 0..1000 center coords."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        win = get_window_info(int(hwnd) if hwnd is not None else None)
        if win is None:
            return {"ok": False, "status": "window_not_found", "message": "Target window not found"}
        res = query_shallow_controls(
            hwnd=win.hwnd,
            process_name=win.process_name,
            window_title=win.title,
            max_depth=max_depth,
            max_controls=max_controls,
            action_gate=self.action_gate,
        )
        if not res.ok:
            return {"ok": False, "status": res.status, "message": res.message}
        w_w = max(1, win.width)
        w_h = max(1, win.height)
        controls = []
        for c in res.controls:
            x0, y0, x1, y1 = c.bbox
            cx = (x0 + x1) / 2.0
            cy = (y0 + y1) / 2.0
            x_norm = round(max(0.0, min(1000.0, ((cx - win.left) / w_w) * 1000.0)), 1)
            y_norm = round(max(0.0, min(1000.0, ((cy - win.top) / w_h) * 1000.0)), 1)
            controls.append(
                {
                    "name": c.name,
                    "type": c.control_type,
                    "x_norm": x_norm,
                    "y_norm": y_norm,
                    "is_password": c.is_password,
                }
            )
        self.audit_logger.record("desktop_inspect_ui", hwnd=win.hwnd, count=len(controls))
        return {
            "ok": True,
            "hwnd": win.hwnd,
            "title": win.title,
            "process_name": win.process_name,
            "count": len(controls),
            "controls": controls,
        }

    def desktop_click(
        self,
        *,
        x_norm: float,
        y_norm: float,
        hwnd: int | None = None,
        button: str = "left",
        double_click: bool = False,
        target_label: str = "",
    ) -> dict[str, Any]:
        """General visual desktop click (left/right/middle/double) with post-click screenshot diff."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        btn = str(button or "left").lower()
        if btn not in {"left", "right", "middle"}:
            return {"ok": False, "status": "invalid_args", "message": f"Unsupported button: {button!r}"}

        if self.control_mode == "observe":
            return {
                "ok": False,
                "status": "mode_observe_only",
                "message": "当前处于「只看」模式，未执行点击。可切换至「指引」或「协作」模式。",
            }

        target_hwnd = 0
        win: DesktopWindowInfo | None = None
        if hwnd is not None:
            win = get_window_info(int(hwnd))
            if win is None:
                return {"ok": False, "status": "window_not_found", "message": f"Window {hwnd} not found"}
            decision = self.action_gate.evaluate(
                ActionRequest(
                    channel="desktop",
                    action="desktop_click",
                    target=target_label or f"hwnd:{win.hwnd} ({x_norm},{y_norm})",
                    origin_or_process=win.process_name,
                    window_title=win.title,
                )
            )
            if not decision.allowed:
                self.audit_logger.record("desktop_click_denied", hwnd=win.hwnd, rule_id=decision.rule_id)
                return {"ok": False, "status": "denied", "message": decision.reason}
            target_hwnd = win.hwnd
            rect = win.bbox
            px, py = norm_to_screen_pixel(rect, x_norm, y_norm)
        else:
            rect = get_virtual_screen_rect()
            px, py = norm_to_screen_pixel(rect, x_norm, y_norm)
            ok_target, deny_res = self._check_screen_target_allowed("desktop_click", px=px, py=py, target_label=target_label)
            if not ok_target:
                return deny_res or {"ok": False, "status": "denied", "message": "Denied by ActionGate"}

        if self.control_mode == "tutor":
            t_dec = self.action_gate.evaluate(
                ActionRequest(channel="desktop", action="tutor_highlight", target=target_label or f"({px},{py})")
            )
            if not t_dec.allowed:
                return {"ok": False, "status": "denied", "message": t_dec.reason}
            show_tutor_overlay(px - 60, py - 24, px + 60, py + 24, label=target_label or "请点击此处")
            self.audit_logger.record("tutor_highlight", px=px, py=py, label=target_label[:40])
            return {
                "ok": True,
                "status": "tutor_guided",
                "message": f"已在目标位置（{target_label or '高亮框'}）显示点击指引，未自动点击。",
                "guided_px": [px, py],
            }

        prof = self.get_resource_profile()
        edge = int(prof["max_long_edge"])
        try:
            with self.desktop_writer_lock.acquire("desktop_click"):
                if win is not None and not win.is_foreground:
                    fres = focus_desktop_window(win.hwnd)
                    if not fres.get("ok"):
                        return fres
                    win = get_window_info(win.hwnd) or win
                    rect = win.bbox

                pre_png: bytes = b""
                pre_hash = ""
                try:
                    pre_png, pre_hash, _, _ = self._capture_for_verify(target_hwnd if target_hwnd else None, max_long_edge=edge)
                except Exception:
                    pass

                res = self.desktop_actuator.move_and_click(
                    target_hwnd,
                    rect,
                    x_norm,
                    y_norm,
                    button=btn,
                    double_click=double_click,
                )
                new_fg: DesktopWindowInfo | None = None
                diff_dist: int | None = None
                roi_changed: bool | None = None
                if res.get("ok"):
                    time.sleep(float(prof["post_action_wait_s"]))
                    new_fg = get_window_info(None)
                    try:
                        cap_hwnd = target_hwnd if target_hwnd else None
                        post_png, post_hash, post_bbox, post_win = self._capture_for_verify(cap_hwnd, max_long_edge=edge)
                        self._last_action_capture_png = post_png
                        if cap_hwnd and post_win is not None:
                            self._last_desktop_capture = (post_win, post_png)
                        else:
                            self._last_screen_capture = (post_bbox, post_png, post_hash)
                        if pre_hash:
                            diff_dist = hamming_distance_hex(pre_hash, post_hash)
                        if pre_png:
                            roi_changed = _compute_roi_changed(pre_png, post_png, x_norm, y_norm)
                    except Exception:
                        pass
        except DesktopBusyError:
            return {
                "ok": False,
                "status": "desktop_busy",
                "message": "另一个 BobPilot 任务正在操控桌面，已避免并发抢夺鼠标。请稍后重试。",
            }
        self.audit_logger.record(
            "desktop_click",
            hwnd=target_hwnd,
            button=btn,
            double_click=bool(double_click),
            x_norm=round(float(x_norm), 1),
            y_norm=round(float(y_norm), 1),
            ok=res.get("ok"),
            status=res.get("status"),
            diff_distance=diff_dist,
            roi_changed=roi_changed,
        )
        out_res = {**res, "new_foreground": new_fg.to_dict() if new_fg else None}
        if diff_dist is not None:
            out_res["diff_distance"] = diff_dist
            out_res["screen_changed"] = diff_dist > 0
            out_res["roi_changed"] = roi_changed
            out_res["post_capture_attached"] = self._last_action_capture_png is not None
        return out_res

    def desktop_drag(
        self,
        *,
        x1_norm: float,
        y1_norm: float,
        x2_norm: float,
        y2_norm: float,
        hwnd: int | None = None,
    ) -> dict[str, Any]:
        """Drag left mouse button across a window or full screen with post-action verify."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        if self.control_mode in {"observe", "tutor"}:
            return {"ok": False, "status": f"mode_{self.control_mode}_only", "message": "当前模式不允许自动拖拽。"}
        target_hwnd = 0
        win: DesktopWindowInfo | None = None
        if hwnd is not None:
            win = get_window_info(int(hwnd))
            if win is None:
                return {"ok": False, "status": "window_not_found", "message": f"Window {hwnd} not found"}
            decision = self.action_gate.evaluate(
                ActionRequest(
                    channel="desktop",
                    action="desktop_drag",
                    origin_or_process=win.process_name,
                    window_title=win.title,
                )
            )
            if not decision.allowed:
                return {"ok": False, "status": "denied", "message": decision.reason}
            target_hwnd = win.hwnd
            rect = win.bbox
        else:
            rect = get_virtual_screen_rect()
            px, py = norm_to_screen_pixel(rect, x1_norm, y1_norm)
            ok_target, deny_res = self._check_screen_target_allowed("desktop_drag", px=px, py=py)
            if not ok_target:
                return deny_res or {"ok": False, "status": "denied", "message": "Denied by ActionGate"}
        prof = self.get_resource_profile()
        edge = int(prof["max_long_edge"])
        try:
            with self.desktop_writer_lock.acquire("desktop_drag"):
                if win is not None and not win.is_foreground:
                    fres = focus_desktop_window(win.hwnd)
                    if not fres.get("ok"):
                        return fres
                    win = get_window_info(win.hwnd) or win
                    rect = win.bbox
                pre_hash = ""
                try:
                    _, pre_hash, _, _ = self._capture_for_verify(target_hwnd if target_hwnd else None, max_long_edge=edge)
                except Exception:
                    pass
                res = self.desktop_actuator.drag_between(target_hwnd, rect, x1_norm, y1_norm, x2_norm, y2_norm)
                diff_dist: int | None = None
                if res.get("ok"):
                    time.sleep(float(prof["post_action_wait_s"]))
                    try:
                        post_png, post_hash, post_bbox, post_win = self._capture_for_verify(
                            target_hwnd if target_hwnd else None, max_long_edge=edge
                        )
                        self._last_action_capture_png = post_png
                        if target_hwnd and post_win is not None:
                            self._last_desktop_capture = (post_win, post_png)
                        else:
                            self._last_screen_capture = (post_bbox, post_png, post_hash)
                        if pre_hash:
                            diff_dist = hamming_distance_hex(pre_hash, post_hash)
                    except Exception:
                        pass
        except DesktopBusyError:
            return {
                "ok": False,
                "status": "desktop_busy",
                "message": "另一个 BobPilot 任务正在操控桌面，已避免并发抢夺鼠标。请稍后重试。",
            }
        self.audit_logger.record("desktop_drag", hwnd=target_hwnd, ok=res.get("ok"), diff_distance=diff_dist)
        if diff_dist is not None:
            res["diff_distance"] = diff_dist
            res["screen_changed"] = diff_dist > 0
            res["post_capture_attached"] = self._last_action_capture_png is not None
        return res

    def desktop_type(
        self,
        *,
        text: str,
        hwnd: int | None = None,
        press_enter: bool = False,
    ) -> dict[str, Any]:
        """Type Unicode text into a non-IM foreground window (blocked on WeChat/Feishu/privacy)."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        if self.control_mode in {"observe", "tutor"}:
            return {"ok": False, "status": f"mode_{self.control_mode}_only", "message": "当前模式不允许自动输入文字。"}
        win = get_window_info(int(hwnd) if hwnd is not None else None)
        if win is None:
            return {"ok": False, "status": "window_not_found", "message": "Target window not found"}
        decision = self.action_gate.evaluate(
            ActionRequest(
                channel="desktop",
                action="desktop_type",
                origin_or_process=win.process_name,
                window_title=win.title,
                metadata={"press_enter": bool(press_enter)},
            )
        )
        if not decision.allowed:
            if decision.requires_human_confirm:
                self.audit_logger.record("desktop_type_confirm_required", hwnd=win.hwnd, rule_id=decision.rule_id)
                return {"ok": False, "status": "requires_human_confirm", "message": decision.reason}
            self.audit_logger.record("desktop_type_denied", hwnd=win.hwnd, rule_id=decision.rule_id)
            return {"ok": False, "status": "denied", "message": decision.reason}
        prof = self.get_resource_profile()
        edge = int(prof["max_long_edge"])
        try:
            with self.desktop_writer_lock.acquire("desktop_type"):
                if not win.is_foreground:
                    fres = focus_desktop_window(win.hwnd)
                    if not fres.get("ok"):
                        return fres
                    win = get_window_info(win.hwnd) or win
                pre_hash = ""
                try:
                    _, pre_hash, _, _ = self._capture_for_verify(win.hwnd, max_long_edge=edge)
                except Exception:
                    pass
                res = self.desktop_actuator.type_text(text, target_hwnd=win.hwnd, press_enter=press_enter)
                diff_dist: int | None = None
                if res.get("ok"):
                    time.sleep(float(prof["post_action_wait_s"]))
                    try:
                        post_png, post_hash, _, post_win = self._capture_for_verify(win.hwnd, max_long_edge=edge)
                        self._last_action_capture_png = post_png
                        if post_win is not None:
                            self._last_desktop_capture = (post_win, post_png)
                        if pre_hash:
                            diff_dist = hamming_distance_hex(pre_hash, post_hash)
                    except Exception:
                        pass
        except DesktopBusyError:
            return {
                "ok": False,
                "status": "desktop_busy",
                "message": "另一个 BobPilot 任务正在操控桌面，已避免并发抢夺鼠标。请稍后重试。",
            }
        self.audit_logger.record(
            "desktop_type",
            hwnd=win.hwnd,
            char_count=len(str(text or "")[:500]),
            press_enter=bool(press_enter),
            ok=res.get("ok"),
        )
        if diff_dist is not None:
            res["diff_distance"] = diff_dist
            res["screen_changed"] = diff_dist > 0
            res["post_capture_attached"] = self._last_action_capture_png is not None
        return res

    def desktop_hotkey(
        self,
        *,
        keys: list[str],
        hwnd: int | None = None,
    ) -> dict[str, Any]:
        """Press a validated safe hotkey chord (blocked on WeChat/Feishu/privacy and dangerous combos)."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        if self.control_mode in {"observe", "tutor"}:
            return {"ok": False, "status": f"mode_{self.control_mode}_only", "message": "当前模式不允许自动发送快捷键。"}
        win = get_window_info(int(hwnd) if hwnd is not None else None)
        if win is not None:
            decision = self.action_gate.evaluate(
                ActionRequest(
                    channel="desktop",
                    action="desktop_key",
                    target="+".join(str(k) for k in keys),
                    origin_or_process=win.process_name,
                    window_title=win.title,
                )
            )
            if not decision.allowed:
                if decision.requires_human_confirm:
                    self.audit_logger.record("desktop_hotkey_confirm_required", hwnd=win.hwnd, rule_id=decision.rule_id)
                    return {"ok": False, "status": "requires_human_confirm", "message": decision.reason}
                self.audit_logger.record("desktop_hotkey_denied", hwnd=win.hwnd, rule_id=decision.rule_id)
                return {"ok": False, "status": "denied", "message": decision.reason}
        prof = self.get_resource_profile()
        edge = int(prof["max_long_edge"])
        try:
            with self.desktop_writer_lock.acquire("desktop_hotkey"):
                if win is not None and hwnd is not None and not win.is_foreground:
                    fres = focus_desktop_window(win.hwnd)
                    if not fres.get("ok"):
                        return fres
                pre_hash = ""
                try:
                    _, pre_hash, _, _ = self._capture_for_verify(hwnd, max_long_edge=edge)
                except Exception:
                    pass
                res = self.desktop_actuator.press_hotkey(keys, target_hwnd=int(hwnd) if hwnd is not None else None)
                diff_dist: int | None = None
                if res.get("ok"):
                    time.sleep(float(prof["post_action_wait_s"]) + 0.1)
                    try:
                        post_png, post_hash, post_bbox, _ = self._capture_for_verify(None, max_long_edge=edge)
                        self._last_action_capture_png = post_png
                        self._last_screen_capture = (post_bbox, post_png, post_hash)
                        if pre_hash:
                            diff_dist = hamming_distance_hex(pre_hash, post_hash)
                    except Exception:
                        pass
        except DesktopBusyError:
            return {
                "ok": False,
                "status": "desktop_busy",
                "message": "另一个 BobPilot 任务正在操控桌面，已避免并发抢夺鼠标。请稍后重试。",
            }
        self.audit_logger.record("desktop_hotkey", keys=keys, ok=res.get("ok"), status=res.get("status"))
        if diff_dist is not None:
            res["diff_distance"] = diff_dist
            res["screen_changed"] = diff_dist > 0
            res["post_capture_attached"] = self._last_action_capture_png is not None
        return res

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
        mode_err = self._check_control_mode("desktop_scroll")
        if mode_err is not None:
            return mode_err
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
        try:
            with self.desktop_writer_lock.acquire("desktop_scroll"):
                if not win.is_foreground:
                    fres = focus_desktop_window(win.hwnd)
                    if not fres.get("ok"):
                        return fres
                    win = get_window_info(win.hwnd) or win
                res = self.desktop_actuator.scroll_at(win.hwnd, win.bbox, dy, x_norm=x_norm, y_norm=y_norm)
        except DesktopBusyError:
            return {
                "ok": False,
                "status": "desktop_busy",
                "message": "另一个 BobPilot 任务正在操控桌面，已避免并发抢夺鼠标。请稍后重试。",
            }
        self.audit_logger.record("desktop_scroll", hwnd=win.hwnd, dy=int(dy), ok=res.get("ok"))
        return res

    def desktop_press_escape(self, *, hwnd: int | None = None) -> dict[str, Any]:
        """Press strictly VK_ESCAPE to dismiss popup image viewers/overlays."""
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        mode_err = self._check_control_mode("desktop_press_escape")
        if mode_err is not None:
            return mode_err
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
        try:
            with self.desktop_writer_lock.acquire("desktop_press_escape"):
                res = self.desktop_actuator.press_escape(target_hwnd=int(hwnd) if hwnd is not None else None)
        except DesktopBusyError:
            return {
                "ok": False,
                "status": "desktop_busy",
                "message": "另一个 BobPilot 任务正在操控桌面，已避免并发抢夺鼠标。请稍后重试。",
            }
        self.audit_logger.record("desktop_press_escape", hwnd=hwnd, ok=res.get("ok"))
        return res

    def feishu_status(self) -> dict[str, Any]:
        return self.feishu.status()

    def recipe_list(self) -> list[dict[str, Any]]:
        return self.recipe_store.list_recipes()

    def recipe_replay(self, *, recipe_name: str, params_json: str = "{}") -> dict[str, Any]:
        if self.kill_switch.is_triggered:
            return {"ok": False, "status": "emergency_stopped", "message": self.kill_switch.reason}
        mode_err = self._check_control_mode("recipe_replay")
        if mode_err is not None:
            return mode_err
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

    # Playwright Sync API cannot run inside FastMCP's asyncio event loop and is greenlet-pinned
    # to the single thread that created it. Route every Playwright-touching tool through one
    # dedicated worker thread so there is no running event loop and thread affinity is preserved.
    pw_executor = concurrent.futures.ThreadPoolExecutor(
        max_workers=1,
        thread_name_prefix="bob-pilot-pw",
    )

    async def _run_pw(fn, *args, **kwargs):
        loop = asyncio.get_running_loop()
        return await loop.run_in_executor(pw_executor, functools.partial(fn, *args, **kwargs))

    def _shutdown_pw() -> None:
        try:
            pw_executor.submit(svc.session.close).result(timeout=2.0)
        except Exception:
            pass
        pw_executor.shutdown(wait=False)

    atexit.register(_shutdown_pw)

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
    async def pilot_browser_open(
        profile_name: str = "work",
        url: str = "",
        headless: bool = False,
        background: bool = False,
        cdp_url: str = "",
    ) -> str:
        """Open isolated Work Profile or attach to loopback user browser CDP without disturbing active tabs."""
        res = await _run_pw(
            svc.browser_open,
            profile_name=profile_name,
            url=url,
            headless=headless,
            background=background,
            cdp_url=cdp_url,
        )
        return json.dumps(res, ensure_ascii=False)

    @mcp.tool()
    async def pilot_browser_snapshot(max_elements: int = 60) -> str:
        """Return a token-budgeted interactive AXTree/SoM snapshot with passwords redacted."""
        res = await _run_pw(svc.browser_snapshot, max_elements=max_elements)
        return json.dumps(res, ensure_ascii=False)

    @mcp.tool()
    async def pilot_browser_act(
        action: str,
        som_id: int | None = None,
        text: str = "",
        url: str = "",
        dy: int = 500,
    ) -> str:
        """Execute a gated web action (red-tier actions pause for local human confirmation)."""
        res = await _run_pw(
            svc.browser_act,
            action=action,
            som_id=som_id,
            text=text,
            url=url,
            dy=dy,
            human_confirmed=False,
        )
        return json.dumps(res, ensure_ascii=False)

    @mcp.tool()
    async def pilot_hitl_resume(resume_token: str = "") -> str:
        """Resume a paused browser session using a single-use local human resume_token."""
        res = await _run_pw(svc.hitl_resume, resume_token=resume_token)
        return json.dumps(res, ensure_ascii=False)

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
    def pilot_desktop_capture_screen(max_long_edge: int = 1600):
        """Capture the full virtual desktop screen into memory (0..1000 screen coords)."""
        from mcp.server.fastmcp import Image as McpImage

        meta = svc.desktop_capture_screen(max_long_edge=max_long_edge)
        meta_json = json.dumps(meta, ensure_ascii=False)
        if meta.get("ok") and svc._last_screen_capture is not None:
            return [meta_json, McpImage(data=svc._last_screen_capture[1], format="png")]
        return meta_json

    @mcp.tool()
    def pilot_desktop_inspect_ui(hwnd: int | None = None, max_depth: int = 2, max_controls: int = 25) -> str:
        """Inspect shallow UIA controls on standard non-IM Windows apps (refuses WeChat/Feishu/1Password)."""
        return json.dumps(
            svc.desktop_inspect_ui(hwnd=hwnd, max_depth=max_depth, max_controls=max_controls),
            ensure_ascii=False,
        )

    @mcp.tool()
    def pilot_desktop_click(
        x_norm: float,
        y_norm: float,
        hwnd: int | None = None,
        button: str = "left",
        double_click: bool = False,
        target_label: str = "",
    ) -> str:
        """General visual desktop click (left/right/middle/double) with post-click screenshot diff."""
        return json.dumps(
            svc.desktop_click(
                x_norm=x_norm,
                y_norm=y_norm,
                hwnd=hwnd,
                button=button,
                double_click=double_click,
                target_label=target_label,
            ),
            ensure_ascii=False,
        )

    @mcp.tool()
    def pilot_desktop_drag(
        x1_norm: float,
        y1_norm: float,
        x2_norm: float,
        y2_norm: float,
        hwnd: int | None = None,
    ) -> str:
        """Drag left mouse button across a non-IM window or full screen."""
        return json.dumps(
            svc.desktop_drag(x1_norm=x1_norm, y1_norm=y1_norm, x2_norm=x2_norm, y2_norm=y2_norm, hwnd=hwnd),
            ensure_ascii=False,
        )

    @mcp.tool()
    def pilot_desktop_type(text: str, hwnd: int | None = None, press_enter: bool = False) -> str:
        """Type Unicode text into a non-IM foreground window (blocked on WeChat/Feishu/privacy)."""
        return json.dumps(
            svc.desktop_type(text=text, hwnd=hwnd, press_enter=press_enter),
            ensure_ascii=False,
        )

    @mcp.tool()
    def pilot_desktop_hotkey(keys: list[str], hwnd: int | None = None) -> str:
        """Send a validated safe keyboard shortcut chord (e.g. ['win','i'], ['ctrl','c'])."""
        return json.dumps(
            svc.desktop_hotkey(keys=keys, hwnd=hwnd),
            ensure_ascii=False,
        )

    @mcp.tool()
    def pilot_feishu_status() -> str:
        """Show compliant Feishu dual-track status (official API/CLI vs web client)."""
        return json.dumps(svc.feishu_status(), ensure_ascii=False)

    @mcp.tool()
    def pilot_recipe_list() -> str:
        """List saved $0 deterministic web recipes."""
        return json.dumps(svc.recipe_list(), ensure_ascii=False)

    @mcp.tool()
    async def pilot_recipe_replay(recipe_name: str, params_json: str = "{}") -> str:
        """Replay a saved web recipe at $0 LLM cost through ActionGate safety checks."""
        res = await _run_pw(svc.recipe_replay, recipe_name=recipe_name, params_json=params_json)
        return json.dumps(res, ensure_ascii=False)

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
