"""Pure Win32 desktop semantic window discovery, focus, and Skydive-style human-paced actuator.

Design invariants (BP-D-007 / BP-D-009):
- Zero UIA / Accessibility tree traversal, zero DLL injection, zero memory/DB reading.
- Per-Monitor-V2 DPI awareness + DWMWA_EXTENDED_FRAME_BOUNDS so capture and SendInput share exact visible pixels.
- Smooth quadratic Bezier cursor glide with subtle ease-out pacing + pure-Win32 non-activating click-through halo & Tutor overlays.
- Strict focus lock before every move/click/type/hotkey + instant abort on human mouse movement or Esc key.
"""

from __future__ import annotations

import ctypes
import math
import sys
import threading
import time
from collections.abc import Callable
from dataclasses import dataclass
from typing import Any

from bob_pilot.host.safety import EmergencyStopError, ForegroundWindowInfo, KillSwitch, default_foreground_probe
from bob_pilot.perception.wechat_copilot import _query_window_pid_and_process
from bob_pilot.security.policy import ActionGate

# Win32 constants
_SW_RESTORE = 9
_VK_ESCAPE = 0x1B
_VK_RETURN = 0x0D
_INPUT_MOUSE = 0
_INPUT_KEYBOARD = 1
_MOUSEEVENTF_MOVE = 0x0001
_MOUSEEVENTF_LEFTDOWN = 0x0002
_MOUSEEVENTF_LEFTUP = 0x0004
_MOUSEEVENTF_RIGHTDOWN = 0x0008
_MOUSEEVENTF_RIGHTUP = 0x0010
_MOUSEEVENTF_MIDDLEDOWN = 0x0020
_MOUSEEVENTF_MIDDLEUP = 0x0040
_MOUSEEVENTF_WHEEL = 0x0800
_MOUSEEVENTF_VIRTUALDESK = 0x4000
_MOUSEEVENTF_ABSOLUTE = 0x8000
_KEYEVENTF_KEYUP = 0x0002
_KEYEVENTF_UNICODE = 0x0004
_SM_XVIRTUALSCREEN = 76
_SM_YVIRTUALSCREEN = 77
_SM_CXVIRTUALSCREEN = 78
_SM_CYVIRTUALSCREEN = 79
_DWMWA_EXTENDED_FRAME_BOUNDS = 9
_GA_ROOT = 2
_MAX_TYPE_CHARS = 500

_VK_MAP: dict[str, int] = {
    "ctrl": 0x11,
    "control": 0x11,
    "alt": 0x12,
    "menu": 0x12,
    "shift": 0x10,
    "win": 0x5B,
    "lwin": 0x5B,
    "super": 0x5B,
    "meta": 0x5B,
    "enter": 0x0D,
    "return": 0x0D,
    "tab": 0x09,
    "esc": 0x1B,
    "escape": 0x1B,
    "backspace": 0x08,
    "delete": 0x2E,
    "del": 0x2E,
    "space": 0x20,
    "up": 0x26,
    "down": 0x28,
    "left": 0x25,
    "right": 0x27,
    "home": 0x24,
    "end": 0x23,
    "pageup": 0x21,
    "pgup": 0x21,
    "pagedown": 0x22,
    "pgdn": 0x22,
}
for _i in range(1, 13):
    _VK_MAP[f"f{_i}"] = 0x6F + _i
for _ch in "abcdefghijklmnopqrstuvwxyz":
    _VK_MAP[_ch] = ord(_ch.upper())
for _d in "0123456789":
    _VK_MAP[_d] = ord(_d)

_KEY_ALIASES: dict[str, str] = {
    "control": "ctrl",
    "menu": "alt",
    "lwin": "win",
    "super": "win",
    "meta": "win",
    "return": "enter",
    "escape": "esc",
    "del": "delete",
    "pgup": "pageup",
    "pgdn": "pagedown",
}

_BLOCKED_HOTKEYS: frozenset[frozenset[str]] = frozenset({
    frozenset({"ctrl", "alt", "delete"}),
    frozenset({"win", "r"}),
    frozenset({"win", "x"}),
    frozenset({"ctrl", "shift", "esc"}),
    frozenset({"alt", "f4"}),
    frozenset({"shift", "delete"}),
})

_HUMAN_TAKEOVER_PX = 45.0
_DPI_INIT_LOCK = threading.Lock()
_DPI_INITIALIZED = False


def ensure_dpi_aware() -> bool:
    """Enable Per-Monitor-V2 DPI awareness so all Win32 coords use physical pixels."""
    global _DPI_INITIALIZED
    if sys.platform != "win32":
        return False
    with _DPI_INIT_LOCK:
        if _DPI_INITIALIZED:
            return True
        user32 = ctypes.windll.user32
        try:
            # DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = (DPI_AWARENESS_CONTEXT)-4
            user32.SetProcessDpiAwarenessContext.argtypes = [ctypes.c_void_p]
            user32.SetProcessDpiAwarenessContext.restype = ctypes.c_bool
            if user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4)):
                _DPI_INITIALIZED = True
                return True
        except Exception:
            pass
        try:
            user32.SetProcessDPIAware()
            _DPI_INITIALIZED = True
            return True
        except Exception:
            return False


@dataclass(frozen=True)
class DesktopWindowInfo:
    hwnd: int
    title: str
    process_name: str
    pid: int
    left: int
    top: int
    right: int
    bottom: int
    is_minimized: bool
    is_foreground: bool

    @property
    def width(self) -> int:
        return max(0, self.right - self.left)

    @property
    def height(self) -> int:
        return max(0, self.bottom - self.top)

    @property
    def bbox(self) -> tuple[int, int, int, int]:
        return (self.left, self.top, self.right, self.bottom)

    def to_dict(self) -> dict[str, Any]:
        return {
            "hwnd": self.hwnd,
            "title": self.title,
            "process_name": self.process_name,
            "pid": self.pid,
            "width": self.width,
            "height": self.height,
            "is_minimized": self.is_minimized,
            "is_foreground": self.is_foreground,
        }


def _make_rect_struct():
    class _RECT(ctypes.Structure):
        _fields_ = [
            ("left", ctypes.c_long),
            ("top", ctypes.c_long),
            ("right", ctypes.c_long),
            ("bottom", ctypes.c_long),
        ]

    return _RECT


