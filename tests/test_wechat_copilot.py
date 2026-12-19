"""AST invariant and guardrail tests for the zero-UIA WeChat read-only copilot."""

from __future__ import annotations

import ast
import unittest
from pathlib import Path

from bob_pilot.perception.wechat_copilot import (
    PRIVACY_CLIPBOARD_FORMATS,
    crop_png_bytes,
    save_crop_safely,
    stage_draft_to_clipboard,
)

_MODULE_PATH = Path(__file__).resolve().parents[1] / "src" / "bob_pilot" / "perception" / "wechat_copilot.py"

_FORBIDDEN_IMPORTS = {"uiautomation", "pywinauto", "pynput", "pyautogui", "keyboard", "mouse"}
_FORBIDDEN_SYMBOLS = {"SendInput", "keybd_event", "mouse_event", "PostMessage", "SendMessage"}


class WeChatCopilotInvariantTests(unittest.TestCase):
    def test_no_forbidden_imports_or_input_injection(self) -> None:
        source = _MODULE_PATH.read_text(encoding="utf-8")
        tree = ast.parse(source)

        imported: set[str] = set()
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                for alias in node.names:
                    imported.add(alias.name.split(".")[0])
            elif isinstance(node, ast.ImportFrom) and node.module:
                imported.add(node.module.split(".")[0])
            elif isinstance(node, ast.Attribute) and node.attr in _FORBIDDEN_SYMBOLS:
                self.fail(f"Forbidden Win32 injection symbol referenced: {node.attr}")
            elif isinstance(node, ast.Name) and node.id in _FORBIDDEN_SYMBOLS:
                self.fail(f"Forbidden Win32 injection symbol referenced: {node.id}")

        overlap = imported & _FORBIDDEN_IMPORTS
        self.assertFalse(overlap, f"Forbidden automation imports found: {overlap}")

    def test_stage_draft_sets_all_privacy_clipboard_flags(self) -> None:
        captured: dict[str, object] = {}

        def _fake_writer(text: str) -> tuple[str, ...]:
            captured["text"] = text
            return PRIVACY_CLIPBOARD_FORMATS

        res = stage_draft_to_clipboard("收到，我稍后核对一下。", writer=_fake_writer)
        self.assertTrue(res.ok)
        self.assertEqual(captured["text"], "收到，我稍后核对一下。")
        self.assertEqual(res.privacy_flags_set, PRIVACY_CLIPBOARD_FORMATS)
        self.assertIn("Ctrl+V", res.user_action_required)

    def test_stage_draft_rejects_empty_text(self) -> None:
        res = stage_draft_to_clipboard("", writer=lambda _: PRIVACY_CLIPBOARD_FORMATS)
        self.assertFalse(res.ok)

    def test_crop_and_save_safely_blocks_traversal(self) -> None:
        import io
        import tempfile
        from PIL import Image

        img = Image.new("RGB", (160, 120), color=(40, 80, 120))
        buf = io.BytesIO()
        img.save(buf, format="PNG")
        cropped = crop_png_bytes(buf.getvalue(), 10, 20, 60, 50)
        parsed = Image.open(io.BytesIO(cropped))
        self.assertEqual(parsed.size, (60, 50))

        with tempfile.TemporaryDirectory() as td:
            out = save_crop_safely(cropped, Path(td) / "exports", "chat_img.png")
            self.assertTrue(out.exists())
            with self.assertRaises(ValueError):
                save_crop_safely(cropped, Path(td) / "exports", "../escape.png")


if __name__ == "__main__":
    unittest.main()
