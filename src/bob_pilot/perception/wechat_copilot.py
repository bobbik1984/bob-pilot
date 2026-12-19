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
import re
import struct
import sys
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

_SAFE_CROP_FILENAME_RE = re.compile(r"^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,64}\.png$")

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
    pid: int = 0
    process_name: str = ""

    @property
    def width(self) -> int:
        return max(0, self.right - self.left)

    @property
    def height(self) -> int:
        return max(0, self.bottom - self.top)

    @property
    def bbox(self) -> tuple[int, int, int, int]:
        return (self.left, self.top, self.right, self.bottom)


ALLOWED_WECHAT_PROCESSES: tuple[str, ...] = ("wechat.exe", "weixin.exe")


def _query_window_pid_and_process(hwnd: int) -> tuple[int, str]:
    """Read-only Win32 PID & process basename lookup with 64-bit HANDLE safety (zero UIA)."""
    if sys.platform != "win32" or not hwnd:
        return 0, ""
    from ctypes import wintypes

    user32 = ctypes.WinDLL("user32", use_last_error=True)
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
    user32.GetWindowThreadProcessId.restype = wintypes.DWORD
    kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel32.OpenProcess.restype = wintypes.HANDLE
    kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
    kernel32.CloseHandle.restype = wintypes.BOOL
    kernel32.QueryFullProcessImageNameW.argtypes = [
        wintypes.HANDLE,
        wintypes.DWORD,
        wintypes.LPWSTR,
        ctypes.POINTER(wintypes.DWORD),
    ]
    kernel32.QueryFullProcessImageNameW.restype = wintypes.BOOL

    pid = wintypes.DWORD(0)
    user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    pid_val = int(pid.value)
    if pid_val <= 0:
        return 0, ""
    proc_name = ""
    handle = kernel32.OpenProcess(0x1000, False, pid_val)  # PROCESS_QUERY_LIMITED_INFORMATION
    if handle:
        try:
            buf_len = wintypes.DWORD(512)
            buf = ctypes.create_unicode_buffer(buf_len.value)
            if kernel32.QueryFullProcessImageNameW(handle, 0, buf, ctypes.byref(buf_len)):
                proc_name = buf.value.rsplit("\\", 1)[-1]
        finally:
            kernel32.CloseHandle(handle)
    return pid_val, proc_name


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
                pid_val, proc_name = _query_window_pid_and_process(int(hwnd))
                wr = WindowRect(
                    hwnd=int(hwnd),
                    title=title,
                    left=int(rect.left),
                    top=int(rect.top),
                    right=int(rect.right),
                    bottom=int(rect.bottom),
                    pid=pid_val,
                    process_name=proc_name,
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
    format_ids: list[tuple[str, int]] = []
    for fmt_name in PRIVACY_CLIPBOARD_FORMATS:
        fmt_id = int(win32clipboard.RegisterClipboardFormat(fmt_name))
        if fmt_id <= 0:
            raise RuntimeError(f"RegisterClipboardFormat failed for {fmt_name}")
        format_ids.append((fmt_name, fmt_id))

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


def crop_png_bytes(png_bytes: bytes, x: int, y: int, w: int, h: int) -> bytes:
    """Crop a rectangular region from an in-memory PNG screenshot (zero clicks on WeChat)."""
    if not png_bytes:
        raise ValueError("Source PNG bytes are empty")
    from PIL import Image

    img = Image.open(io.BytesIO(png_bytes)).convert("RGB")
    x0, y0 = int(x), int(y)
    cw, ch = int(w), int(h)
    if cw <= 0 or ch <= 0:
        raise ValueError("Crop width and height must be positive")
    if x0 < 0 or y0 < 0 or x0 >= img.width or y0 >= img.height:
        raise ValueError("Crop origin is outside image bounds")
    x1 = min(img.width, x0 + cw)
    y1 = min(img.height, y0 + ch)
    cropped = img.crop((x0, y0, x1, y1))
    out = io.BytesIO()
    cropped.save(out, format="PNG")
    return out.getvalue()


_WINDOWS_RESERVED_STEMS = frozenset(
    {"con", "prn", "aux", "nul", *(f"com{i}" for i in range(1, 10)), *(f"lpt{i}" for i in range(1, 10))}
)


def save_crop_safely(png_bytes: bytes, exports_dir: Path, filename: str = "wechat_crop.png") -> Path:
    """Save cropped PNG bytes strictly inside `exports_dir` without overwriting existing files."""
    clean_name = str(filename).strip()
    if ".." in clean_name or "/" in clean_name or "\\" in clean_name or not _SAFE_CROP_FILENAME_RE.match(clean_name):
        raise ValueError(f"Invalid export filename: {filename!r}")
    stem = clean_name.rsplit(".", 1)[0].lower()
    if stem in _WINDOWS_RESERVED_STEMS:
        raise ValueError(f"Reserved Windows filename rejected: {filename!r}")
    root = Path(exports_dir).resolve()
    root.mkdir(parents=True, exist_ok=True)
    target = (root / clean_name).resolve()
    if target.parent != root:
        raise ValueError("Export path escaped allowed exports directory")
    # Exclusive create prevents silent overwrites bypassing red-tier overwrite_file gate.
    with target.open("xb") as f:
        f.write(png_bytes)
    return target