def _get_visible_window_rect(hwnd: int, *, is_minimized: bool = False) -> tuple[int, int, int, int] | None:
    """Return exact visible bounds via DWMWA_EXTENDED_FRAME_BOUNDS, falling back to GetWindowRect."""
    user32 = ctypes.windll.user32
    rect_cls = _make_rect_struct()
    rect = rect_cls()
    if not is_minimized:
        try:
            dwmapi = ctypes.windll.dwmapi
            hr = dwmapi.DwmGetWindowAttribute(
                ctypes.c_void_p(int(hwnd)),
                ctypes.c_uint32(_DWMWA_EXTENDED_FRAME_BOUNDS),
                ctypes.byref(rect),
                ctypes.sizeof(rect),
            )
            if int(hr) == 0 and (rect.right - rect.left) > 0 and (rect.bottom - rect.top) > 0:
                return (int(rect.left), int(rect.top), int(rect.right), int(rect.bottom))
        except Exception:
            pass
    if not user32.GetWindowRect(ctypes.c_void_p(int(hwnd)), ctypes.byref(rect)):
        return None
    return (int(rect.left), int(rect.top), int(rect.right), int(rect.bottom))


def get_virtual_screen_rect() -> tuple[int, int, int, int]:
    """Return physical virtual screen bounding box (left, top, right, bottom)."""
    if sys.platform != "win32":
        return (0, 0, 1920, 1080)
    ensure_dpi_aware()
    user32 = ctypes.windll.user32
    vx = int(user32.GetSystemMetrics(_SM_XVIRTUALSCREEN))
    vy = int(user32.GetSystemMetrics(_SM_YVIRTUALSCREEN))
    vw = int(user32.GetSystemMetrics(_SM_CXVIRTUALSCREEN))
    vh = int(user32.GetSystemMetrics(_SM_CYVIRTUALSCREEN))
    if vw <= 0 or vh <= 0:
        vx, vy = 0, 0
        vw = int(user32.GetSystemMetrics(0) or 1920)
        vh = int(user32.GetSystemMetrics(1) or 1080)
    return (vx, vy, vx + vw, vy + vh)


def get_window_at_point(px: int, py: int) -> DesktopWindowInfo | None:
    """Resolve the top-level window owning screen pixel (px, py)."""
    if sys.platform != "win32":
        return None
    ensure_dpi_aware()
    user32 = ctypes.windll.user32

    class _POINT(ctypes.Structure):
        _fields_ = [("x", ctypes.c_long), ("y", ctypes.c_long)]

    user32.WindowFromPoint.argtypes = [_POINT]
    user32.WindowFromPoint.restype = ctypes.c_void_p
    user32.GetAncestor.argtypes = [ctypes.c_void_p, ctypes.c_uint]
    user32.GetAncestor.restype = ctypes.c_void_p

    hwnd = user32.WindowFromPoint(_POINT(int(px), int(py)))
    if not hwnd:
        return None
    root = user32.GetAncestor(hwnd, _GA_ROOT)
    target = int(root or hwnd or 0)
    if target <= 0:
        return None
    return get_window_info(target)


def get_window_info(hwnd: int | None = None) -> DesktopWindowInfo | None:
    """Read live Win32 metadata for a window handle (or current foreground window if None)."""
    if sys.platform != "win32":
        return None
    ensure_dpi_aware()
    user32 = ctypes.windll.user32
    fg_hwnd = int(user32.GetForegroundWindow() or 0)
    target = fg_hwnd if hwnd is None else int(hwnd)
    if target <= 0 or not user32.IsWindow(target):
        return None

    length = int(user32.GetWindowTextLengthW(target) or 0)
    buf = ctypes.create_unicode_buffer(max(1, length + 1))
    if length > 0:
        user32.GetWindowTextW(target, buf, length + 1)
    title = buf.value.strip()

    is_min = bool(user32.IsIconic(target))
    bounds = _get_visible_window_rect(target, is_minimized=is_min)
    if bounds is None:
        return None
    left, top, right, bottom = bounds
    pid, proc_name = _query_window_pid_and_process(target)
    return DesktopWindowInfo(
        hwnd=target,
        title=title,
        process_name=proc_name,
        pid=pid,
        left=left,
        top=top,
        right=right,
        bottom=bottom,
        is_minimized=is_min,
        is_foreground=(target == fg_hwnd),
    )


def list_desktop_windows(
    action_gate: ActionGate | None = None,
    *,
    max_windows: int = 30,
) -> list[DesktopWindowInfo]:
    """Enumerate visible desktop windows while hiding privacy-blacklisted entries."""
    if sys.platform != "win32":
        return []
    ensure_dpi_aware()
    user32 = ctypes.windll.user32
    fg_hwnd = int(user32.GetForegroundWindow() or 0)
    rect_cls = _make_rect_struct()
    enum_proc_type = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    found: list[DesktopWindowInfo] = []

    def _callback(hwnd_raw: int, _lparam: int) -> bool:
        h = int(hwnd_raw or 0)
        if h <= 0 or not user32.IsWindowVisible(h):
            return True
        length = int(user32.GetWindowTextLengthW(h) or 0)
        if length <= 0:
            return True
        buf = ctypes.create_unicode_buffer(length + 1)
        user32.GetWindowTextW(h, buf, length + 1)
        title = buf.value.strip()
        if not title:
            return True
        is_min = bool(user32.IsIconic(h))
        bounds = _get_visible_window_rect(h, is_minimized=is_min)
        if bounds is None:
            return True
        left, top, right, bottom = bounds
        w = right - left
        hgt = bottom - top
        if not is_min and (w < 80 or hgt < 80):
            return True
        pid, proc_name = _query_window_pid_and_process(h)
        if action_gate is not None and action_gate.is_privacy_blacklisted(proc_name, title):
            return True
        found.append(
            DesktopWindowInfo(
                hwnd=h,
                title=title,
                process_name=proc_name,
                pid=pid,
                left=left,
                top=top,
                right=right,
                bottom=bottom,
                is_minimized=is_min,
                is_foreground=(h == fg_hwnd),
            )
        )
        return True

    user32.EnumWindows(enum_proc_type(_callback), 0)
    found.sort(key=lambda w: (0 if w.is_foreground else 1, 1 if w.is_minimized else 0, -(w.width * w.height)))
    return found[: max(1, int(max_windows))]


