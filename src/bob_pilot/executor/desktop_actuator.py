"""Pure Win32 desktop semantic window discovery, focus, and Skydive-style human-paced actuator.

Design invariants (BP-D-007):
- Zero UIA / Accessibility tree traversal, zero DLL injection, zero memory/DB reading.
- Per-Monitor-V2 DPI awareness so GetWindowRect, screen capture, and SendInput share physical pixels.
- Smooth quadratic Bezier cursor glide with subtle ease-out pacing + non-activating click halo ring.
- Strict focus lock before every move/click + instant abort on human mouse movement or Esc key.
- Read-only / viewing actions only (`desktop_view_click`, `scroll`, `VK_ESCAPE`). Never sends text input.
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
_INPUT_MOUSE = 0
_INPUT_KEYBOARD = 1
_MOUSEEVENTF_MOVE = 0x0001
_MOUSEEVENTF_LEFTDOWN = 0x0002
_MOUSEEVENTF_LEFTUP = 0x0004
_MOUSEEVENTF_WHEEL = 0x0800
_MOUSEEVENTF_VIRTUALDESK = 0x4000
_MOUSEEVENTF_ABSOLUTE = 0x8000
_KEYEVENTF_KEYUP = 0x0002
_SM_XVIRTUALSCREEN = 76
_SM_YVIRTUALSCREEN = 77
_SM_CXVIRTUALSCREEN = 78
_SM_CYVIRTUALSCREEN = 79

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

    rect_cls = _make_rect_struct()
    rect = rect_cls()
    if not user32.GetWindowRect(target, ctypes.byref(rect)):
        return None
    pid, proc_name = _query_window_pid_and_process(target)
    is_min = bool(user32.IsIconic(target))
    return DesktopWindowInfo(
        hwnd=target,
        title=title,
        process_name=proc_name,
        pid=pid,
        left=int(rect.left),
        top=int(rect.top),
        right=int(rect.right),
        bottom=int(rect.bottom),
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
        rect = rect_cls()
        if not user32.GetWindowRect(h, ctypes.byref(rect)):
            return True
        w = int(rect.right - rect.left)
        hgt = int(rect.bottom - rect.top)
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
                left=int(rect.left),
                top=int(rect.top),
                right=int(rect.right),
                bottom=int(rect.bottom),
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


def _default_send_mouse_click(double_click: bool = False) -> None:
    down = _INPUT(
        type=_INPUT_MOUSE,
        union=_INPUT_UNION(mi=_MOUSEINPUT(0, 0, 0, _MOUSEEVENTF_LEFTDOWN, 0, 0)),
    )
    up = _INPUT(
        type=_INPUT_MOUSE,
        union=_INPUT_UNION(mi=_MOUSEINPUT(0, 0, 0, _MOUSEEVENTF_LEFTUP, 0, 0)),
    )
    _send_input_items([down])
    time.sleep(0.03)
    _send_input_items([up])
    if double_click:
        time.sleep(0.08)
        _send_input_items([down])
        time.sleep(0.03)
        _send_input_items([up])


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


def spawn_desktop_click_halo(px: int, py: int) -> None:
    """Display a brief non-activating click-through ring overlay at (px, py)."""
    if sys.platform != "win32":
        return

    def _run() -> None:
        try:
            import tkinter as tk

            size = 56
            root = tk.Tk()
            root.overrideredirect(True)
            root.attributes("-topmost", True)
            root.attributes("-transparentcolor", "#010203")
            root.geometry(f"{size}x{size}+{int(px - size // 2)}+{int(py - size // 2)}")
            root.configure(bg="#010203")

            hwnd = ctypes.windll.user32.GetParent(root.winfo_id()) or root.winfo_id()
            gwl_exstyle = -20
            ws_ex_layered = 0x00080000
            ws_ex_transparent = 0x00000020
            ws_ex_noactivate = 0x08000000
            ws_ex_toolwindow = 0x00000080
            ws_ex_topmost = 0x00000008
            style = ctypes.windll.user32.GetWindowLongW(hwnd, gwl_exstyle)
            ctypes.windll.user32.SetWindowLongW(
                hwnd,
                gwl_exstyle,
                style | ws_ex_layered | ws_ex_transparent | ws_ex_noactivate | ws_ex_toolwindow | ws_ex_topmost,
            )

            canvas = tk.Canvas(root, width=size, height=size, bg="#010203", highlightthickness=0)
            canvas.pack()
            mid = size // 2
            for radius in (8, 13, 19, 24):
                canvas.delete("all")
                canvas.create_oval(
                    mid - radius,
                    mid - radius,
                    mid + radius,
                    mid + radius,
                    outline="#2563eb",
                    width=3,
                )
                root.update()
                time.sleep(0.055)
            root.destroy()
        except Exception:
            pass

    threading.Thread(target=_run, daemon=True).start()


class DesktopActuator:
    """Safe human-paced desktop pointer actuator with focus lock & instant human takeover abort."""

    def __init__(
        self,
        kill_switch: KillSwitch,
        *,
        get_cursor_pos: Callable[[], tuple[int, int]] = _default_get_cursor_pos,
        send_mouse_move: Callable[[int, int], None] = _default_send_mouse_move,
        send_mouse_click: Callable[[bool], None] = _default_send_mouse_click,
        send_mouse_wheel: Callable[[int], None] = _default_send_mouse_wheel,
        send_escape_key: Callable[[], None] = _default_send_escape_key,
        foreground_probe: Callable[[], ForegroundWindowInfo] = default_foreground_probe,
        is_escape_pressed: Callable[[], bool] = _default_is_escape_pressed,
        spawn_halo: Callable[[int, int], None] = spawn_desktop_click_halo,
        sleep_fn: Callable[[float], None] = time.sleep,
    ) -> None:
        self.kill_switch = kill_switch
        self._get_cursor_pos = get_cursor_pos
        self._send_mouse_move = send_mouse_move
        self._send_mouse_click = send_mouse_click
        self._send_mouse_wheel = send_mouse_wheel
        self._send_escape_key = send_escape_key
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
        double_click: bool = False,
        animate: bool = True,
        steps: int = 16,
    ) -> dict[str, Any]:
        """Glide cursor smoothly onto normalized target coords, show click halo, and click."""
        try:
            self.kill_switch.assert_active()
        except EmergencyStopError as exc:
            return {"ok": False, "status": "emergency_stopped", "message": str(exc)}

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

        try:
            self._spawn_halo(tx, ty)
        except Exception:
            pass
        if animate:
            self._sleep(0.06)
        self._send_mouse_click(bool(double_click))
        return {
            "ok": True,
            "status": "ok",
            "message": "double_clicked" if double_click else "clicked",
            "clicked_px": [tx, ty],
        }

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
