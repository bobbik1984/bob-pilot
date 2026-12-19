"""Policy-gated Web Executor wrapping BrowserSessionManager + Hybrid Perceptor."""

from __future__ import annotations

import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from bob_pilot.executor.visual_cursor import VisualCursorController
from bob_pilot.host.safety import EmergencyStopError, FocusLostError, KillSwitch, WebFocusLock, extract_origin
from bob_pilot.perception.browser_session import BrowserSessionManager, SessionState
from bob_pilot.perception.hybrid_perceptor import (
    PageSnapshot,
    SlidingScreenshotWindow,
    capture_roi_crop,
    extract_page_snapshot,
)
from bob_pilot.runtime.loop_breaker import LoopStatus, StateLoopBreaker, compute_state_fingerprint
from bob_pilot.security.audit import AuditLogger
from bob_pilot.security.policy import ActionGate, ActionRequest, GateDecision, TaskBudgetState


_LIVE_ELEMENT_CHECK_JS = """
(el) => {
  const tag = el.tagName.toLowerCase();
  const inputType = (el.getAttribute('type') || '').toLowerCase();
  const autoComplete = (el.getAttribute('autocomplete') || '').toLowerCase();
  const isPassword = (tag === 'input' && inputType === 'password') || autoComplete.includes('password');
  const label = (
    el.getAttribute('aria-label') ||
    el.getAttribute('placeholder') ||
    (el.labels && el.labels[0] ? el.labels[0].innerText : '') ||
    el.innerText ||
    el.getAttribute('title') ||
    el.getAttribute('name') ||
    ''
  ).replace(/\\s+/g, ' ').trim().slice(0, 80);
  const href = tag === 'a' ? (el.getAttribute('href') || '').slice(0, 160) : '';
  return { tag, input_type: inputType, is_password: isPassword, label, href };
}
"""


def _classify_live_element_action(live: dict[str, Any], requested_action: str = "click_element") -> str:
    """Deterministically promote sensitive live DOM elements to red/forbidden tiers."""
    if live.get("is_password"):
        return "credential_entry"
    tag = str(live.get("tag", "")).lower()
    input_type = str(live.get("input_type", "")).lower()
    label = str(live.get("label", "")).lower()
    href = str(live.get("href", "")).lower()

    if input_type == "file":
        return "upload_file"
    if any(kw in label or kw in href for kw in ("checkout", "pay now", "confirm payment", "微信支付", "支付宝", "立即支付", "付款")):
        return "payment_confirm"
    if requested_action == "click_element" and (
        input_type == "submit"
        or any(kw in label for kw in ("submit", "send", "delete", "remove", "提交", "发送", "删除", "确认"))
    ):
        return "submit_form"
    return requested_action


def _extract_snapshot_resilient(
    page: Any,
    *,
    max_elements: int = 60,
    max_chars: int = 6000,
    retries: int = 3,
) -> PageSnapshot:
    """Retry snapshot extraction across transient navigation/context-destroyed errors."""
    last_exc: Exception | None = None
    attempts = max(1, int(retries))
    for i in range(attempts):
        try:
            return extract_page_snapshot(page, max_elements=max_elements, max_chars=max_chars)
        except Exception as exc:
            last_exc = exc
            if i == attempts - 1:
                break
            try:
                page.wait_for_load_state("domcontentloaded", timeout=5000)
            except Exception:
                pass
            time.sleep(0.6)
    raise last_exc  # type: ignore[misc]


@dataclass(frozen=True)
class ExecutionResult:
    ok: bool
    status: str
    message: str
    data: dict[str, Any] = field(default_factory=dict)
    gate_decision: GateDecision | None = None