def focus_desktop_window(hwnd: int) -> dict[str, Any]:
    """Restore a minimized window and bring it to the foreground cleanly."""
    if sys.platform != "win32":
        return {"ok": False, "status": "unsupported_os", "message": "Windows only"}
    ensure_dpi_aware()
    user32 = ctypes.windll.user32
    kernel32 = ctypes.windll.kernel32
    target = int(hwnd)
    if target <= 0 or not user32.IsWindow(target):
        return {"ok": False, "status": "window_not_found", "message": f"Window {hwnd} does not exist"}

    if user32.IsIconic(target):
        user32.ShowWindow(target, _SW_RESTORE)
        time.sleep(0.08)

    fg_hwnd = int(user32.GetForegroundWindow() or 0)
    if fg_hwnd != target:
        user32.BringWindowToTop(target)
        user32.SetForegroundWindow(target)
        if int(user32.GetForegroundWindow() or 0) != target:
            cur_tid = int(kernel32.GetCurrentThreadId())
            fg_tid = int(user32.GetWindowThreadProcessId(fg_hwnd, None)) if fg_hwnd else 0
            tgt_tid = int(user32.GetWindowThreadProcessId(target, None))
            attached_fg = False
            attached_tgt = False
            try:
                if fg_tid and fg_tid != cur_tid:
                    attached_fg = bool(user32.AttachThreadInput(cur_tid, fg_tid, True))
                if tgt_tid and tgt_tid != cur_tid:
                    attached_tgt = bool(user32.AttachThreadInput(cur_tid, tgt_tid, True))
                user32.BringWindowToTop(target)
                user32.SetForegroundWindow(target)
                if int(user32.GetForegroundWindow() or 0) != target:
                    try:
                        user32.SwitchToThisWindow(ctypes.c_void_p(target), True)
                    except Exception:
                        pass
            finally:
                if attached_tgt:
                    user32.AttachThreadInput(cur_tid, tgt_tid, False)
                if attached_fg:
                    user32.AttachThreadInput(cur_tid, fg_tid, False)

    time.sleep(0.12)
    info = get_window_info(target)
    if info is None:
        return {"ok": False, "status": "window_not_found", "message": f"Window {hwnd} disappeared"}
    return {
        "ok": info.is_foreground,
        "status": "ok" if info.is_foreground else "focus_not_confirmed",
        "message": "focused" if info.is_foreground else "Window requested foreground but OS kept another window active",
        **info.to_dict(),
    }


def norm_to_screen_pixel(
    rect: tuple[int, int, int, int],
    x_norm: float,
    y_norm: float,
) -> tuple[int, int]:
    """Map normalized 0..1000 window coordinates into clamped physical screen pixels."""
    left, top, right, bottom = int(rect[0]), int(rect[1]), int(rect[2]), int(rect[3])
    width = max(1, right - left)
    height = max(1, bottom - top)
    xn = max(0.0, min(1000.0, float(x_norm)))
    yn = max(0.0, min(1000.0, float(y_norm)))
    px = left + round((xn / 1000.0) * width)
    py = top + round((yn / 1000.0) * height)
    min_x, max_x = left + 1, max(left + 1, right - 1)
    min_y, max_y = top + 1, max(top + 1, bottom - 1)
    return max(min_x, min(max_x, px)), max(min_y, min(max_y, py))


def compute_bezier_points(
    sx: float,
    sy: float,
    tx: float,
    ty: float,
    steps: int = 16,
) -> list[tuple[int, int]]:
    """Compute human-paced ease-out cubic points along a subtle quadratic Bezier curve."""
    count = max(2, int(steps))
    dx = tx - sx
    dy = ty - sy
    cx = (sx + tx) / 2.0 - dy * 0.12
    cy = (sy + ty) / 2.0 + dx * 0.08
    pts: list[tuple[int, int]] = []
    for i in range(1, count + 1):
        t = i / count
        eased = 1.0 - (1.0 - t) ** 3
        inv = 1.0 - eased
        x = inv * inv * sx + 2.0 * inv * eased * cx + eased * eased * tx
        y = inv * inv * sy + 2.0 * inv * eased * cy + eased * eased * ty
        pts.append((int(round(x)), int(round(y))))
    pts[-1] = (int(round(tx)), int(round(ty)))
    return pts


# --- Win32 SendInput structs (64-bit safe) ---
class _MOUSEINPUT(ctypes.Structure):
    _fields_ = [
        ("dx", ctypes.c_long),
        ("dy", ctypes.c_long),
        ("mouseData", ctypes.c_ulong),
        ("dwFlags", ctypes.c_ulong),
        ("time", ctypes.c_ulong),
        ("dwExtraInfo", ctypes.c_size_t),
    ]


class _KEYBDINPUT(ctypes.Structure):
    _fields_ = [
        ("wVk", ctypes.c_ushort),
        ("wScan", ctypes.c_ushort),
        ("dwFlags", ctypes.c_ulong),
        ("time", ctypes.c_ulong),
        ("dwExtraInfo", ctypes.c_size_t),
    ]


class _INPUT_UNION(ctypes.Union):
    _fields_ = [("mi", _MOUSEINPUT), ("ki", _KEYBDINPUT)]


class _INPUT(ctypes.Structure):
    _fields_ = [("type", ctypes.c_ulong), ("union", _INPUT_UNION)]


def _send_input_items(items: list[_INPUT]) -> None:
    arr = (_INPUT * len(items))(*items)
    ctypes.windll.user32.SendInput(len(items), arr, ctypes.sizeof(_INPUT))


def _default_get_cursor_pos() -> tuple[int, int]:
    class _POINT(ctypes.Structure):
        _fields_ = [("x", ctypes.c_long), ("y", ctypes.c_long)]

    pt = _POINT()
    if ctypes.windll.user32.GetCursorPos(ctypes.byref(pt)):
        return int(pt.x), int(pt.y)
    return 0, 0


