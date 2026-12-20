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

    def test_tool_calling_loop_preserves_gemini_thought_signature(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="gemini", model="gemini-4-hydrogen", api_key="AIzaFake123456")
            sig_payload = {"google": {"thought_signature": "SIG_GEMINI_4"}}
            fake = _FakeBrain(
                [
                    {
                        "ok": True,
                        "content": "",
                        "tool_calls": [
                            {
                                "id": "c1",
                                "name": "budget_status",
                                "arguments": "{}",
                                "extra_content": sig_payload,
                            }
                        ],
                    },
                    {
                        "ok": True,
                        "content": "完成。",
                        "tool_calls": [],
                        "provider": "gemini",
                        "model": "gemini-4-hydrogen",
                    },
                ]
            )
            loop = StandaloneAgentLoop(svc, store, brain_client=fake)
            res = loop.run("查预算")
            self.assertTrue(res["ok"])
            assistant_msgs = [m for m in fake.calls[1]["messages"] if m.get("role") == "assistant"]
            self.assertEqual(assistant_msgs[0]["tool_calls"][0]["extra_content"], sig_payload)

            # Also verify verbatim `assistant_message` passthrough when provided.
            raw_assistant = {
                "role": "assistant",
                "tool_calls": [
                    {
                        "id": "c2",
                        "type": "function",
                        "function": {"name": "budget_status", "arguments": "{}"},
                        "extra_content": {"google": {"thought_signature": "SIG_VERBATIM"}},
                    }
                ],
            }
            fake2 = _FakeBrain(
                [
                    {
                        "ok": True,
                        "content": "",
                        "tool_calls": [{"id": "c2", "name": "budget_status", "arguments": "{}"}],
                        "assistant_message": raw_assistant,
                    },
                    {"ok": True, "content": "完成。", "tool_calls": []},
                ]
            )
            res2 = StandaloneAgentLoop(svc, store, brain_client=fake2).run("再查一次")
            self.assertTrue(res2["ok"])
            assistant_msgs2 = [m for m in fake2.calls[1]["messages"] if m.get("role") == "assistant"]
            self.assertEqual(assistant_msgs2[0], raw_assistant)

    def test_wechat_capture_tool_attaches_screenshot_to_next_turn(self) -> None:
        from unittest.mock import patch

        from bob_pilot.perception.wechat_copilot import CaptureResult

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="gemini", model="gemini-4-hydrogen", api_key="AIzaFake123456")

            def _fake_capture(**_kwargs):
                svc._last_wechat_capture = CaptureResult(
                    ok=True,
                    message="captured_in_memory",
                    window_title="微信",
                    width=200,
                    height=100,
                    png_bytes=b"\x89PNG-wechat",
                )
                return {"ok": True, "width": 200, "height": 100, "bytes": 11, "saved_to_disk": False, "ocr_text": "你好"}

            fake = _FakeBrain(
                [
                    {
                        "ok": True,
                        "content": "",
                        "tool_calls": [{"id": "wc1", "name": "wechat_capture_readonly", "arguments": "{}"}],
                    },
                    {
                        "ok": True,
                        "content": "最后一句话是你好，图片已看到。",
                        "tool_calls": [],
                    },
                ]
            )
            loop = StandaloneAgentLoop(svc, store, brain_client=fake)
            with patch.object(svc, "wechat_capture_readonly", side_effect=_fake_capture):
                res = loop.run("看看我微信里当前对话")
            self.assertTrue(res["ok"])
            self.assertFalse(fake.calls[0]["has_image"])
            self.assertTrue(fake.calls[1]["has_image"])

    def test_format_tool_result_compacts_snapshot_without_truncating_late_links(self) -> None:
        from bob_pilot.runtime.agent_loop import _format_tool_result_for_llm

        elements = [
            {
                "som_id": i,
                "role": "link",
                "label": f"新闻标题 {i}" if i < 55 else "深度报道：偏后文章标题",
                "bbox": {"x": 100, "y": i * 40, "w": 500, "h": 28},
                "href": f"https://example.com/news/{i}?tracking=1234567890",
            }
            for i in range(1, 56)
        ]
        raw = {
            "ok": True,
            "status": "ok",
            "message": "scrolled",
            "data": {
                "scroll_y": 1800,
                "scroll_height": 3600,
                "snapshot": {
                    "url": "https://news.example.com/",
                    "title": "News",
                    "scroll_y": 1800,
                    "scroll_height": 3600,
                    "viewport_height": 800,
                    "elements": elements,
                    "text_summary": "新闻摘要",
                },
            },
        }
        formatted = _format_tool_result_for_llm("browser_act", raw)
        parsed = json.loads(formatted)
        self.assertIn("SCROLL: y=1800 / 3600", parsed["compact_text"])
        self.assertIn("[55] link: 深度报道：偏后文章标题", parsed["compact_text"])
        self.assertNotIn("tracking=1234567890", formatted)

    def test_unexpected_tool_exception_caught_and_progress_reported(self) -> None:
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="gemini", model="gemini-4-hydrogen", api_key="AIzaFake123456")
            progress_log: list[str] = []
            fake = _FakeBrain(
                [
                    {
                        "ok": True,
                        "content": "",
                        "tool_calls": [{"id": "t1", "name": "browser_snapshot", "arguments": "{}"}],
                    },
                    {
                        "ok": True,
                        "content": "遇到页面跳转错误，已安全处理。",
                        "tool_calls": [],
                    },
                ]
            )
            loop = StandaloneAgentLoop(svc, store, brain_client=fake)
            with patch.object(svc, "browser_snapshot", side_effect=RuntimeError("Execution context was destroyed")):
                res = loop.run("读取文章", on_progress=progress_log.append)

            self.assertTrue(res["ok"])
            self.assertEqual(res["tool_events"][0]["status"], "tool_error")
            tool_msg = next(m for m in fake.calls[1]["messages"] if m.get("role") == "tool")
            self.assertIn("Execution context was destroyed", tool_msg["content"])
            self.assertTrue(any("browser_snapshot" in p for p in progress_log))

    def test_p5_desktop_wechat_view_image_loop(self) -> None:
        from unittest.mock import patch

        from bob_pilot.executor.desktop_actuator import DesktopWindowInfo

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="gemini", model="gemini-4-hydrogen", api_key="AIzaFake123456")

            win_wechat = DesktopWindowInfo(
                hwnd=101, title="微信", process_name="Weixin.exe", pid=1234,
                left=0, top=0, right=1000, bottom=800, is_minimized=False, is_foreground=True,
            )

            def _fake_capture(**_kwargs):
                svc._last_desktop_capture = (win_wechat, b"\x89PNG-desktop")
                return {"ok": True, "hwnd": 101, "title": "微信", "width": 1000, "height": 800}

            fake = _FakeBrain(
                [
                    {"ok": True, "content": "", "tool_calls": [{"id": "d1", "name": "desktop_list_windows", "arguments": "{}"}]},
                    {"ok": True, "content": "", "tool_calls": [{"id": "d2", "name": "desktop_capture_window", "arguments": '{"hwnd": 101}'}]},
                    {"ok": True, "content": "", "tool_calls": [{"id": "d3", "name": "desktop_view_click", "arguments": '{"hwnd": 101, "x_norm": 650, "y_norm": 320}'}]},
                    {"ok": True, "content": "", "tool_calls": [{"id": "d4", "name": "desktop_capture_window", "arguments": "{}"}]},
                    {"ok": True, "content": "", "tool_calls": [{"id": "d5", "name": "desktop_press_escape", "arguments": "{}"}]},
                    {"ok": True, "content": "已查看微信大图并汇报数字。", "tool_calls": []},
                ]
            )
            loop = StandaloneAgentLoop(svc, store, brain_client=fake)
            with (
                patch.object(svc, "desktop_list_windows", return_value={"ok": True, "windows": [win_wechat.to_dict()]}),
                patch.object(svc, "desktop_capture_window", side_effect=_fake_capture),
                patch.object(svc, "desktop_view_click", return_value={"ok": True, "status": "ok"}),
                patch.object(svc, "desktop_press_escape", return_value={"ok": True, "status": "ok"}),
            ):
                res = loop.run("看看微信最新一句话并点开图片")

            self.assertTrue(res["ok"])
            self.assertEqual([ev["tool"] for ev in res["tool_events"]], [
                "desktop_list_windows",
                "desktop_capture_window",
                "desktop_view_click",
                "desktop_capture_window",
                "desktop_press_escape",
            ])
            # Image attached immediately after both desktop_capture_window calls.
            self.assertFalse(fake.calls[0]["has_image"])
            self.assertFalse(fake.calls[1]["has_image"])
            self.assertTrue(fake.calls[2]["has_image"])
            self.assertFalse(fake.calls[3]["has_image"])
            self.assertTrue(fake.calls[4]["has_image"])
            self.assertFalse(fake.calls[5]["has_image"])

    def test_universal_desktop_click_attaches_post_capture_and_prunes_old_images(self) -> None:
        from unittest.mock import patch

        from bob_pilot.runtime.agent_loop import _prune_old_screenshots

        msgs = [
            {"role": "user", "content": [{"type": "text", "text": "1"}, {"type": "image_url", "image_url": {"url": "a"}}]},
            {"role": "user", "content": [{"type": "text", "text": "2"}, {"type": "image_url", "image_url": {"url": "b"}}]},
            {"role": "user", "content": [{"type": "text", "text": "3"}, {"type": "image_url", "image_url": {"url": "c"}}]},
        ]
        _prune_old_screenshots(msgs, keep_last=2)
        self.assertEqual(msgs[0]["content"][1]["type"], "text")
        self.assertEqual(msgs[1]["content"][1]["type"], "image_url")
        self.assertEqual(msgs[2]["content"][1]["type"], "image_url")

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="gemini", model="gemini-4-helium", api_key="AIzaFake123456")

            def _fake_click(**_kw):
                svc._last_action_capture_png = b"\x89PNG-after-click"
                return {"ok": True, "status": "ok", "screen_changed": False, "diff_distance": 0}

            fake = _FakeBrain(
                [
                    {"ok": True, "content": "", "tool_calls": [{"id": "k1", "name": "desktop_click", "arguments": '{"x_norm": 500, "y_norm": 300}'}]},
                    {"ok": True, "content": "", "tool_calls": [{"id": "k2", "name": "desktop_click", "arguments": '{"x_norm": 500, "y_norm": 300}'}]},
                    {"ok": True, "content": "已换策略。", "tool_calls": []},
                ]
            )
            loop = StandaloneAgentLoop(svc, store, brain_client=fake)
            with patch.object(svc, "desktop_click", side_effect=_fake_click):
                res = loop.run("点击桌面壁纸")
            self.assertTrue(res["ok"])
            self.assertTrue(fake.calls[1]["has_image"])
            self.assertTrue(fake.calls[2]["has_image"])
            last_tool_msg = [m for m in fake.calls[2]["messages"] if m.get("role") == "tool"][-1]
            self.assertIn("loop_hint", last_tool_msg["content"])

    def test_cancel_event_aborts_cleanly(self) -> None:
        import threading

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="openai", api_key="sk-fake1234567890")
            ev = threading.Event()
            ev.set()
            res = StandaloneAgentLoop(svc, store).run("打开设置", cancel_event=ev)
            self.assertFalse(res["ok"])
            self.assertEqual(res["status"], "cancelled")

    def test_cancel_during_llm_call_returns_cancelled(self) -> None:
        import threading

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="openai", api_key="sk-fake1234567890")
            ev = threading.Event()

            class _CancellingBrain:
                def chat_with_tools(self, messages, tools=None, *, image_png_bytes=None):
                    ev.set()
                    return {"ok": True, "content": "stale reply", "tool_calls": []}

            res = StandaloneAgentLoop(svc, store, brain_client=_CancellingBrain()).run("测试中断", cancel_event=ev)
            self.assertFalse(res["ok"])
            self.assertEqual(res["status"], "cancelled")

    def test_tool_error_with_empty_reply_never_reports_success(self) -> None:
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="openai", api_key="sk-fake1234567890")
            fake = _FakeBrain(
                [
                    {"ok": True, "content": "", "tool_calls": [{"id": "e1", "name": "browser_snapshot", "arguments": "{}"}]},
                    {"ok": True, "content": "", "tool_calls": []},
                ]
            )
            with patch.object(svc, "browser_snapshot", side_effect=RuntimeError("boom")):
                res = StandaloneAgentLoop(svc, store, brain_client=fake).run("读取网页")
            self.assertFalse(res["ok"])
            self.assertEqual(res["status"], "incomplete_after_tool_error")
            self.assertNotIn("已完成。", res["reply"])

    def test_single_mutating_tool_per_turn_skips_second_write(self) -> None:
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="openai", api_key="sk-fake1234567890")
            fake = _FakeBrain(
                [
                    {
                        "ok": True,
                        "content": "",
                        "tool_calls": [
                            {"id": "c1", "name": "desktop_click", "arguments": '{"x_norm": 100, "y_norm": 100}'},
                            {"id": "c2", "name": "desktop_click", "arguments": '{"x_norm": 200, "y_norm": 200}'},
                        ],
                    },
                    {"ok": True, "content": "已按单步重新观察。", "tool_calls": []},
                ]
            )
            calls: list[tuple] = []

            def _fake_click(**kw):
                calls.append((kw["x_norm"], kw["y_norm"]))
                return {"ok": True, "status": "ok", "screen_changed": True, "roi_changed": True}

            with patch.object(svc, "desktop_click", side_effect=_fake_click):
                res = StandaloneAgentLoop(svc, store, brain_client=fake).run("连续点击")
            self.assertTrue(res["ok"])
            self.assertEqual(len(calls), 1)
            self.assertEqual(res["tool_events"][1]["status"], "skipped_for_reobserve")

    def test_three_unchanged_clicks_hard_halt(self) -> None:
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="openai", api_key="sk-fake1234567890")
            fake = _FakeBrain(
                [
                    {"ok": True, "content": "", "tool_calls": [{"id": "k1", "name": "desktop_click", "arguments": '{"x_norm": 500, "y_norm": 300}'}]},
                    {"ok": True, "content": "", "tool_calls": [{"id": "k2", "name": "desktop_click", "arguments": '{"x_norm": 500, "y_norm": 300}'}]},
                    {"ok": True, "content": "", "tool_calls": [{"id": "k3", "name": "desktop_click", "arguments": '{"x_norm": 500, "y_norm": 300}'}]},
                ]
            )
            with patch.object(
                svc,
                "desktop_click",
                return_value={"ok": True, "status": "ok", "screen_changed": False, "roi_changed": False},
            ):
                res = StandaloneAgentLoop(svc, store, brain_client=fake).run("点不动")
            self.assertFalse(res["ok"])
            self.assertEqual(res["status"], "loop_halted")

    def test_dynamic_tutor_system_prompt(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            svc.set_modes(control_mode="tutor")
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="openai", api_key="sk-fake1234567890")
            fake = _FakeBrain([{"ok": True, "content": "已标注。", "tool_calls": []}])
            res = StandaloneAgentLoop(svc, store, brain_client=fake).run("教我点哪里")
            self.assertTrue(res["ok"])
            sys_msg = fake.calls[0]["messages"][0]["content"]
            self.assertIn("control_mode=tutor", sys_msg)
            self.assertIn("desktop_click", sys_msg)

    def test_eco_mode_prunes_tool_schemas_for_web_task(self) -> None:
        class _ToolCaptureBrain:
            def __init__(self) -> None:
                self.seen_tools: list[str] = []

            def chat_with_tools(self, messages, tools=None, *, image_png_bytes=None):
                self.seen_tools = [t["function"]["name"] for t in (tools or [])]
                return {"ok": True, "content": "已读取网页。", "tool_calls": []}

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            svc.set_modes(resource_mode="eco")
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="openai", api_key="sk-fake1234567890")
            brain = _ToolCaptureBrain()
            res = StandaloneAgentLoop(svc, store, brain_client=brain).run("打开 https://example.com 查新闻")
            self.assertTrue(res["ok"])
            self.assertEqual(res["resource_tier"], "eco")
            self.assertLessEqual(len(brain.seen_tools), 6)
            self.assertIn("browser_open", brain.seen_tools)
            self.assertIn("recipe_replay", brain.seen_tools)

    def test_standalone_recipe_tools_dispatched(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="openai", api_key="sk-fake1234567890")
            fake = _FakeBrain(
                [
                    {"ok": True, "content": "", "tool_calls": [{"id": "r1", "name": "recipe_list", "arguments": "{}"}]},
                    {"ok": True, "content": "当前无已保存配方。", "tool_calls": []},
                ]
            )
            res = StandaloneAgentLoop(svc, store, brain_client=fake).run("查看已保存的配方")
            self.assertTrue(res["ok"])
            self.assertEqual(res["tool_events"][0]["tool"], "recipe_list")
            self.assertTrue(res["tool_events"][0]["ok"])

    def test_multi_turn_history_handoff_and_clear(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="openai", api_key="sk-fake1234567890")
            fake = _FakeBrain(
                [
                    {"ok": True, "content": "第一条已读：版本 A", "tool_calls": []},
                    {"ok": True, "content": "好的，改看第二条。", "tool_calls": []},
                    {"ok": True, "content": "全新对话。", "tool_calls": []},
                ]
            )
            loop = StandaloneAgentLoop(svc, store, brain_client=fake)
            r1 = loop.run("读第一条")
            self.assertTrue(r1["ok"])
            r2 = loop.run("改看第二条")
            self.assertTrue(r2["ok"])
            turn2_contents = [str(m.get("content", "")) for m in fake.calls[1]["messages"]]
            self.assertTrue(any("第一条已读" in c for c in turn2_contents))
            self.assertFalse(any(isinstance(m.get("content"), list) for m in fake.calls[1]["messages"]))

            loop.clear_history()
            r3 = loop.run("新任务")
            self.assertTrue(r3["ok"])
            turn3_contents = [str(m.get("content", "")) for m in fake.calls[2]["messages"]]
            self.assertFalse(any("第一条已读" in c for c in turn3_contents))

    def test_hitl_pause_and_continue_after_hitl(self) -> None:
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as td:
            svc = BobPilotMcpService(state_root=Path(td))
            store = BrainConfigStore(Path(td) / "brain.json")
            store.update_config(provider="openai", api_key="sk-fake1234567890")
            fake = _FakeBrain(
                [
                    {"ok": True, "content": "", "tool_calls": [{"id": "h1", "name": "browser_act", "arguments": '{"action":"click_som","som_id":3}'}]},
                    {"ok": True, "content": "已核对并完成剩余步骤。", "tool_calls": []},
                ]
            )
            loop = StandaloneAgentLoop(svc, store, brain_client=fake)
            with patch.object(
                svc,
                "browser_act",
                return_value={"ok": False, "status": "requires_human_confirm", "message": "请确认提交"},
            ):
                r_pause = loop.run("提交审批表单")
            self.assertFalse(r_pause["ok"])
            self.assertEqual(r_pause["status"], "requires_human_confirm")
            pending = loop.get_pending_hitl_task()
            self.assertIsNotNone(pending)
            self.assertEqual(pending["user_message"], "提交审批表单")

            r_cont = loop.continue_after_hitl()
            self.assertTrue(r_cont["ok"])
            self.assertIsNone(loop.get_pending_hitl_task())
            cont_prompt = fake.calls[1]["messages"][-1]["content"]
            self.assertIn("提交审批表单", cont_prompt)
            self.assertIn("绝不要重复执行", cont_prompt)


if __name__ == "__main__":
    unittest.main()