class WebExecutor:
    """Executes gated web actions with focus lock, HITL pause/resume, and loop breaking."""

    def __init__(
        self,
        session: BrowserSessionManager,
        action_gate: ActionGate,
        kill_switch: KillSwitch,
        audit_logger: AuditLogger,
        loop_breaker: StateLoopBreaker | None = None,
        task_state: TaskBudgetState | None = None,
    ) -> None:
        self.session = session
        self.action_gate = action_gate
        self.kill_switch = kill_switch
        self.audit_logger = audit_logger
        self.loop_breaker = loop_breaker or StateLoopBreaker()
        self.task_state = task_state or TaskBudgetState()
        self.screenshot_window = SlidingScreenshotWindow(max_frames=2)
        self.visual_cursor = VisualCursorController()
        self._focus_lock: WebFocusLock | None = None
        self._last_snapshot: PageSnapshot | None = None

    def start_new_task(self) -> None:
        """Reset per-task step/time/cost bounds while keeping daily/monthly ledger totals."""
        self.task_state = TaskBudgetState()
        self.loop_breaker.reset()

    def _pin_focus(self) -> None:
        page = self.session.page
        self._focus_lock = WebFocusLock(
            context_id=self.session.context_id,
            page_id=self.session.page_id,
            expected_origin=extract_origin(str(page.url)),
        )

    def _check_preconditions(
        self,
        action: str,
        *,
        target: str = "",
        human_confirmed: bool = False,
        verify_focus: bool = True,
        untrusted_source: bool = False,
        metadata: dict[str, Any] | None = None,
    ) -> ExecutionResult | None:
        try:
            self.kill_switch.assert_active()
        except EmergencyStopError as exc:
            self.audit_logger.record("blocked_kill_switch", action=action, reason=str(exc))
            return ExecutionResult(ok=False, status="emergency_stopped", message=str(exc))

        if self.session.state == SessionState.PAUSED_FOR_HUMAN:
            return ExecutionResult(
                ok=False,
                status="paused_for_human",
                message="Session is paused waiting for human handoff; call resume first",
                data={"pause_info": vars(self.session.pause_info) if self.session.pause_info else {}},
            )

        page = self.session.page
        if verify_focus and self._focus_lock is not None:
            try:
                self._focus_lock.verify(
                    current_context_id=self.session.context_id,
                    current_page_id=self.session.page_id,
                    current_url=str(page.url),
                )
            except FocusLostError as exc:
                self.audit_logger.record("blocked_focus_lost", action=action, reason=str(exc))
                return ExecutionResult(ok=False, status="focus_lost", message=str(exc))

        req = ActionRequest(
            channel="web",
            action=action,
            target=target,
            origin_or_process=extract_origin(str(page.url)),
            window_title=str(page.title()),
            metadata=metadata or {},
            untrusted_source=untrusted_source,
        )
        decision = self.action_gate.evaluate(req, human_confirmed=human_confirmed, task_state=self.task_state)
        self.audit_logger.record(
            "gate_check",
            action=action,
            target=target,
            url=str(page.url),
            allowed=decision.allowed,
            tier=decision.tier,
            rule_id=decision.rule_id,
            requires_human_confirm=decision.requires_human_confirm,
        )
        if not decision.allowed:
            if decision.requires_human_confirm:
                self.session.pause_for_human(decision.reason, pending_action=action)
                return ExecutionResult(
                    ok=False,
                    status="requires_human_confirm",
                    message=decision.reason,
                    gate_decision=decision,
                )
            return ExecutionResult(
                ok=False,
                status="denied",
                message=decision.reason,
                gate_decision=decision,
            )
        return None

    def _snapshot_fingerprint(self, snap: PageSnapshot) -> str:
        return compute_state_fingerprint(snap.url, snap.to_compact_text(max_chars=2500))

    def _validate_destination_privacy(self, snap: PageSnapshot) -> ExecutionResult | None:
        """Re-check destination origin and title against privacy blacklist before returning content."""
        req = ActionRequest(
            channel="web",
            action="page_snapshot",
            origin_or_process=extract_origin(snap.url),
            window_title=snap.title,
        )
        decision = self.action_gate.evaluate(req, task_state=self.task_state)
        if not decision.allowed:
            self.audit_logger.record(
                "destination_blocked",
                url=snap.url,
                rule_id=decision.rule_id,
            )
            return ExecutionResult(
                ok=False,
                status="denied",
                message=decision.reason,
                gate_decision=decision,
            )
        return None

    def _inspect_live_element(self, som_id: int) -> tuple[Any | None, dict[str, Any] | None, str]:
        locator = self.session.page.locator(f'[data-bob-som-id="{int(som_id)}"]')
        count = locator.count()
        if count != 1:
            return None, None, f"SoM element [{som_id}] is stale or ambiguous (count={count})"
        first = locator.first
        live = first.evaluate(_LIVE_ELEMENT_CHECK_JS)
        return first, dict(live), ""

    def goto(self, url: str, *, timeout_ms: int = 30000, wait_until: str = "domcontentloaded") -> ExecutionResult:
        blocked = self._check_preconditions("navigate", target=url, verify_focus=False)
        if blocked is not None:
            return blocked

        page = self.session.page
        try:
            page.goto(url, wait_until=wait_until, timeout=int(timeout_ms))
        except Exception as exc:
            if isinstance(exc, TimeoutError) or type(exc).__name__ == "TimeoutError":
                self._pin_focus()
                self.audit_logger.record("web_goto_timeout", url=url, timeout_ms=int(timeout_ms))
                return ExecutionResult(
                    ok=False,
                    status="timeout",
                    message=f"Navigation timed out after {int(timeout_ms)}ms (browser stays open)",
                )
            raise

        self._pin_focus()
        try:
            snap = _extract_snapshot_resilient(page)
        except Exception as exc:
            return ExecutionResult(ok=False, status="snapshot_error", message=str(exc))
        dest_block = self._validate_destination_privacy(snap)
        if dest_block is not None:
            return dest_block

        self._last_snapshot = snap
        self.action_gate.budget.record_spend(0.0, task_state=self.task_state)
        self.audit_logger.record("web_goto", url=snap.url)

        if snap.captcha_detected:
            self.session.pause_for_human("CAPTCHA detected on page", pending_action="manual_captcha")
            return ExecutionResult(
                ok=False,
                status="paused_for_human",
                message="CAPTCHA detected; paused for human completion",
                data={"snapshot": snap.to_dict()},
            )

        return ExecutionResult(ok=True, status="ok", message="navigated", data={"snapshot": snap.to_dict()})

    def snapshot(self, *, max_elements: int = 60, max_chars: int = 6000) -> ExecutionResult:
        blocked = self._check_preconditions("page_snapshot", verify_focus=False)
        if blocked is not None:
            return blocked

        page = self.session.page
        self._pin_focus()
        try:
            snap = _extract_snapshot_resilient(page, max_elements=max_elements, max_chars=max_chars)
        except Exception as exc:
            return ExecutionResult(ok=False, status="snapshot_error", message=str(exc))
        dest_block = self._validate_destination_privacy(snap)
        if dest_block is not None:
            return dest_block

        self._last_snapshot = snap
        self.audit_logger.record(
            "web_snapshot",
            url=snap.url,
            elements=len(snap.elements),
            has_password=snap.has_password_field,
            captcha=snap.captcha_detected,
        )
        if snap.captcha_detected:
            self.session.pause_for_human("CAPTCHA detected on page", pending_action="manual_captcha")
            return ExecutionResult(
                ok=False,
                status="paused_for_human",
                message="CAPTCHA detected; paused for human completion",
                data={"snapshot": snap.to_dict(), "compact_text": snap.to_compact_text(max_chars=max_chars)},
            )
        return ExecutionResult(
            ok=True,
            status="ok",
            message="snapshot_captured",
            data={"snapshot": snap.to_dict(), "compact_text": snap.to_compact_text(max_chars=max_chars)},
        )

    def _post_action_check(
        self,
        *,
        action_name: str,
        before_fp: str,
        action_key: str,
    ) -> ExecutionResult:
        try:
            after_snap = _extract_snapshot_resilient(self.session.page)
        except Exception as exc:
            return ExecutionResult(ok=False, status="snapshot_error", message=str(exc))
        dest_block = self._validate_destination_privacy(after_snap)
        if dest_block is not None:
            return dest_block

        self._last_snapshot = after_snap
        after_fp = self._snapshot_fingerprint(after_snap)
        loop_res = self.loop_breaker.record(before_fp=before_fp, action_key=action_key, after_fp=after_fp)
        self.action_gate.budget.record_spend(0.0, task_state=self.task_state)
        self.audit_logger.record(
            action_name,
            action_key=action_key,
            url=after_snap.url,
            loop_status=loop_res.status.value,
            captcha=after_snap.captcha_detected,
        )
        if after_snap.captcha_detected:
            self.session.pause_for_human("CAPTCHA detected after action", pending_action="manual_captcha")
            return ExecutionResult(
                ok=False,
                status="paused_for_human",
                message="CAPTCHA detected; paused for human completion",
                data={"snapshot": after_snap.to_dict()},
            )
        if loop_res.status in (LoopStatus.HALT_STUCK, LoopStatus.HALT_ABA_CYCLE):
            return ExecutionResult(
                ok=False,
                status=loop_res.status.value,
                message=loop_res.reason,
                data={"snapshot": after_snap.to_dict()},
            )
        return ExecutionResult(
            ok=True,
            status="ok",
            message="done",
            data={"loop_status": loop_res.status.value, "url": after_snap.url, "snapshot": after_snap.to_dict()},
        )

    def type_som(self, som_id: int, text: str) -> ExecutionResult:
        snap = self._last_snapshot or extract_page_snapshot(self.session.page)
        self._last_snapshot = snap
        locator, live, err = self._inspect_live_element(som_id)
        if locator is None or live is None:
            return ExecutionResult(ok=False, status="not_found", message=err)

        if live.get("is_password"):
            blocked = self._check_preconditions("credential_entry", target=f"som:{som_id}")
            return blocked or ExecutionResult(ok=False, status="denied", message="Password field input blocked")

        blocked = self._check_preconditions("type_draft", target=f"som:{som_id}")
        if blocked is not None:
            return blocked

        before_fp = self._snapshot_fingerprint(snap)
        locator.fill(text, timeout=5000)
        return self._post_action_check(action_name="web_type", before_fp=before_fp, action_key=f"type:{som_id}")

    def click_som(
        self,
        som_id: int,
        *,
        action_type: str = "click_element",
        human_confirmed: bool = False,
        untrusted_source: bool = False,
    ) -> ExecutionResult:
        snap = self._last_snapshot or extract_page_snapshot(self.session.page)
        self._last_snapshot = snap
        locator, live, err = self._inspect_live_element(som_id)
        if locator is None or live is None:
            return ExecutionResult(ok=False, status="not_found", message=err)

        effective_action = _classify_live_element_action(live, requested_action=action_type)
        blocked = self._check_preconditions(
            effective_action,
            target=f"som:{som_id}",
            human_confirmed=human_confirmed,
            untrusted_source=untrusted_source,
        )
        if blocked is not None:
            return blocked

        before_fp = self._snapshot_fingerprint(snap)
        prev_pages = list(self.session.pages)
        animate = not bool(getattr(self.session, "headless", False))
        click_exc: Exception | None = None
        try:
            self.visual_cursor.move_and_click(self.session.page, locator, animate=animate, click_timeout_ms=5000)
        except Exception as exc:
            click_exc = exc

        try:
            self.session.page.wait_for_timeout(450 if animate else 150)
        except Exception:
            pass

        new_pages = [p for p in self.session.pages if p not in prev_pages]
        if new_pages:
            target_page = new_pages[-1]
            try:
                target_page.wait_for_load_state("domcontentloaded", timeout=8000)
            except Exception:
                pass
            try:
                target_page.wait_for_timeout(500 if animate else 100)
            except Exception:
                pass
            self.session.adopt_page(target_page)
        elif click_exc is not None:
            return ExecutionResult(ok=False, status="click_error", message=str(click_exc))

        self._pin_focus()
        return self._post_action_check(action_name="web_click", before_fp=before_fp, action_key=f"click:{som_id}")

    def scroll(self, dy: int = 500) -> ExecutionResult:
        blocked = self._check_preconditions("scroll", target=f"dy:{dy}")
        if blocked is not None:
            return blocked
        animate = not bool(getattr(self.session, "headless", False))
        self.visual_cursor.smooth_scroll(self.session.page, int(dy), animate=animate)
        self.session.page.wait_for_timeout(200 if animate else 50)
        try:
            snap = _extract_snapshot_resilient(self.session.page)
        except Exception as exc:
            return ExecutionResult(ok=False, status="snapshot_error", message=str(exc))
        dest_block = self._validate_destination_privacy(snap)
        if dest_block is not None:
            return dest_block
        self._last_snapshot = snap
        self.action_gate.budget.record_spend(0.0, task_state=self.task_state)
        self.audit_logger.record("web_scroll", dy=int(dy), scroll_y=snap.scroll_y, scroll_height=snap.scroll_height)
        return ExecutionResult(
            ok=True,
            status="ok",
            message="scrolled",
            data={
                "snapshot": snap.to_dict(),
                "compact_text": snap.to_compact_text(),
                "scroll_y": snap.scroll_y,
                "scroll_height": snap.scroll_height,
            },
        )

    def download_by_som(self, som_id: int) -> ExecutionResult:
        locator, live, err = self._inspect_live_element(som_id)
        if locator is None or live is None:
            return ExecutionResult(ok=False, status="not_found", message=err)

        effective_action = _classify_live_element_action(live, requested_action="download_file")
        blocked = self._check_preconditions(effective_action, target=f"som:{som_id}")
        if blocked is not None:
            return blocked
        with self.session.page.expect_download(timeout=5000) as dl_info:
            locator.click()
        dl = dl_info.value
        saved_path = Path(dl.path() or "")
        self.action_gate.budget.record_spend(0.0, task_state=self.task_state)
        self.audit_logger.record("web_download", som_id=som_id, suggested_filename=dl.suggested_filename)
        return ExecutionResult(
            ok=True,
            status="ok",
            message="downloaded",
            data={"suggested_filename": dl.suggested_filename, "temp_path_exists": saved_path.exists()},
        )

    def capture_roi(self, som_id: int) -> ExecutionResult:
        blocked = self._check_preconditions("capture_roi", target=f"som:{som_id}")
        if blocked is not None:
            return blocked
        img = capture_roi_crop(self.session.page, som_id=som_id)
        self.screenshot_window.push(f"som:{som_id}", img)
        self.audit_logger.record("web_roi_capture", som_id=som_id, bytes=len(img))
        return ExecutionResult(ok=True, status="ok", message="roi_captured", data={"bytes": len(img)})

    def resume(self, *, resume_token: str | None = None, require_token: bool = False) -> ExecutionResult:
        try:
            info = self.session.resume_from_human(resume_token=resume_token, require_token=require_token)
        except PermissionError as exc:
            self.audit_logger.record("hitl_resume_denied", reason=str(exc))
            return ExecutionResult(ok=False, status="denied", message=str(exc))
        self._pin_focus()
        self.audit_logger.record("hitl_resume", state=info.get("state", ""), url=info.get("url", ""))
        return ExecutionResult(ok=True, status="ok", message="resumed", data=info)