def _default_send_mouse_move(px: int, py: int) -> None:
    user32 = ctypes.windll.user32
    vx = int(user32.GetSystemMetrics(_SM_XVIRTUALSCREEN))
    vy = int(user32.GetSystemMetrics(_SM_YVIRTUALSCREEN))
    vw = max(1, int(user32.GetSystemMetrics(_SM_CXVIRTUALSCREEN)))
    vh = max(1, int(user32.GetSystemMetrics(_SM_CYVIRTUALSCREEN)))
    abs_x = int(round(((px - vx) * 65535.0) / max(1, vw - 1)))
    abs_y = int(round(((py - vy) * 65535.0) / max(1, vh - 1)))
    inp = _INPUT(
        type=_INPUT_MOUSE,
        union=_INPUT_UNION(
            mi=_MOUSEINPUT(
                dx=abs_x,
                dy=abs_y,
                mouseData=0,
                dwFlags=_MOUSEEVENTF_MOVE | _MOUSEEVENTF_ABSOLUTE | _MOUSEEVENTF_VIRTUALDESK,
                time=0,
                dwExtraInfo=0,
            )
        ),
    )
    _send_input_items([inp])


def _mouse_button_flags(button: str) -> tuple[int, int]:
    btn = str(button or "left").lower()
    if btn == "right":
        return _MOUSEEVENTF_RIGHTDOWN, _MOUSEEVENTF_RIGHTUP
    if btn == "middle":
        return _MOUSEEVENTF_MIDDLEDOWN, _MOUSEEVENTF_MIDDLEUP
    return _MOUSEEVENTF_LEFTDOWN, _MOUSEEVENTF_LEFTUP


def _default_send_mouse_down(button: str = "left") -> None:
    down_flag, _ = _mouse_button_flags(button)
    inp = _INPUT(
        type=_INPUT_MOUSE,
        union=_INPUT_UNION(mi=_MOUSEINPUT(0, 0, 0, down_flag, 0, 0)),
    )
    _send_input_items([inp])


def _default_send_mouse_up(button: str = "left") -> None:
    _, up_flag = _mouse_button_flags(button)
    inp = _INPUT(
        type=_INPUT_MOUSE,
        union=_INPUT_UNION(mi=_MOUSEINPUT(0, 0, 0, up_flag, 0, 0)),
    )
    _send_input_items([inp])


def _default_send_mouse_button(button: str = "left", double_click: bool = False) -> None:
    down_flag, up_flag = _mouse_button_flags(button)
    down = _INPUT(
        type=_INPUT_MOUSE,
        union=_INPUT_UNION(mi=_MOUSEINPUT(0, 0, 0, down_flag, 0, 0)),
    )
    up = _INPUT(
        type=_INPUT_MOUSE,
        union=_INPUT_UNION(mi=_MOUSEINPUT(0, 0, 0, up_flag, 0, 0)),
    )
    _send_input_items([down])
    time.sleep(0.045)
    _send_input_items([up])
    if double_click:
        time.sleep(0.08)
        _send_input_items([down])
        time.sleep(0.045)
        _send_input_items([up])


def _default_send_mouse_click(double_click: bool = False) -> None:
    _default_send_mouse_button("left", double_click)


def _default_send_unicode_text(text: str) -> None:
    """Type arbitrary Unicode text (Chinese & English, IME-independent) via SendInput."""
    encoded = str(text or "").encode("utf-16-le")
    items: list[_INPUT] = []
    for i in range(0, len(encoded), 2):
        code_unit = int.from_bytes(encoded[i : i + 2], "little")
        items.append(
            _INPUT(
                type=_INPUT_KEYBOARD,
                union=_INPUT_UNION(ki=_KEYBDINPUT(0, code_unit, _KEYEVENTF_UNICODE, 0, 0)),
            )
        )
        items.append(
            _INPUT(
                type=_INPUT_KEYBOARD,
                union=_INPUT_UNION(ki=_KEYBDINPUT(0, code_unit, _KEYEVENTF_UNICODE | _KEYEVENTF_KEYUP, 0, 0)),
            )
        )
    if items:
        _send_input_items(items)


def _default_send_hotkey(vk_codes: list[int]) -> None:
    """Press a hotkey chord down in order and release in reverse order."""
    if not vk_codes:
        return
    downs = [
        _INPUT(type=_INPUT_KEYBOARD, union=_INPUT_UNION(ki=_KEYBDINPUT(int(vk), 0, 0, 0, 0)))
        for vk in vk_codes
    ]
    ups = [
        _INPUT(type=_INPUT_KEYBOARD, union=_INPUT_UNION(ki=_KEYBDINPUT(int(vk), 0, _KEYEVENTF_KEYUP, 0, 0)))
        for vk in reversed(vk_codes)
    ]
    _send_input_items(downs)
    time.sleep(0.04)
    _send_input_items(ups)


def normalize_hotkey_combo(keys: list[str]) -> tuple[list[str], list[int]] | tuple[None, str]:
    """Validate hotkey names and reject dangerous system combos."""
    if not keys:
        return None, "keys list must not be empty"
    canonical: list[str] = []
    vk_codes: list[int] = []
    for raw in keys:
        low = str(raw or "").strip().lower()
        if not low:
            continue
        if low not in _VK_MAP:
            return None, f"Unsupported key name: {raw!r}"
        canon = _KEY_ALIASES.get(low, low)
        canonical.append(canon)
        vk_codes.append(_VK_MAP[low])
    if not vk_codes:
        return None, "keys list must contain at least one valid key"
    if frozenset(canonical) in _BLOCKED_HOTKEYS:
        return None, f"Hotkey combo '{'+'.join(canonical)}' is blocked by safety policy"
    return canonical, vk_codes


def _default_send_mouse_wheel(delta: int) -> None:
    # Win32 expects unsigned DWORD bits for signed wheel delta (negative = scroll down).
    u_delta = int(delta) & 0xFFFFFFFF
    inp = _INPUT(
        type=_INPUT_MOUSE,
        union=_INPUT_UNION(mi=_MOUSEINPUT(0, 0, u_delta, _MOUSEEVENTF_WHEEL, 0, 0)),
    )
    _send_input_items([inp])


def _default_send_escape_key() -> None:
    down = _INPUT(
        type=_INPUT_KEYBOARD,
        union=_INPUT_UNION(ki=_KEYBDINPUT(_VK_ESCAPE, 0, 0, 0, 0)),
    )
    up = _INPUT(
        type=_INPUT_KEYBOARD,
        union=_INPUT_UNION(ki=_KEYBDINPUT(_VK_ESCAPE, 0, _KEYEVENTF_KEYUP, 0, 0)),
    )
    _send_input_items([down])
    time.sleep(0.03)
    _send_input_items([up])


