"""Native Windows floating pet / Siri HUD shell powered by pywebview (Edge WebView2).

Features:
- Frameless, topmost, draggable, resizable window centered around the Spinning Atom Orb.
- `WDA_EXCLUDEFROMCAPTURE` screenshot stealth so BobPilot's own captures never see the HUD.
- Windows 11 rounded corners + soft alpha glass feel.
- Global `Alt+Space` toggle hotkey (pure Win32 RegisterHotKey).
- Geometry clamp helpers decoupled from live GUI for fast unit testing.
"""

from __future__ import annotations

import contextlib
import ctypes
import os
import sys
import threading
import time
from collections.abc import Callable
from dataclasses import dataclass
from typing import Any

COMPACT_HEIGHT = 158
WORKING_HEIGHT = 212
DEFAULT_WIDTH = 400
DEFAULT_EXPANDED_HEIGHT = 440

_WDA_NONE = 0x00000000
_WDA_EXCLUDEFROMCAPTURE = 0x00000011
_MOD_ALT = 0x0001
_MOD_NOREPEAT = 0x4000
_VK_SPACE = 0x20
_WM_HOTKEY = 0x0312
_WM_QUIT = 0x0012
_ACTIVE_HUD_HWND: int = 0


@contextlib.contextmanager
def stealth_hud_for_capture():
    """Temporarily exclude the floating HUD from BobPilot's own AI screenshots only.

    Leaving WDA_NONE active at rest lets users take normal Windows screenshots of the pet.
    """
    hwnd = _ACTIVE_HUD_HWND
    if sys.platform != "win32" or not hwnd:
        yield
        return
    user32 = ctypes.windll.user32
    applied = False
    try:
        user32.SetWindowDisplayAffinity.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
        user32.SetWindowDisplayAffinity.restype = ctypes.c_bool
        applied = bool(user32.SetWindowDisplayAffinity(ctypes.c_void_p(int(hwnd)), _WDA_EXCLUDEFROMCAPTURE))
    except Exception:
        pass
    try:
        yield
    finally:
        if applied:
            try:
                user32.SetWindowDisplayAffinity(ctypes.c_void_p(int(hwnd)), _WDA_NONE)
            except Exception:
                pass


@dataclass(frozen=True)
class HudWindowPrefs:
    x: int | None = None
    y: int | None = None
    width: int = DEFAULT_WIDTH
    expanded_height: int = DEFAULT_EXPANDED_HEIGHT
    theme: str = "auto"
    lang: str = "zh"
    control_mode: str = "copilot"
    resource_mode: str = "balanced"
    browser_mode: str = "auto"
    wechat_mode: str = "readonly"

    def to_dict(self) -> dict[str, Any]:
        return {
            "x": self.x,
            "y": self.y,
            "width": self.width,
            "expanded_height": self.expanded_height,
            "theme": self.theme,
            "lang": self.lang,
            "control_mode": self.control_mode,
            "resource_mode": self.resource_mode,
            "browser_mode": self.browser_mode,
            "wechat_mode": self.wechat_mode,
        }


