"""State-fingerprint loop breaker to halt stuck actions and A->B->A cycles."""

from __future__ import annotations

import hashlib
from dataclasses import dataclass
from enum import Enum


class LoopStatus(str, Enum):
    OK = "ok"
    ESCALATE = "escalate"
    HALT_STUCK = "halt_stuck"
    HALT_ABA_CYCLE = "halt_aba_cycle"


def compute_state_fingerprint(target_id: str, structure_text: str, roi_hash: str = "") -> str:
    """Build a compact deterministic fingerprint ignoring volatile timestamps/cursor."""
    digest = hashlib.sha256()
    digest.update(target_id.encode("utf-8", errors="replace"))
    digest.update(b"\x00")
    digest.update(" ".join(structure_text.split()).encode("utf-8", errors="replace"))
    digest.update(b"\x00")
    digest.update(roi_hash.encode("utf-8", errors="replace"))
    return digest.hexdigest()[:16]


@dataclass(frozen=True)
class LoopAssessment:
    status: LoopStatus
    identical_failures: int
    reason: str


class StateLoopBreaker:
    """Tracks (state_fp, action_key) history and detects stalled loops."""

    def __init__(
        self,
        *,
        escalate_after: int = 2,
        halt_after: int = 3,
        detect_aba: bool = True,
    ) -> None:
        self.escalate_after = escalate_after
        self.halt_after = halt_after
        self.detect_aba = detect_aba
        self._no_progress_counts: dict[tuple[str, str], int] = {}
        self._state_history: list[str] = []

    def reset(self) -> None:
        self._no_progress_counts.clear()
        self._state_history.clear()

    def record(
        self,
        *,
        before_fp: str,
        action_key: str,
        after_fp: str,
    ) -> LoopAssessment:
        key = (before_fp, action_key)
        self._state_history.append(after_fp)

        if before_fp == after_fp:
            count = self._no_progress_counts.get(key, 0) + 1
            self._no_progress_counts[key] = count
            if count >= self.halt_after:
                return LoopAssessment(
                    status=LoopStatus.HALT_STUCK,
                    identical_failures=count,
                    reason=f"Action '{action_key}' made no progress {count} times in state {before_fp}",
                )
            if count >= self.escalate_after:
                return LoopAssessment(
                    status=LoopStatus.ESCALATE,
                    identical_failures=count,
                    reason=f"Action '{action_key}' stalled {count} times; escalate grounding strategy",
                )
            return LoopAssessment(
                status=LoopStatus.OK,
                identical_failures=count,
                reason="Single no-progress attempt tolerated",
            )

        # State changed: reset stuck count for this exact (state, action).
        self._no_progress_counts.pop(key, None)

        # Detect A -> B -> A oscillation across last 3 transitions (4 states including start).
        if self.detect_aba and len(self._state_history) >= 3:
            s0, s1, s2 = self._state_history[-3], self._state_history[-2], self._state_history[-1]
            if s0 == s2 and s0 != s1:
                return LoopAssessment(
                    status=LoopStatus.HALT_ABA_CYCLE,
                    identical_failures=0,
                    reason=f"Detected A->B->A cycle ({s0} -> {s1} -> {s2})",
                )

        return LoopAssessment(
            status=LoopStatus.OK,
            identical_failures=0,
            reason="State progressed normally",
        )