def _default_is_escape_pressed() -> bool:
    if sys.platform != "win32":
        return False
    return bool(ctypes.windll.user32.GetAsyncKeyState(_VK_ESCAPE) & 0x8000)


_OVERLAY_CLASS_NAME = "BobPilotLayeredOverlay"
_OVERLAY_CLASS_LOCK = threading.Lock()
_OVERLAY_CLASS_REGISTERED = False
_OVERLAY_COLORKEY = 0x00030201  # RGB(1, 2, 3) in COLORREF BGR format


def _rgb(r: int, g: int, b: int) -> int:
    return (int(b) << 16) | (int(g) << 8) | int(r)


def _ensure_overlay_class() -> bool:
    global _OVERLAY_CLASS_REGISTERED
    if sys.platform != "win32":
        return False
    with _OVERLAY_CLASS_LOCK:
        if _OVERLAY_CLASS_REGISTERED:
            return True
        from ctypes import wintypes

        user32 = ctypes.windll.user32
        kernel32 = ctypes.windll.kernel32
        wndproc_t = ctypes.WINFUNCTYPE(ctypes.c_ssize_t, wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM)

        class _WNDCLASSEXW(ctypes.Structure):
            _fields_ = [
                ("cbSize", wintypes.UINT),
                ("style", wintypes.UINT),
                ("lpfnWndProc", wndproc_t),
                ("cbClsExtra", ctypes.c_int),
                ("cbWndExtra", ctypes.c_int),
                ("hInstance", wintypes.HINSTANCE),
                ("hIcon", wintypes.HICON),
                ("hCursor", wintypes.HANDLE),
                ("hbrBackground", wintypes.HBRUSH),
                ("lpszMenuName", wintypes.LPCWSTR),
                ("lpszClassName", wintypes.LPCWSTR),
                ("hIconSm", wintypes.HICON),
            ]

        user32.DefWindowProcW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
        user32.DefWindowProcW.restype = ctypes.c_ssize_t
        kernel32.GetModuleHandleW.argtypes = [wintypes.LPCWSTR]
        kernel32.GetModuleHandleW.restype = wintypes.HINSTANCE
        user32.RegisterClassExW.argtypes = [ctypes.POINTER(_WNDCLASSEXW)]
        user32.RegisterClassExW.restype = wintypes.ATOM

        global _OVERLAY_WNDPROC_REF
        _OVERLAY_WNDPROC_REF = wndproc_t(lambda hwnd, msg, wp, lp: user32.DefWindowProcW(hwnd, msg, wp, lp))
        hinst = kernel32.GetModuleHandleW(None)
        wc = _WNDCLASSEXW()
        wc.cbSize = ctypes.sizeof(_WNDCLASSEXW)
        wc.lpfnWndProc = _OVERLAY_WNDPROC_REF
        wc.hInstance = hinst
        wc.lpszClassName = _OVERLAY_CLASS_NAME
        atom = user32.RegisterClassExW(ctypes.byref(wc))
        if atom or ctypes.get_last_error() == 1410:  # ERROR_CLASS_ALREADY_EXISTS
            _OVERLAY_CLASS_REGISTERED = True
            return True
        return False