def clamp_prefs(raw: dict[str, Any] | None) -> HudWindowPrefs:
    """Validate and clamp persisted HUD preferences safely."""
    data = raw if isinstance(raw, dict) else {}

    def _opt_int(val: Any) -> int | None:
        if val is None or val == "":
            return None
        try:
            return int(val)
        except (TypeError, ValueError):
            return None

    try:
        width = int(data.get("width", DEFAULT_WIDTH))
    except (TypeError, ValueError):
        width = DEFAULT_WIDTH
    width = max(340, min(760, width))

    try:
        expanded_h = int(data.get("expanded_height", DEFAULT_EXPANDED_HEIGHT))
    except (TypeError, ValueError):
        expanded_h = DEFAULT_EXPANDED_HEIGHT
    expanded_h = max(260, min(720, expanded_h))

    theme = str(data.get("theme", "auto")).lower()
    if theme not in {"auto", "light", "dark"}:
        theme = "auto"
    lang = str(data.get("lang", "zh")).lower()
    if lang not in {"zh", "en"}:
        lang = "zh"
    control_mode = str(data.get("control_mode", "copilot")).lower()
    if control_mode not in {"observe", "tutor", "copilot", "auto"}:
        control_mode = "copilot"
    resource_mode = str(data.get("resource_mode", "balanced")).lower()
    if resource_mode not in {"eco", "balanced", "live"}:
        resource_mode = "balanced"
    browser_mode = str(data.get("browser_mode", "auto")).lower()
    if browser_mode not in {"auto", "user_edge", "cdp_edge", "isolated"}:
        browser_mode = "auto"
    wechat_mode = str(data.get("wechat_mode", "readonly")).lower()
    if wechat_mode not in {"readonly", "draft_assist", "interactive_confirm"}:
        wechat_mode = "readonly"

    return HudWindowPrefs(
        x=_opt_int(data.get("x")),
        y=_opt_int(data.get("y")),
        width=width,
        expanded_height=expanded_h,
        theme=theme,
        lang=lang,
        control_mode=control_mode,
        resource_mode=resource_mode,
        browser_mode=browser_mode,
        wechat_mode=wechat_mode,
    )


def compute_clamped_geometry(
    x: int | None,
    y: int | None,
    width: int,
    height: int,
    screen_w: int,
    screen_h: int,
    *,
    margin: int = 16,
) -> tuple[int, int, int, int]:
    """Clamp window geometry inside screen bounds; nudge upward when expanding near bottom."""
    sw = max(400, int(screen_w))
    sh = max(300, int(screen_h))
    w = max(340, min(sw - margin * 2, int(width)))
    h = max(COMPACT_HEIGHT, min(sh - margin * 2, int(height)))

    if x is None:
        nx = sw - w - 36
    else:
        nx = int(x)
    if y is None:
        ny = max(margin, sh - h - 90)
    else:
        ny = int(y)

    nx = max(margin, min(sw - w - margin, nx))
    ny = max(margin, min(sh - h - margin, ny))
    return nx, ny, w, h


def _get_logical_screen_size() -> tuple[int, int]:
    """Return primary screen size in LOGICAL pixels (never trust webview.screens under DPIv2)."""
    if sys.platform != "win32":
        try:
            import webview

            screens = getattr(webview, "screens", None) or []
            if screens:
                return int(screens[0].width), int(screens[0].height)
        except Exception:
            pass
        return 1920, 1080
    user32 = ctypes.windll.user32
    phys_w = int(user32.GetSystemMetrics(0) or 1920)
    phys_h = int(user32.GetSystemMetrics(1) or 1080)
    scale = 1.0
    try:
        dpi = int(user32.GetDpiForSystem() or 96)
        if dpi > 96:
            scale = dpi / 96.0
    except Exception:
        pass
    return max(400, int(round(phys_w / scale))), max(300, int(round(phys_h / scale)))


def ensure_hwnd_on_screen(hwnd: int, *, margin: int = 24) -> bool:
    """Belt-and-suspenders physical Win32 bounds check guaranteeing the HUD is visible on screen."""
    if sys.platform != "win32" or not hwnd:
        return False
    target = int(hwnd)
    user32 = ctypes.windll.user32

    class _RECT(ctypes.Structure):
        _fields_ = [
            ("left", ctypes.c_long),
            ("top", ctypes.c_long),
            ("right", ctypes.c_long),
            ("bottom", ctypes.c_long),
        ]

    rect = _RECT()
    if not user32.GetWindowRect(target, ctypes.byref(rect)):
        return False
    phys_w = int(user32.GetSystemMetrics(0) or 1920)
    phys_h = int(user32.GetSystemMetrics(1) or 1080)
    w = max(1, int(rect.right - rect.left))
    h = max(1, int(rect.bottom - rect.top))
    if rect.left >= 0 and rect.top >= 0 and rect.right <= phys_w and rect.bottom <= phys_h:
        return False
    nx = max(margin, min(max(margin, phys_w - w - margin), int(rect.left)))
    ny = max(margin, min(max(margin, phys_h - h - margin), int(rect.top)))
    # HWND_TOPMOST = -1, SWP_NOSIZE = 0x0001, SWP_SHOWWINDOW = 0x0040
    user32.SetWindowPos(ctypes.c_void_p(target), ctypes.c_void_p(-1), nx, ny, 0, 0, 0x0001 | 0x0040)
    return True


