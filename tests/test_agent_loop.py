"""Unit tests for StandaloneAgentLoop with fake Brain client ($0 spend)."""

from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

from bob_pilot.mcp_server.server import BobPilotMcpService
from bob_pilot.router.brain_store import BrainConfigStore
from bob_pilot.runtime.agent_loop import StandaloneAgentLoop


class _FakeBrain:
    def __init__(self, responses: list[dict]) -> None:
        self._responses = list(responses)
        self.calls: list[dict] = []

    def chat_with_tools(self, messages, tools=None, *, image_png_bytes=None):
        self.calls.append({"messages": messages, "has_image": image_png_bytes is not None})
        return self._responses.pop(0)


class AgentLoopTests(unittest.TestCase):
    def test_no_key_returns_friendly_prompt(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            loop = StandaloneAgentLoop(svc, store)
            res = loop.run("看看我的预算")
            self.assertFalse(res["ok"])
            self.assertEqual(res["status"], "brain_not_configured")

    def test_tool_calling_loop_attaches_image_only_once(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="openai", api_key="sk-fake1234567890")
            fake = _FakeBrain(
                [
                    {
                        "ok": True,
                        "content": "",
                        "tool_calls": [{"id": "c1", "name": "budget_status", "arguments": "{}"}],
                    },
                    {
                        "ok": True,
                        "content": "当前本月花费为 $0.00。",
                        "tool_calls": [],
                        "provider": "openai",
                        "model": "gpt-6.2-sol",
                    },
                ]
            )
            loop = StandaloneAgentLoop(svc, store, brain_client=fake)
            res = loop.run("查预算并看图", image_png_bytes=b"\x89PNG-fake")
            self.assertTrue(res["ok"])
            self.assertIn("$0.00", res["reply"])
            self.assertTrue(fake.calls[0]["has_image"])
            self.assertFalse(fake.calls[1]["has_image"])

    def test_kill_switch_stops_loop(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="openai", api_key="sk-fake1234567890")
            svc.kill_switch.trigger("test_abort")
            loop = StandaloneAgentLoop(svc, store)
            res = loop.run("do something")
            self.assertFalse(res["ok"])
            self.assertEqual(res["status"], "emergency_stopped")

    def test_tool_calling_loop_preserves_reasoning_content(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="deepseek", api_key="sk-ds-fake123456")
            fake = _FakeBrain(
                [
                    {
                        "ok": True,
                        "content": "",
                        "reasoning_content": "先检查预算状态。",
                        "tool_calls": [{"id": "c1", "name": "budget_status", "arguments": "{}"}],
                    },
                    {
                        "ok": True,
                        "content": "已查完预算。",
                        "tool_calls": [],
                        "provider": "deepseek",
                        "model": "deepseek-flash",
                    },
                ]
            )
            loop = StandaloneAgentLoop(svc, store, brain_client=fake)
            res = loop.run("查预算")
            self.assertTrue(res["ok"])
            second_turn_msgs = fake.calls[1]["messages"]
            assistant_msgs = [m for m in second_turn_msgs if m.get("role") == "assistant"]
            self.assertEqual(assistant_msgs[0].get("reasoning_content"), "先检查预算状态。")


if __name__ == "__main__":
    unittest.main()