def _spawn_layered_overlay(
    left: int,
    top: int,
    width: int,
    height: int,
    draw_fn: Callable[[Any, int, int, int, int], None],
    duration_s: float,
) -> None:
    """Pure Win32 WS_EX_TRANSPARENT | WS_EX_NOACTIVATE layered overlay (never steals focus/clicks)."""
    if sys.platform != "win32":
        return

    def _run() -> None:
        hwnd = None
        try:
            from ctypes import wintypes

            if not _ensure_overlay_class():
                return
            user32 = ctypes.windll.user32
            gdi32 = ctypes.windll.gdi32
            kernel32 = ctypes.windll.kernel32

            ws_popup = 0x80000000
            ws_ex_layered = 0x00080000
            ws_ex_transparent = 0x00000020
            ws_ex_noactivate = 0x08000000
            ws_ex_toolwindow = 0x00000080
            ws_ex_topmost = 0x00000008
            lwa_colorkey = 0x00000001
            sw_shownoactivate = 4

            user32.CreateWindowExW.argtypes = [
                wintypes.DWORD, wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.DWORD,
                ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int,
                wintypes.HWND, wintypes.HMENU, wintypes.HINSTANCE, wintypes.LPVOID,
            ]
            user32.CreateWindowExW.restype = wintypes.HWND
            user32.SetLayeredWindowAttributes.argtypes = [wintypes.HWND, wintypes.COLORREF, wintypes.BYTE, wintypes.DWORD]
            user32.SetLayeredWindowAttributes.restype = wintypes.BOOL
            user32.ShowWindow.argtypes = [wintypes.HWND, ctypes.c_int]
            user32.ShowWindow.restype = wintypes.BOOL
            user32.DestroyWindow.argtypes = [wintypes.HWND]
            user32.DestroyWindow.restype = wintypes.BOOL
            user32.GetDC.argtypes = [wintypes.HWND]
            user32.GetDC.restype = wintypes.HDC
            user32.ReleaseDC.argtypes = [wintypes.HWND, wintypes.HDC]
            user32.ReleaseDC.restype = ctypes.c_int
            user32.UpdateWindow.argtypes = [wintypes.HWND]
            user32.UpdateWindow.restype = wintypes.BOOL
            user32.FillRect.argtypes = [wintypes.HDC, ctypes.c_void_p, wintypes.HBRUSH]
            user32.FillRect.restype = ctypes.c_int
            user32.DrawTextW.argtypes = [wintypes.HDC, wintypes.LPCWSTR, ctypes.c_int, ctypes.c_void_p, wintypes.UINT]
            user32.DrawTextW.restype = ctypes.c_int
            gdi32.CreateSolidBrush.argtypes = [wintypes.COLORREF]
            gdi32.CreateSolidBrush.restype = wintypes.HBRUSH
            gdi32.GetStockObject.argtypes = [ctypes.c_int]
            gdi32.GetStockObject.restype = wintypes.HGDIOBJ
            gdi32.CreatePen.argtypes = [ctypes.c_int, ctypes.c_int, wintypes.COLORREF]
            gdi32.CreatePen.restype = wintypes.HPEN
            gdi32.SelectObject.argtypes = [wintypes.HDC, wintypes.HGDIOBJ]
            gdi32.SelectObject.restype = wintypes.HGDIOBJ
            gdi32.DeleteObject.argtypes = [wintypes.HGDIOBJ]
            gdi32.DeleteObject.restype = wintypes.BOOL
            gdi32.Ellipse.argtypes = [wintypes.HDC, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int]
            gdi32.Ellipse.restype = wintypes.BOOL
            gdi32.RoundRect.argtypes = [
                wintypes.HDC, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int
            ]
            gdi32.RoundRect.restype = wintypes.BOOL
            gdi32.SetBkMode.argtypes = [wintypes.HDC, ctypes.c_int]
            gdi32.SetBkMode.restype = ctypes.c_int
            gdi32.SetTextColor.argtypes = [wintypes.HDC, wintypes.COLORREF]
            gdi32.SetTextColor.restype = wintypes.COLORREF

            class _POINT(ctypes.Structure):
                _fields_ = [("x", ctypes.c_long), ("y", ctypes.c_long)]

            class _MSG(ctypes.Structure):
                _fields_ = [
                    ("hwnd", wintypes.HWND),
                    ("message", wintypes.UINT),
                    ("wParam", wintypes.WPARAM),
                    ("lParam", wintypes.LPARAM),
                    ("time", wintypes.DWORD),
                    ("pt", _POINT),
                ]

            w = max(8, int(width))
            h = max(8, int(height))
            hinst = kernel32.GetModuleHandleW(None)
            hwnd = user32.CreateWindowExW(
                ws_ex_layered | ws_ex_transparent | ws_ex_noactivate | ws_ex_toolwindow | ws_ex_topmost,
                _OVERLAY_CLASS_NAME,
                "",
                ws_popup,
                int(left),
                int(top),
                w,
                h,
                None,
                None,
                hinst,
                None,
            )
            if not hwnd:
                return
            user32.SetLayeredWindowAttributes(hwnd, _OVERLAY_COLORKEY, 255, lwa_colorkey)
            user32.ShowWindow(hwnd, sw_shownoactivate)
            user32.UpdateWindow(hwnd)
            # Pump initial queued messages so the layered window maps immediately before painting.
            msg = _MSG()
            for _ in range(8):
                if not user32.PeekMessageW(ctypes.byref(msg), hwnd, 0, 0, 1):
                    break
                user32.TranslateMessage(ctypes.byref(msg))
                user32.DispatchMessageW(ctypes.byref(msg))
            hdc = user32.GetDC(hwnd)
            if hdc:
                try:
                    draw_fn(gdi32, user32, hdc, w, h)
                finally:
                    user32.ReleaseDC(hwnd, hdc)
            time.sleep(max(0.05, float(duration_s)))
        except Exception:
            pass
        finally:
            if hwnd:
                try:
                    ctypes.windll.user32.DestroyWindow(hwnd)
                except Exception:
                    pass

    threading.Thread(target=_run, daemon=True, name="bobpilot-overlay").start()