def apply_hud_window_styles(hwnd: int, *, form: Any = None) -> dict[str, bool]:
    """Enable true per-pixel alpha transparency over desktop wallpaper for Edge WebView2."""
    result = {"dwm_glass": False, "form_black_bg": False}
    if sys.platform != "win32" or not hwnd:
        return result
    target = int(hwnd)
    if form is not None:
        try:
            from System.Drawing import Color  # type: ignore[import-not-found]

            if getattr(form, "InvokeRequired", False):
                from System import Action  # type: ignore[import-not-found]

                def _set_bg() -> None:
                    form.BackColor = Color.Black

                form.BeginInvoke(Action(_set_bg))
            else:
                form.BackColor = Color.Black
            result["form_black_bg"] = True
        except Exception:
            pass
    try:
        class _MARGINS(ctypes.Structure):
            _fields_ = [
                ("cxLeftWidth", ctypes.c_int),
                ("cxRightWidth", ctypes.c_int),
                ("cyTopHeight", ctypes.c_int),
                ("cyBottomHeight", ctypes.c_int),
            ]

        margins = _MARGINS(-1, -1, -1, -1)
        hr = ctypes.windll.dwmapi.DwmExtendFrameIntoClientArea(
            ctypes.c_void_p(target),
            ctypes.byref(margins),
        )
        result["dwm_glass"] = (int(hr) == 0)
    except Exception:
        pass
    return result


def _find_hud_hwnd(title: str = "BobPilot HUD") -> int:
    if sys.platform != "win32":
        return 0
    user32 = ctypes.windll.user32
    return int(user32.FindWindowW(None, title) or 0)


class GlobalHotkeyListener:
    """Global Alt+Space hotkey listener on a lightweight Win32 message thread."""

    def __init__(self, callback: Callable[[], None], *, hotkey_id: int = 1) -> None:
        self._callback = callback
        self._hotkey_id = int(hotkey_id)
        self._thread: threading.Thread | None = None
        self._thread_id: int = 0
        self._stop_event = threading.Event()

    def start(self) -> None:
        if sys.platform != "win32" or self._thread is not None:
            return
        self._thread = threading.Thread(target=self._run, daemon=True, name="bobpilot-hotkey")
        self._thread.start()

    def stop(self) -> None:
        self._stop_event.set()
        if sys.platform == "win32" and self._thread_id:
            try:
                ctypes.windll.user32.PostThreadMessageW(self._thread_id, _WM_QUIT, 0, 0)
            except Exception:
                pass

    def _run(self) -> None:
        user32 = ctypes.windll.user32
        kernel32 = ctypes.windll.kernel32
        self._thread_id = int(kernel32.GetCurrentThreadId())
        if not user32.RegisterHotKey(None, self._hotkey_id, _MOD_ALT | _MOD_NOREPEAT, _VK_SPACE):
            return

        class _POINT(ctypes.Structure):
            _fields_ = [("x", ctypes.c_long), ("y", ctypes.c_long)]

        class _MSG(ctypes.Structure):
            _fields_ = [
                ("hwnd", ctypes.c_void_p),
                ("message", ctypes.c_uint),
                ("wParam", ctypes.c_size_t),
                ("lParam", ctypes.c_ssize_t),
                ("time", ctypes.c_uint32),
                ("pt", _POINT),
            ]

        msg = _MSG()
        try:
            while not self._stop_event.is_set():
                ret = int(user32.GetMessageW(ctypes.byref(msg), None, 0, 0))
                if ret <= 0:
                    break
                if int(msg.message) == _WM_HOTKEY and int(msg.wParam) == self._hotkey_id:
                    try:
                        self._callback()
                    except Exception:
                        pass
        finally:
            try:
                user32.UnregisterHotKey(None, self._hotkey_id)
            except Exception:
                pass


