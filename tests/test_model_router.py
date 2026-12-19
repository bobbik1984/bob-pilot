"""Unit tests for the multi-pool SmartModelRouter."""

from __future__ import annotations

import unittest

from bob_pilot.router.model_router import ModelPool, RoutingRequest, SmartModelRouter, probe_openai_models
from bob_pilot.security.policy import BudgetLedger


class ModelRouterTests(unittest.TestCase):
    def test_recipe_routes_zero_cost(self) -> None:
        router = SmartModelRouter(BudgetLedger())
        d = router.route(RoutingRequest(task_kind="dom_step", has_recipe=True))
        self.assertEqual(d.pool, ModelPool.LOCAL_ZERO_COST)

    def test_complex_plan_prefers_antigravity_neon_high(self) -> None:
        router = SmartModelRouter(BudgetLedger())
        d = router.route(RoutingRequest(task_kind="complex_plan", complexity="high"))
        self.assertEqual(d.pool, ModelPool.ANTIGRAVITY_MCP)
        self.assertEqual(d.model_hint, "gemini-4-neon-high")

    def test_code_automation_routes_codex_mcp(self) -> None:
        router = SmartModelRouter(BudgetLedger())
        d = router.route(RoutingRequest(task_kind="code_automation"))
        self.assertEqual(d.pool, ModelPool.CODEX_MCP)

    def test_low_latency_vision_uses_openai_fast_and_degrades_on_budget(self) -> None:
        ledger = BudgetLedger(daily_soft_usd=2.0, monthly_degrade_usd=80.0, monthly_hard_stop_usd=95.0)
        router = SmartModelRouter(ledger)
        d1 = router.route(RoutingRequest(task_kind="vision_step", complexity="low", needs_vision=True, realtime_preferred=True))
        self.assertEqual(d1.pool, ModelPool.OPENAI_API_FAST)
        self.assertEqual(d1.model_hint, "gpt-6.2-sol")
        self.assertFalse(d1.degraded)

        d_strong = router.route(RoutingRequest(task_kind="vision_step", complexity="high", needs_vision=True, realtime_preferred=True))
        self.assertEqual(d_strong.pool, ModelPool.OPENAI_API_STRONG)
        self.assertEqual(d_strong.model_hint, "gpt-6.3-astra")

        ledger.record_spend(85.0)
        d2 = router.route(RoutingRequest(task_kind="vision_step", complexity="low", needs_vision=True, realtime_preferred=True))
        self.assertEqual(d2.pool, ModelPool.ANTIGRAVITY_MCP)
        self.assertTrue(d2.degraded)

    def test_probe_openai_requires_explicit_key(self) -> None:
        res = probe_openai_models("")
        self.assertFalse(res["ok"])


if __name__ == "__main__":
    unittest.main()