def spawn_desktop_click_halo(px: int, py: int) -> None:
    """Display a brief non-activating pure-Win32 click-through ring overlay at (px, py)."""
    if sys.platform != "win32":
        return
    size = 60

    def _draw_ring(gdi32: Any, user32: Any, hdc: Any, w: int, h: int) -> None:
        from ctypes import wintypes

        class _RECT(ctypes.Structure):
            _fields_ = [("left", ctypes.c_long), ("top", ctypes.c_long), ("right", ctypes.c_long), ("bottom", ctypes.c_long)]

        bg_brush = gdi32.CreateSolidBrush(_OVERLAY_COLORKEY)
        null_brush = gdi32.GetStockObject(5)  # NULL_BRUSH
        pen = gdi32.CreatePen(0, 3, _rgb(47, 107, 255))
        old_pen = gdi32.SelectObject(hdc, pen)
        old_brush = gdi32.SelectObject(hdc, null_brush)
        mid = w // 2
        try:
            for r in (9, 15, 21, 26):
                rc = _RECT(0, 0, w, h)
                user32.FillRect(hdc, ctypes.byref(rc), bg_brush)
                gdi32.Ellipse(hdc, mid - r, mid - r, mid + r, mid + r)
                time.sleep(0.055)
        finally:
            gdi32.SelectObject(hdc, old_pen)
            gdi32.SelectObject(hdc, old_brush)
            gdi32.DeleteObject(pen)
            gdi32.DeleteObject(bg_brush)

    _spawn_layered_overlay(int(px - size // 2), int(py - size // 2), size, size, _draw_ring, duration_s=0.06)


def show_tutor_overlay(
    left: int,
    top: int,
    right: int,
    bottom: int,
    *,
    label: str = "",
    duration_s: float = 4.0,
) -> None:
    """Display a click-through Win32 highlight box + label pill guiding the user where to click."""
    if sys.platform != "win32":
        return
    pad = 6
    label_h = 26 if label else 0
    x0 = int(left) - pad
    y0 = int(top) - pad - label_h
    box_w = max(24, int(right - left) + pad * 2)
    box_h = max(24, int(bottom - top) + pad * 2)
    total_w = max(box_w, 160 if label else box_w)
    total_h = box_h + label_h

    def _draw_tutor(gdi32: Any, user32: Any, hdc: Any, w: int, h: int) -> None:
        class _RECT(ctypes.Structure):
            _fields_ = [("left", ctypes.c_long), ("top", ctypes.c_long), ("right", ctypes.c_long), ("bottom", ctypes.c_long)]

        bg_brush = gdi32.CreateSolidBrush(_OVERLAY_COLORKEY)
        accent_color = _rgb(47, 107, 255)
        pill_brush = gdi32.CreateSolidBrush(accent_color)
        null_brush = gdi32.GetStockObject(5)
        pen = gdi32.CreatePen(0, 4, accent_color)
        old_pen = gdi32.SelectObject(hdc, pen)
        old_brush = gdi32.SelectObject(hdc, null_brush)
        try:
            rc_bg = _RECT(0, 0, w, h)
            user32.FillRect(hdc, ctypes.byref(rc_bg), bg_brush)
            gdi32.RoundRect(hdc, 2, label_h + 2, box_w - 2, label_h + box_h - 2, 10, 10)
            if label:
                txt = str(label)[:28]
                rc_lbl = _RECT(2, 0, min(w - 2, max(88, len(txt) * 14 + 18)), label_h - 2)
                user32.FillRect(hdc, ctypes.byref(rc_lbl), pill_brush)
                gdi32.SetBkMode(hdc, 1)  # TRANSPARENT
                gdi32.SetTextColor(hdc, _rgb(255, 255, 255))
                user32.DrawTextW(hdc, txt, -1, ctypes.byref(rc_lbl), 0x0025)  # DT_CENTER | DT_VCENTER | DT_SINGLELINE
        finally:
            gdi32.SelectObject(hdc, old_pen)
            gdi32.SelectObject(hdc, old_brush)
            gdi32.DeleteObject(pen)
            gdi32.DeleteObject(pill_brush)
            gdi32.DeleteObject(bg_brush)

    _spawn_layered_overlay(x0, y0, total_w, total_h, _draw_tutor, duration_s=duration_s)


class DesktopActuator:
    """Safe human-paced desktop pointer actuator with focus lock & instant human takeover abort."""

    def __init__(
        self,
        kill_switch: KillSwitch,
        *,
        get_cursor_pos: Callable[[], tuple[int, int]] = _default_get_cursor_pos,
        send_mouse_move: Callable[[int, int], None] = _default_send_mouse_move,
        send_mouse_click: Callable[[bool], None] = _default_send_mouse_click,
        send_mouse_button: Callable[[str, bool], None] | None = None,
        send_mouse_down: Callable[[str], None] = _default_send_mouse_down,
        send_mouse_up: Callable[[str], None] = _default_send_mouse_up,
        send_mouse_wheel: Callable[[int], None] = _default_send_mouse_wheel,
        send_escape_key: Callable[[], None] = _default_send_escape_key,
        send_unicode_text: Callable[[str], None] = _default_send_unicode_text,
        send_hotkey: Callable[[list[int]], None] = _default_send_hotkey,
        foreground_probe: Callable[[], ForegroundWindowInfo] = default_foreground_probe,
        is_escape_pressed: Callable[[], bool] = _default_is_escape_pressed,
        spawn_halo: Callable[[int, int], None] = spawn_desktop_click_halo,
        sleep_fn: Callable[[float], None] = time.sleep,
    ) -> None:
        self.kill_switch = kill_switch
        self._get_cursor_pos = get_cursor_pos
        self._send_mouse_move = send_mouse_move
        self._send_mouse_click = send_mouse_click
        self._send_mouse_button = send_mouse_button
        self._send_mouse_down = send_mouse_down
        self._send_mouse_up = send_mouse_up
        self._send_mouse_wheel = send_mouse_wheel
        self._send_escape_key = send_escape_key
        self._send_unicode_text = send_unicode_text
        self._send_hotkey = send_hotkey
        self._foreground_probe = foreground_probe
        self._is_escape_pressed = is_escape_pressed
        self._spawn_halo = spawn_halo
        self._sleep = sleep_fn

    def _check_fg(self, target_hwnd: int) -> dict[str, Any] | None:
        fg = self._foreground_probe()
        if fg.is_elevated:
            return {"ok": False, "status": "elevated_window", "message": "Target window is elevated; manual handoff required"}
        if target_hwnd and fg.hwnd != int(target_hwnd):
            return {
                "ok": False,
                "status": "focus_lost",
                "message": f"Foreground window changed (expected hwnd={target_hwnd}, got hwnd={fg.hwnd})",
            }
        return None

    def _glide_to(
        self,
        target_hwnd: int,
        tx: int,
        ty: int,
        *,
        animate: bool = True,
        steps: int = 16,
    ) -> dict[str, Any] | None:
        sx, sy = self._get_cursor_pos()
        if not animate:
            self._send_mouse_move(tx, ty)
            return None

        points = compute_bezier_points(sx, sy, tx, ty, steps=steps)
        prev_expected = (sx, sy)
        for idx, (px, py) in enumerate(points):
            try:
                self.kill_switch.assert_active()
            except EmergencyStopError as exc:
                return {"ok": False, "status": "emergency_stopped", "message": str(exc)}
            if self._is_escape_pressed():
                return {"ok": False, "status": "human_takeover_abort", "message": "Aborted: Esc key pressed by user"}
            if idx > 0:
                cx, cy = self._get_cursor_pos()
                if math.hypot(cx - prev_expected[0], cy - prev_expected[1]) > _HUMAN_TAKEOVER_PX:
                    return {
                        "ok": False,
                        "status": "human_takeover_abort",
                        "message": "Aborted: user moved mouse during cursor glide",
                    }
            fg_err = self._check_fg(target_hwnd)
            if fg_err is not None:
                return fg_err
            self._send_mouse_move(px, py)
            prev_expected = (px, py)
            self._sleep(0.018)
        return None

    def move_and_click(
        self,
        target_hwnd: int,
        target_rect: tuple[int, int, int, int],
        x_norm: float,
        y_norm: float,
        *,
        button: str = "left",
        double_click: bool = False,
        animate: bool = True,
        steps: int = 16,
    ) -> dict[str, Any]:
        """Glide cursor smoothly onto normalized target coords, click FIRST, then show click-through halo."""
        try:
            self.kill_switch.assert_active()
        except EmergencyStopError as exc:
            return {"ok": False, "status": "emergency_stopped", "message": str(exc)}

        btn = str(button or "left").lower()
        if btn not in {"left", "right", "middle"}:
            btn = "left"

        fg_err = self._check_fg(target_hwnd)
        if fg_err is not None:
            return fg_err

        tx, ty = norm_to_screen_pixel(target_rect, x_norm, y_norm)
        glide_err = self._glide_to(target_hwnd, tx, ty, animate=animate, steps=steps)
        if glide_err is not None:
            return glide_err

        if self._is_escape_pressed():
            return {"ok": False, "status": "human_takeover_abort", "message": "Aborted: Esc key pressed by user"}
        fg_err = self._check_fg(target_hwnd)
        if fg_err is not None:
            return fg_err

        # Brief hover settle lets UWP/WinUI/XAML controls register pointer-over before mouse-down.
        if animate:
            self._sleep(0.025)
        if self._send_mouse_button is not None:
            self._send_mouse_button(btn, bool(double_click))
        elif btn == "left":
            self._send_mouse_click(bool(double_click))
        else:
            _default_send_mouse_button(btn, bool(double_click))

        # Show click-through visual halo AFTER clicking so no overlay ever swallows hit-testing.
        try:
            self._spawn_halo(tx, ty)
        except Exception:
            pass
        return {
            "ok": True,
            "status": "ok",
            "message": f"{btn}_double_clicked" if double_click else f"{btn}_clicked",
            "button": btn,
            "clicked_px": [tx, ty],
        }

    def drag_between(
        self,
        target_hwnd: int,
        target_rect: tuple[int, int, int, int],
        x1_norm: float,
        y1_norm: float,
        x2_norm: float,
        y2_norm: float,
        *,
        animate: bool = True,
        steps: int = 16,
    ) -> dict[str, Any]:
        """Smoothly drag left mouse button from (x1_norm, y1_norm) to (x2_norm, y2_norm)."""
        try:
            self.kill_switch.assert_active()
        except EmergencyStopError as exc:
            return {"ok": False, "status": "emergency_stopped", "message": str(exc)}
        fg_err = self._check_fg(target_hwnd)
        if fg_err is not None:
            return fg_err

        sx, sy = norm_to_screen_pixel(target_rect, x1_norm, y1_norm)
        tx, ty = norm_to_screen_pixel(target_rect, x2_norm, y2_norm)
        glide_err = self._glide_to(target_hwnd, sx, sy, animate=animate, steps=10)
        if glide_err is not None:
            return glide_err

        self._send_mouse_down("left")
        try:
            if animate:
                self._sleep(0.04)
            drag_err = self._glide_to(target_hwnd, tx, ty, animate=animate, steps=steps)
            if drag_err is not None:
                return drag_err
        finally:
            self._send_mouse_up("left")
        return {"ok": True, "status": "ok", "message": "dragged", "from_px": [sx, sy], "to_px": [tx, ty]}

    def type_text(
        self,
        text: str,
        *,
        target_hwnd: int | None = None,
        press_enter: bool = False,
    ) -> dict[str, Any]:
        """Type Unicode text into the foreground non-IM window (clamped to 500 chars)."""
        try:
            self.kill_switch.assert_active()
        except EmergencyStopError as exc:
            return {"ok": False, "status": "emergency_stopped", "message": str(exc)}
        if self._is_escape_pressed():
            return {"ok": False, "status": "human_takeover_abort", "message": "Aborted: Esc key pressed by user"}
        fg_err = self._check_fg(0 if target_hwnd is None else int(target_hwnd))
        if fg_err is not None:
            return fg_err
        clean = str(text or "")[:_MAX_TYPE_CHARS]
        if not clean:
            return {"ok": False, "status": "empty_text", "message": "No text provided to type"}
        self._send_unicode_text(clean)
        if press_enter:
            self._sleep(0.04)
            self._send_hotkey([_VK_RETURN])
        return {"ok": True, "status": "ok", "message": "typed", "char_count": len(clean), "pressed_enter": bool(press_enter)}

    def press_hotkey(
        self,
        keys: list[str],
        *,
        target_hwnd: int | None = None,
    ) -> dict[str, Any]:
        """Validate and send a safe keyboard shortcut chord."""
        try:
            self.kill_switch.assert_active()
        except EmergencyStopError as exc:
            return {"ok": False, "status": "emergency_stopped", "message": str(exc)}
        if self._is_escape_pressed():
            return {"ok": False, "status": "human_takeover_abort", "message": "Aborted: Esc key pressed by user"}
        fg_err = self._check_fg(0 if target_hwnd is None else int(target_hwnd))
        if fg_err is not None:
            return fg_err
        canonical, vk_or_err = normalize_hotkey_combo(keys)
        if canonical is None:
            return {"ok": False, "status": "denied", "message": str(vk_or_err)}
        self._send_hotkey(vk_or_err)  # type: ignore[arg-type]
        return {"ok": True, "status": "ok", "message": "hotkey_sent", "keys": canonical}

    def scroll_at(
        self,
        target_hwnd: int,
        target_rect: tuple[int, int, int, int],
        dy: int,
        *,
        x_norm: float = 500.0,
        y_norm: float = 500.0,
        animate: bool = True,
    ) -> dict[str, Any]:
        """Glide cursor inside target window and send smooth wheel increments."""
        try:
            self.kill_switch.assert_active()
        except EmergencyStopError as exc:
            return {"ok": False, "status": "emergency_stopped", "message": str(exc)}

        fg_err = self._check_fg(target_hwnd)
        if fg_err is not None:
            return fg_err

        tx, ty = norm_to_screen_pixel(target_rect, x_norm, y_norm)
        glide_err = self._glide_to(target_hwnd, tx, ty, animate=animate, steps=10)
        if glide_err is not None:
            return glide_err

        total_delta = -int(dy)  # Win32: negative scrolls down, positive scrolls up
        increments = 4 if animate and abs(total_delta) >= 120 else 1
        sent = 0
        for i in range(1, increments + 1):
            try:
                self.kill_switch.assert_active()
            except EmergencyStopError as exc:
                return {"ok": False, "status": "emergency_stopped", "message": str(exc)}
            if self._is_escape_pressed():
                return {"ok": False, "status": "human_takeover_abort", "message": "Aborted: Esc key pressed by user"}
            target = round(total_delta * (i / increments))
            step_delta = target - sent
            sent = target
            if step_delta != 0:
                self._send_mouse_wheel(step_delta)
            if animate and i < increments:
                self._sleep(0.04)
        return {"ok": True, "status": "ok", "message": "scrolled", "dy": int(dy)}

    def press_escape(self, target_hwnd: int | None = None) -> dict[str, Any]:
        """Send strictly VK_ESCAPE to close overlays/image viewers cleanly."""
        try:
            self.kill_switch.assert_active()
        except EmergencyStopError as exc:
            return {"ok": False, "status": "emergency_stopped", "message": str(exc)}
        if target_hwnd is not None:
            fg_err = self._check_fg(target_hwnd)
            if fg_err is not None:
                return fg_err
        self._send_escape_key()
        return {"ok": True, "status": "ok", "message": "escape_pressed"}