def sample_backdrop_luma(hwnd: int, *, offset_px: int = 10) -> float | None:
    """Sample average relative luminance (0..1) from a tiny 16x16 strip outside the HUD via mss."""
    if sys.platform != "win32" or not hwnd:
        return None
    target = int(hwnd)
    user32 = ctypes.windll.user32

    class _RECT(ctypes.Structure):
        _fields_ = [
            ("left", ctypes.c_long),
            ("top", ctypes.c_long),
            ("right", ctypes.c_long),
            ("bottom", ctypes.c_long),
        ]

    rect = _RECT()
    if not user32.GetWindowRect(ctypes.c_void_p(target), ctypes.byref(rect)):
        return None
    sw = max(16, int(user32.GetSystemMetrics(0) or 1920))
    sh = max(16, int(user32.GetSystemMetrics(1) or 1080))
    l, t, r, b = int(rect.left), int(rect.top), int(rect.right), int(rect.bottom)
    size = 16
    pad = max(4, int(offset_px))
    mx = (l + r) // 2 - size // 2
    sy = t - pad - size if t - pad - size >= 0 else b + pad
    sx = max(0, min(sw - size, mx))
    sy = max(0, min(sh - size, sy))
    try:
        import mss

        with mss.mss() as sct:
            raw = sct.grab({"left": sx, "top": sy, "width": size, "height": size})
            buf = raw.bgra
            if not buf or len(buf) < 4:
                return None
            total = 0.0
            pixels = len(buf) // 4
            for i in range(0, pixels * 4, 4):
                blue = buf[i]
                green = buf[i + 1]
                red = buf[i + 2]
                total += (0.299 * red + 0.587 * green + 0.114 * blue) / 255.0
            return total / pixels
    except Exception:
        return None


