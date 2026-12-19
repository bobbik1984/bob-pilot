"""Multi-pool smart model router balancing Antigravity Neon High, OpenAI $100 API, and $0 recipes."""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum
from typing import Any

from bob_pilot.security.audit import sanitize_text
from bob_pilot.security.policy import BudgetLedger, TaskBudgetState


class ModelPool(str, Enum):
    LOCAL_ZERO_COST = "local_zero_cost"
    ANTIGRAVITY_MCP = "antigravity_mcp"
    OPENAI_API_FAST = "openai_api_fast"
    OPENAI_API_STRONG = "openai_api_strong"
    CODEX_MCP = "codex_mcp"


@dataclass(frozen=True)
class RoutingRequest:
    task_kind: str  # "recipe" | "dom_step" | "vision_step" | "complex_plan" | "code_automation"
    has_recipe: bool = False
    complexity: str = "low"  # "low" | "medium" | "high"
    needs_vision: bool = False
    realtime_preferred: bool = False
    estimated_cost_usd: float = 0.003


@dataclass(frozen=True)
class RoutingDecision:
    pool: ModelPool
    model_hint: str
    reason: str
    degraded: bool = False


class SmartModelRouter:
    """Routes work to the cheapest compliant pool without ever exceeding the API hard cap."""

    def __init__(
        self,
        budget_ledger: BudgetLedger,
        *,
        prefer_antigravity_mcp: bool = True,
        antigravity_model_hint: str = "gemini-4-neon-high",
        openai_fast_model: str = "gpt-5.6-luna",
        openai_strong_model: str = "gpt-5.6-terra",
        codex_model_hint: str = "gpt-6.3-astra",
    ) -> None:
        self.budget_ledger = budget_ledger
        self.prefer_antigravity_mcp = prefer_antigravity_mcp
        self.antigravity_model_hint = antigravity_model_hint
        self.openai_fast_model = openai_fast_model
        self.openai_strong_model = openai_strong_model
        self.codex_model_hint = codex_model_hint

    def route(self, req: RoutingRequest, *, task_state: TaskBudgetState | None = None) -> RoutingDecision:
        # 1. Zero-cost local recipe replay always wins.
        if req.has_recipe or req.task_kind == "recipe":
            return RoutingDecision(
                pool=ModelPool.LOCAL_ZERO_COST,
                model_hint="none",
                reason="deterministic recipe replay ($0)",
            )

        # 2. Fail closed on corrupted budget ledger for paid/cloud routing.
        if self.budget_ledger.corrupted:
            return RoutingDecision(
                pool=ModelPool.LOCAL_ZERO_COST,
                model_hint="none",
                reason=f"budget ledger corrupted ({self.budget_ledger.corrupted_reason}); halting paid calls",
                degraded=True,
            )

        # 3. Code / script automation goes to Codex CLI MCP.
        if req.task_kind == "code_automation":
            return RoutingDecision(
                pool=ModelPool.CODEX_MCP,
                model_hint=self.codex_model_hint,
                reason="code/script synthesis routed to Codex CLI subscription via MCP",
            )

        # 4. High-complexity orchestration or preferred non-realtime work -> Antigravity Ultra (Neon High).
        if req.task_kind == "complex_plan" or (
            self.prefer_antigravity_mcp and not req.realtime_preferred and req.complexity in {"medium", "high"}
        ):
            return RoutingDecision(
                pool=ModelPool.ANTIGRAVITY_MCP,
                model_hint=self.antigravity_model_hint,
                reason="abundant Antigravity Ultra quota (Neon High) preferred over API spend",
            )

        # 5. Vision / fast realtime step -> OpenAI $100 API guarded by BudgetLedger.
        allowed, degrade, budget_reason = self.budget_ledger.check(req.estimated_cost_usd, task_state=task_state)
        if not allowed:
            return RoutingDecision(
                pool=ModelPool.ANTIGRAVITY_MCP,
                model_hint=self.antigravity_model_hint,
                reason=f"OpenAI API blocked ({budget_reason}); degraded to Antigravity MCP",
                degraded=True,
            )

        if degrade:
            return RoutingDecision(
                pool=ModelPool.ANTIGRAVITY_MCP,
                model_hint=self.antigravity_model_hint,
                reason=f"budget soft/degrade threshold reached ({budget_reason}); shifting to Antigravity MCP",
                degraded=True,
            )

        if req.needs_vision and req.complexity == "high":
            return RoutingDecision(
                pool=ModelPool.OPENAI_API_STRONG,
                model_hint=self.openai_strong_model,
                reason="high-complexity visual recovery using OpenAI API pool",
            )

        return RoutingDecision(
            pool=ModelPool.OPENAI_API_FAST,
            model_hint=self.openai_fast_model,
            reason="low-latency step routed to fast OpenAI API tier",
        )


def probe_openai_models(api_key: str, *, timeout: float = 15.0) -> dict[str, Any]:
    """Opt-in read-only probe of OpenAI /v1/models (pins official base_url; never reads .env)."""
    if not api_key or not api_key.strip():
        return {"ok": False, "error": "explicit api_key required (never reads .env automatically)", "models": []}
    try:
        from openai import OpenAI

        client = OpenAI(api_key=api_key.strip(), base_url="https://api.openai.com/v1", timeout=timeout)
        resp = client.models.list()
        model_ids = sorted(m.id for m in resp.data)
        return {"ok": True, "count": len(model_ids), "models": model_ids}
    except Exception as exc:
        return {"ok": False, "error": sanitize_text(str(exc)), "models": []}
