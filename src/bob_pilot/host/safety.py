"""Dual-track focus locks and emergency kill switch for BobPilot."""

from __future__ import annotations

import contextlib
import ctypes
import json
import os
import sys
import tempfile
import threading
import time
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path
from urllib.parse import urlparse


class EmergencyStopError(RuntimeError):
    """Raised whenever an action is attempted while the kill switch is active."""


class FocusLostError(RuntimeError):
    """Raised when the target Web page/origin or Desktop HWND/PID shifted unexpectedly."""


class DesktopBusyError(RuntimeError):
    """Raised when another BobPilot task/process currently holds physical desktop control."""


class DesktopWriterLock:
    """Non-blocking cross-process single-writer lock for physical desktop mouse/keyboard actions."""

    def __init__(self, lock_path: Path) -> None:
        self.lock_path = Path(lock_path)
        self._thread_lock = threading.Lock()

    @contextlib.contextmanager
    def acquire(self, owner: str = ""):
        if not self._thread_lock.acquire(blocking=False):
            raise DesktopBusyError("Another local task is currently controlling the desktop")
        self.lock_path.parent.mkdir(parents=True, exist_ok=True)
        fh = open(self.lock_path, "a+b")
        locked = False
        try:
            fh.seek(0, os.SEEK_END)
            if fh.tell() == 0:
                fh.write(b" ")
                fh.flush()
            fh.seek(0)
            try:
                if sys.platform == "win32":
                    import msvcrt

                    msvcrt.locking(fh.fileno(), msvcrt.LK_NBLCK, 1)
                else:
                    import fcntl

                    fcntl.flock(fh.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
                locked = True
            except OSError as exc:
                raise DesktopBusyError("Another BobPilot process is currently controlling the desktop") from exc

            meta = json.dumps(
                {"owner": str(owner or "")[:64], "pid": os.getpid(), "ts": time.time()},
                ensure_ascii=False,
            ).encode("utf-8")
            fh.seek(1)
            fh.truncate(1)
            fh.write(meta)
            fh.flush()
            yield
        finally:
            if locked:
                try:
                    fh.seek(0)
                    if sys.platform == "win32":
                        import msvcrt

                        msvcrt.locking(fh.fileno(), msvcrt.LK_UNLCK, 1)
                    else:
                        import fcntl

                        fcntl.flock(fh.fileno(), fcntl.LOCK_UN)
                except OSError:
                    pass
            try:
                fh.close()
            finally:
                self._thread_lock.release()


@dataclass(frozen=True)
class ForegroundWindowInfo:
    """Minimal snapshot of the active foreground desktop window."""

    hwnd: int
    pid: int
    process_name: str = ""
    is_elevated: bool = False


class DoubleEscDetector:
    """Pure state machine detecting a double Escape press inside a short window."""

    def __init__(self, window_ms: int = 400) -> None:
        self.window_s = window_ms / 1000.0
        self._last_press_at: float | None = None

    def register_esc(self, now: float | None = None) -> bool:
        ts = time.monotonic() if now is None else now
        if self._last_press_at is not None and (ts - self._last_press_at) <= self.window_s:
            self._last_press_at = None
            return True
        self._last_press_at = ts
        return False


class KillSwitch:
    """Thread-safe emergency stop (<1ms in-process, optional cross-process file sync)."""

    def __init__(self, state_path: Path | None = None) -> None:
        self._event = threading.Event()
        self._lock = threading.Lock()
        self._reason: str = ""
        self._triggered_at: float | None = None
        self._state_path: Path | None = Path(state_path) if state_path is not None else None
        if self._state_path is not None:
            with self._lock:
                self._sync_from_disk()

    def _sync_from_disk(self) -> None:
        if self._state_path is None or not self._state_path.exists():
            return
        try:
            data = json.loads(self._state_path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            return
        if not isinstance(data, dict) or "triggered" not in data:
            return
        if bool(data["triggered"]):
            self._reason = str(data.get("reason") or "emergency_stop")
            self._event.set()
        else:
            self._event.clear()
            self._reason = ""
            self._triggered_at = None

    def _persist_to_disk(self, triggered: bool, reason: str) -> None:
        if self._state_path is None:
            return
        self._state_path.parent.mkdir(parents=True, exist_ok=True)
        payload = json.dumps(
            {
                "triggered": bool(triggered),
                "reason": str(reason),
                "updated_at": time.time(),
            },
            ensure_ascii=False,
        )
        fd, tmp_name = tempfile.mkstemp(prefix=".kill_switch_", suffix=".tmp", dir=str(self._state_path.parent))
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as fh:
                fh.write(payload)
            os.replace(tmp_name, self._state_path)
        except Exception:
            try:
                os.unlink(tmp_name)
            except OSError:
                pass
            raise

    @property
    def is_triggered(self) -> bool:
        with self._lock:
            self._sync_from_disk()
            return self._event.is_set()

    @property
    def reason(self) -> str:
        with self._lock:
            self._sync_from_disk()
            return self._reason

    def trigger(self, reason: str = "manual_emergency_stop") -> None:
        with self._lock:
            self._reason = reason
            self._triggered_at = time.monotonic()
            self._event.set()
            self._persist_to_disk(True, self._reason)

    def reset(self) -> None:
        with self._lock:
            self._event.clear()
            self._reason = ""
            self._triggered_at = None
            self._persist_to_disk(False, "")

    def assert_active(self) -> None:
        with self._lock:
            self._sync_from_disk()
            if self._event.is_set():
                raise EmergencyStopError(f"Emergency stop active: {self._reason or 'triggered'}")

    def status(self) -> dict[str, object]:
        with self._lock:
            self._sync_from_disk()
            return {
                "triggered": self._event.is_set(),
                "reason": self._reason,
            }


def extract_origin(url: str) -> str:
    """Normalize URL to scheme://netloc origin."""
    parsed = urlparse(url)
    if not parsed.scheme or not parsed.netloc:
        return ""
    return f"{parsed.scheme.lower()}://{parsed.netloc.lower()}"


@dataclass
class WebFocusLock:
    """Pins a browser action to a specific context, page, and origin."""

    context_id: str
    page_id: str
    expected_origin: str

    def verify(self, *, current_context_id: str, current_page_id: str, current_url: str) -> None:
        if current_context_id != self.context_id:
            raise FocusLostError(
                f"Web context drifted: expected={self.context_id} actual={current_context_id}"
            )
        if current_page_id != self.page_id:
            raise FocusLostError(
                f"Web page drifted: expected={self.page_id} actual={current_page_id}"
            )
        actual_origin = extract_origin(current_url)
        if self.expected_origin and actual_origin != self.expected_origin.lower():
            raise FocusLostError(
                f"Web origin drifted: expected={self.expected_origin} actual={actual_origin or current_url}"
            )


_PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
_TOKEN_QUERY = 0x0008
_TOKEN_ELEVATION_CLASS = 20
_ERROR_ACCESS_DENIED = 5


def _query_process_name_and_elevation(pid: int) -> tuple[str, bool]:
    """Win32 process basename & elevation probe using explicit 64-bit HANDLE types. Fail-closed."""
    if sys.platform != "win32" or pid <= 0:
        return "", True

    from ctypes import wintypes

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    advapi32 = ctypes.WinDLL("advapi32", use_last_error=True)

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

    advapi32.OpenProcessToken.argtypes = [
        wintypes.HANDLE,
        wintypes.DWORD,
        ctypes.POINTER(wintypes.HANDLE),
    ]
    advapi32.OpenProcessToken.restype = wintypes.BOOL
    advapi32.GetTokenInformation.argtypes = [
        wintypes.HANDLE,
        ctypes.c_int,
        wintypes.LPVOID,
        wintypes.DWORD,
        ctypes.POINTER(wintypes.DWORD),
    ]
    advapi32.GetTokenInformation.restype = wintypes.BOOL

    proc_handle = kernel32.OpenProcess(_PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not proc_handle:
        # Fail closed on ANY OpenProcess failure (cannot verify identity or elevation).
        return "", True

    process_name = ""
    is_elevated = True
    try:
        buf_len = wintypes.DWORD(512)
        buf = ctypes.create_unicode_buffer(buf_len.value)
        if kernel32.QueryFullProcessImageNameW(proc_handle, 0, buf, ctypes.byref(buf_len)):
            process_name = buf.value.rsplit("\\", 1)[-1]

        token_handle = wintypes.HANDLE()
        if advapi32.OpenProcessToken(proc_handle, _TOKEN_QUERY, ctypes.byref(token_handle)):
            try:
                elevation = wintypes.DWORD(0)
                ret_len = wintypes.DWORD(0)
                ok = advapi32.GetTokenInformation(
                    token_handle,
                    _TOKEN_ELEVATION_CLASS,
                    ctypes.byref(elevation),
                    ctypes.sizeof(elevation),
                    ctypes.byref(ret_len),
                )
                if ok:
                    is_elevated = bool(elevation.value)
            finally:
                kernel32.CloseHandle(token_handle)
    finally:
        kernel32.CloseHandle(proc_handle)

    return process_name, is_elevated


def default_foreground_probe() -> ForegroundWindowInfo:
    """Read-only Win32 foreground window probe with process name and elevation check."""
    if sys.platform != "win32":
        return ForegroundWindowInfo(hwnd=0, pid=0, process_name="")
    user32 = ctypes.windll.user32
    hwnd = int(user32.GetForegroundWindow())
    pid = ctypes.c_ulong(0)
    if hwnd:
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    pid_val = int(pid.value)
    proc_name, is_elevated = _query_process_name_and_elevation(pid_val)
    return ForegroundWindowInfo(hwnd=hwnd, pid=pid_val, process_name=proc_name, is_elevated=is_elevated)


@dataclass
class DesktopFocusLock:
    """Pins a physical desktop action to an explicit HWND/PID foreground window."""

    expected_hwnd: int
    expected_pid: int
    expected_process_name: str = ""

    def verify(
        self,
        *,
        foreground_probe: Callable[[], ForegroundWindowInfo] = default_foreground_probe,
    ) -> None:
        info = foreground_probe()
        if info.is_elevated:
            raise FocusLostError("Foreground window is elevated (UAC/admin); pausing for human handoff")
        if info.hwnd != self.expected_hwnd:
            raise FocusLostError(
                f"Desktop HWND drifted: expected={self.expected_hwnd} actual={info.hwnd}"
            )
        if info.pid != self.expected_pid:
            raise FocusLostError(
                f"Desktop PID drifted: expected={self.expected_pid} actual={info.pid}"
            )
        if self.expected_process_name and (
            not info.process_name
            or info.process_name.lower() != self.expected_process_name.lower()
        ):
            raise FocusLostError(
                f"Desktop process drifted or unverifiable: expected={self.expected_process_name} actual={info.process_name!r}"
            )