class HudWindowBridge:
    """JS-callable API exposed inside hud.html as `window.pywebview.api`."""

    def __init__(
        self,
        *,
        prefs_getter: Callable[[], dict[str, Any]],
        prefs_saver: Callable[[dict[str, Any]], None],
        open_full_fn: Callable[[], None],
        open_settings_fn: Callable[[], None] | None = None,
    ) -> None:
        self._window: Any = None
        self._mode: str = "compact"
        self._hidden: bool = False
        self._prefs_getter = prefs_getter
        self._prefs_saver = prefs_saver
        self._open_full_fn = open_full_fn
        self._open_settings_fn = open_settings_fn or open_full_fn
        self._luma_lock = threading.Lock()
        self._cached_luma: float | None = None
        self._luma_updated_at: float = 0.0
        self._luma_inflight: bool = False
        self._geom_lock = threading.Lock()
        self._geom_timer: threading.Timer | None = None
        self._pending_geom: dict[str, int] = {}

    def attach(self, window: Any) -> None:
        self._window = window

    def _current_prefs(self) -> HudWindowPrefs:
        return clamp_prefs(self._prefs_getter())

    def set_mode(self, mode: str) -> dict[str, Any]:
        clean = str(mode or "compact").lower()
        if clean not in {"compact", "working", "expanded"}:
            clean = "compact"
        self._mode = clean
        if self._window is None:
            return {"ok": False, "mode": clean}
        prefs = self._current_prefs()
        target_h = (
            COMPACT_HEIGHT
            if clean == "compact"
            else WORKING_HEIGHT
            if clean == "working"
            else prefs.expanded_height
        )
        sw, sh = _get_logical_screen_size()
        try:
            cur_x = int(self._window.x)
            cur_y = int(self._window.y)
            cur_w = int(self._window.width)
        except Exception:
            cur_x, cur_y, cur_w = prefs.x, prefs.y, prefs.width
        nx, ny, nw, nh = compute_clamped_geometry(cur_x, cur_y, cur_w, target_h, sw, sh)
        try:
            self._window.resize(nw, nh)
            self._window.move(nx, ny)
        except Exception:
            return {"ok": False, "mode": clean}
        hwnd = _find_hud_hwnd("BobPilot HUD")
        if hwnd:
            ensure_hwnd_on_screen(hwnd)
        return {"ok": True, "mode": clean, "geometry": [nx, ny, nw, nh]}

    def open_full_window(self) -> dict[str, bool]:
        self._open_full_fn()
        return {"ok": True}

    def open_settings_window(self) -> dict[str, bool]:
        self._open_settings_fn()
        return {"ok": True}

    def schedule_luma_refresh(self, *, delay_s: float = 0.0) -> None:
        with self._luma_lock:
            if self._luma_inflight:
                return
            self._luma_inflight = True

        def _worker() -> None:
            try:
                if delay_s > 0:
                    time.sleep(delay_s)
                hwnd = _ACTIVE_HUD_HWND or _find_hud_hwnd("BobPilot HUD")
                val = sample_backdrop_luma(hwnd) if hwnd else None
                with self._luma_lock:
                    if val is not None:
                        self._cached_luma = val
                        self._luma_updated_at = time.monotonic()
            except Exception:
                pass
            finally:
                with self._luma_lock:
                    self._luma_inflight = False

        threading.Thread(target=_worker, daemon=True, name="bobpilot-luma-probe").start()

    def probe_backdrop_luma(self) -> dict[str, Any]:
        """Strictly non-blocking cached backdrop luminance probe (<1ms)."""
        with self._luma_lock:
            val = self._cached_luma
            updated_at = self._luma_updated_at
        if _ACTIVE_HUD_HWND and (val is None or (time.monotonic() - updated_at) > 5.0):
            self.schedule_luma_refresh()
        if val is None:
            return {"ok": False, "luma": None, "suggested_theme": None}
        return {
            "ok": True,
            "luma": round(val, 3),
            "suggested_theme": "dark" if val < 0.48 else "light",
        }

    def schedule_save_geometry(
        self,
        *,
        x: Any = None,
        y: Any = None,
        width: Any = None,
        height: Any = None,
        delay_s: float = 0.45,
    ) -> None:
        patch: dict[str, int] = {}
        for key, raw in (("x", x), ("y", y), ("width", width), ("height", height)):
            if raw is None or isinstance(raw, bool):
                continue
            try:
                patch[key] = int(raw)
            except (TypeError, ValueError):
                continue
        if not patch:
            return
        with self._geom_lock:
            self._pending_geom.update(patch)
            if self._geom_timer is not None:
                self._geom_timer.cancel()
            timer = threading.Timer(delay_s, self._flush_pending_geometry)
            timer.daemon = True
            self._geom_timer = timer
            timer.start()

    def _flush_pending_geometry(self) -> None:
        with self._geom_lock:
            self._geom_timer = None
            raw = dict(self._pending_geom)
            self._pending_geom.clear()
        if not raw:
            return
        patch: dict[str, Any] = {}
        for key in ("x", "y", "width"):
            if key in raw:
                patch[key] = raw[key]
        if "height" in raw and self._mode == "expanded":
            patch["expanded_height"] = raw["height"]
        if not patch:
            return
        try:
            self._prefs_saver(patch)
        except Exception:
            pass

    def cancel_timers(self) -> None:
        with self._geom_lock:
            if self._geom_timer is not None:
                self._geom_timer.cancel()
                self._geom_timer = None
            self._pending_geom.clear()

    def close_app(self) -> dict[str, bool]:
        self.cancel_timers()
        self.save_geometry()
        if self._window is not None:
            try:
                self._window.destroy()
            except Exception:
                return {"ok": False}
        return {"ok": True}

    def toggle_visibility(self) -> dict[str, Any]:
        if self._window is None:
            return {"ok": False}
        try:
            if self._hidden:
                self._window.show()
                self._hidden = False
            else:
                self._window.hide()
                self._hidden = True
            return {"ok": True, "hidden": self._hidden}
        except Exception:
            return {"ok": False}

    def save_geometry(self) -> dict[str, bool]:
        if self._window is None:
            return {"ok": False}
        try:
            patch: dict[str, Any] = {
                "x": int(self._window.x),
                "y": int(self._window.y),
                "width": int(self._window.width),
            }
            if self._mode == "expanded":
                patch["expanded_height"] = int(self._window.height)
            self._prefs_saver(patch)
            return {"ok": True}
        except Exception:
            return {"ok": False}


