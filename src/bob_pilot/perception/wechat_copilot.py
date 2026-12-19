"""Zero-UIA out-of-process WeChat read-only copilot and privacy-flagged clipboard stager.

Hard invariants (BP-D-005):
- NO UIA / Accessibility tree traversal (`uiautomation`, `pywinauto`, etc. are strictly prohibited).
- NO hooks, DLL injection, memory reading, or local database reading.
- NO background polling loop and NO automated message sending or keystroke simulation.
- Screenshots stay strictly in memory by default (never written to disk automatically).
- Draft replies are staged to the Windows clipboard with history & cloud-sync exclusion flags.
"""

from __future__ import annotations

import ctypes
import io
import struct
import sys
from collections.abc import Callable
from dataclasses import dataclass

PRIVACY_CLIPBOARD_FORMATS: tuple[str, ...] = (
    "ExcludeClipboardContentFromMonitorProcessing",
    "CanIncludeInClipboardHistory",
    "CanUploadClipboardDataToCloud",
)


@dataclass(frozen=True)
class WindowRect:
    hwnd: int
    title: str
    left: int
    top: int
    right: int
    bottom: int

    @property
    def width(self) -> int:
        return max(0, self.right - self.left)

    @property
    def height(self) -> int:
        return max(0, self.bottom - self.top)

    @property
    def bbox(self) -> tuple[int, int, int, int]:
        return (self.left, self.top, self.right, self.bottom)


@dataclass(frozen=True)
class CaptureResult:
    ok: bool
    message: str
    window_title: str = ""
    width: int = 0
    height: int = 0
    png_bytes: bytes = b""
    saved_to_disk: bool = False


@dataclass(frozen=True)
class ClipboardStageResult:
    ok: bool
    message: str
    char_count: int = 0
    privacy_flags_set: tuple[str, ...] = ()
    user_action_required: str = "请切换至目标聊天输入框，手动按 Ctrl+V 粘贴并自行确认后按 Enter 发送。"


def find_visible_window_rect(
    title_substrings: tuple[str, ...] = ("微信", "WeChat"),
) -> WindowRect | None:
    """Locate a visible top-level window purely by Win32 title & rectangle (zero UIA)."""
    if sys.platform != "win32":
        return None

    user32 = ctypes.windll.user32
    found: list[WindowRect] = []
    targets = tuple(t.lower() for t in title_substrings if t)

    enum_proc_type = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)

    class _RECT(ctypes.Structure):
        _fields_ = [
            ("left", ctypes.c_long),
            ("top", ctypes.c_long),
            ("right", ctypes.c_long),
            ("bottom", ctypes.c_long),
        ]

    def _callback(hwnd: int, _lparam: int) -> bool:
        if not user32.IsWindowVisible(hwnd):
            return True
        length = user32.GetWindowTextLengthW(hwnd)
        if length <= 0:
            return True
        buf = ctypes.create_unicode_buffer(length + 1)
        user32.GetWindowTextW(hwnd, buf, length + 1)
        title = buf.value.strip()
        if not title:
            return True
        if any(t in title.lower() for t in targets):
            rect = _RECT()
            if user32.GetWindowRect(hwnd, ctypes.byref(rect)):
                wr = WindowRect(
                    hwnd=int(hwnd),
                    title=title,
                    left=int(rect.left),
                    top=int(rect.top),
                    right=int(rect.right),
                    bottom=int(rect.bottom),
                )
                if wr.width >= 100 and wr.height >= 100:
                    found.append(wr)
                    return False
        return True

    user32.EnumWindows(enum_proc_type(_callback), 0)
    return found[0] if found else None


def capture_window_in_memory(rect: WindowRect) -> CaptureResult:
    """Capture a visible window bounding box directly to in-memory PNG bytes."""
    if rect.width <= 0 or rect.height <= 0:
        return CaptureResult(ok=False, message="Invalid window rectangle", window_title=rect.title)

    from PIL import ImageGrab

    img = ImageGrab.grab(bbox=rect.bbox, all_screens=True)
    buf = io.BytesIO()
    img.save(buf, format="PNG")
    data = buf.getvalue()
    return CaptureResult(
        ok=True,
        message="captured_in_memory",
        window_title=rect.title,
        width=rect.width,
        height=rect.height,
        png_bytes=data,
        saved_to_disk=False,
    )


def _win32_clipboard_writer(text: str) -> tuple[str, ...]:
    """Write privacy exclusion formats BEFORE plaintext; clear clipboard on any error."""
    import win32clipboard
    import win32con

    dword_zero = struct.pack("<I", 0)
    # Register all custom formats before touching the clipboard contents.
    format_ids = [
        (fmt_name, win32clipboard.RegisterClipboardFormat(fmt_name))
        for fmt_name in PRIVACY_CLIPBOARD_FORMATS
    ]

    applied_flags: list[str] = []
    win32clipboard.OpenClipboard()
    try:
        win32clipboard.EmptyClipboard()
        try:
            for fmt_name, fmt_id in format_ids:
                win32clipboard.SetClipboardData(fmt_id, dword_zero)
                applied_flags.append(fmt_name)
            win32clipboard.SetClipboardData(win32con.CF_UNICODETEXT, text)
        except Exception:
            # Never leave partially protected plaintext in the clipboard.
            win32clipboard.EmptyClipboard()
            raise
    finally:
        win32clipboard.CloseClipboard()
    return tuple(applied_flags)


def stage_draft_to_clipboard(
    text: str,
    *,
    writer: Callable[[str], tuple[str, ...]] = _win32_clipboard_writer,
) -> ClipboardStageResult:
    """Stage a draft reply into the clipboard with history/cloud-sync excluded."""
    if not text:
        return ClipboardStageResult(ok=False, message="Draft text is empty", char_count=0)
    if sys.platform != "win32" and writer is _win32_clipboard_writer:
        return ClipboardStageResult(ok=False, message="Windows clipboard only", char_count=len(text))

    applied = writer(text)
    return ClipboardStageResult(
        ok=True,
        message="draft_staged_to_clipboard",
        char_count=len(text),
        privacy_flags_set=applied,
    )