def launch_hud_window(
    url: str,
    *,
    full_url: str,
    prefs_getter: Callable[[], dict[str, Any]],
    prefs_saver: Callable[[dict[str, Any]], None],
    open_full_fn: Callable[[str], None],
    title: str = "BobPilot HUD",
) -> bool:
    """Launch the frameless topmost Spinning Atom Orb HUD. Returns False if pywebview unavailable."""
    try:
        import webview
    except Exception:
        return False

    prefs = clamp_prefs(prefs_getter())
    sw, sh = _get_logical_screen_size()
    x, y, w, h = compute_clamped_geometry(prefs.x, prefs.y, prefs.width, COMPACT_HEIGHT, sw, sh)
    bridge = HudWindowBridge(
        prefs_getter=prefs_getter,
        prefs_saver=prefs_saver,
        open_full_fn=lambda: open_full_fn(full_url),
        open_settings_fn=lambda: open_full_fn(f"{full_url}?settings=1"),
    )

    os.environ["WEBVIEW2_DEFAULT_BACKGROUND_COLOR"] = "0"
    try:
        win = webview.create_window(
            title,
            url=url,
            js_api=bridge,
            width=w,
            height=h,
            x=x,
            y=y,
            frameless=True,
            easy_drag=False,
            transparent=True,
            shadow=False,
            on_top=True,
            resizable=True,
            min_size=(340, COMPACT_HEIGHT),
        )
    except Exception:
        return False

    bridge.attach(win)
    hotkey = GlobalHotkeyListener(bridge.toggle_visibility)
    styled_hwnd = 0

    def _apply_native() -> None:
        global _ACTIVE_HUD_HWND
        nonlocal styled_hwnd
        hwnd = _find_hud_hwnd(title)
        if not hwnd:
            return
        _ACTIVE_HUD_HWND = hwnd
        if hwnd == styled_hwnd:
            return
        styled_hwnd = hwnd
        form = None
        try:
            from webview.platforms import winforms

            form = winforms.BrowserView.instances.get(win.uid)
        except Exception:
            pass
        apply_hud_window_styles(hwnd, form=form)
        ensure_hwnd_on_screen(hwnd)

    def _on_shown() -> None:
        _apply_native()
        hotkey.start()
        bridge.schedule_luma_refresh(delay_s=0.6)

    def _on_loaded() -> None:
        _apply_native()

    def _on_moved(x: Any = None, y: Any = None) -> None:
        bridge.schedule_save_geometry(x=x, y=y)

    def _on_resized(width: Any = None, height: Any = None) -> None:
        bridge.schedule_save_geometry(width=width, height=height)

    try:
        win.events.shown += _on_shown
        win.events.loaded += _on_loaded
        win.events.moved += _on_moved
        win.events.resized += _on_resized
    except Exception:
        pass

    try:
        webview.start(gui="edgechromium" if sys.platform == "win32" else None)
    finally:
        global _ACTIVE_HUD_HWND
        bridge.cancel_timers()
        _ACTIVE_HUD_HWND = 0
        hotkey.stop()
        try:
            bridge.save_geometry()
        except Exception:
            pass
    return True
