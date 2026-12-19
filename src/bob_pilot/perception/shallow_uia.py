"""Isolated shallow Windows UIA helper (strictly bounded, BP-D-005).

Rules:
- Permanently refuses WeChat (`wechat.exe`, `weixin.exe`), Feishu (`feishu.exe`, `lark.exe`),
  and any ActionGate privacy-blacklisted process/window BEFORE spawning a worker.
- Runs UIA inside a short-lived child subprocess so hanging COM trees are killed on timeout.
- Hard caps: `max_depth <= 2`, `max_controls <= 25`, `timeout_s <= 3.0`.
- Password controls (`IsPassword=True`) have values redacted to `[REDACTED_PASSWORD]`.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Any

from bob_pilot.security.policy import ActionGate, ActionRequest

MAX_ALLOWED_DEPTH = 2
MAX_ALLOWED_CONTROLS = 25
MAX_ALLOWED_TIMEOUT_S = 3.0


@dataclass(frozen=True)
class ShallowControl:
    name: str
    control_type: str
    bbox: tuple[int, int, int, int]
    is_password: bool = False
    value: str = ""


@dataclass(frozen=True)
class ShallowUiaResult:
    ok: bool
    status: str
    message: str
    controls: list[ShallowControl] = field(default_factory=list)


def _clamp_limits(max_depth: int, max_controls: int, timeout_s: float) -> tuple[int, int, float]:
    d = max(1, min(MAX_ALLOWED_DEPTH, int(max_depth)))
    c = max(1, min(MAX_ALLOWED_CONTROLS, int(max_controls)))
    t = max(0.2, min(MAX_ALLOWED_TIMEOUT_S, float(timeout_s)))
    return d, c, t


def _default_worker_runner(
    hwnd: int,
    max_depth: int,
    max_controls: int,
    timeout_s: float,
) -> dict[str, Any]:
    cmd = [
        sys.executable,
        "-X",
        "utf8",
        "-m",
        "bob_pilot.perception.shallow_uia",
        "--worker",
        "--hwnd",
        str(int(hwnd)),
        "--max-depth",
        str(int(max_depth)),
        "--max-controls",
        str(int(max_controls)),
    ]
    proc = subprocess.run(
        cmd,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=timeout_s,
    )
    if proc.returncode != 0:
        return {"ok": False, "status": "worker_error", "message": proc.stderr.strip() or "uia_worker_failed"}
    return json.loads(proc.stdout)


def query_shallow_controls(
    *,
    hwnd: int,
    process_name: str,
    window_title: str = "",
    max_depth: int = 2,
    max_controls: int = 20,
    timeout_s: float = 2.0,
    action_gate: ActionGate | None = None,
    runner: Callable[[int, int, int, float], dict[str, Any]] = _default_worker_runner,
) -> ShallowUiaResult:
    """Safely query a bounded shallow slice of controls from a non-IM, non-blacklisted window."""
    if hwnd <= 0 or not process_name:
        return ShallowUiaResult(ok=False, status="denied", message="Valid hwnd and process_name required")

    gate = action_gate or ActionGate()
    decision = gate.evaluate(
        ActionRequest(
            channel="desktop",
            action="read_ui_tree",
            origin_or_process=process_name,
            window_title=window_title,
        )
    )
    if not decision.allowed:
        return ShallowUiaResult(ok=False, status="denied", message=decision.reason)

    d, c, t = _clamp_limits(max_depth, max_controls, timeout_s)
    try:
        raw = runner(int(hwnd), d, c, t)
    except subprocess.TimeoutExpired:
        return ShallowUiaResult(ok=False, status="timeout", message=f"UIA worker killed after {t:.1f}s")
    except Exception as exc:
        return ShallowUiaResult(ok=False, status="error", message=str(exc))

    if not raw.get("ok"):
        return ShallowUiaResult(
            ok=False,
            status=str(raw.get("status", "worker_error")),
            message=str(raw.get("message", "UIA query failed")),
        )

    controls: list[ShallowControl] = []
    for item in raw.get("controls", [])[:c]:
        is_pw = bool(item.get("is_password", False))
        bbox_raw = item.get("bbox", [0, 0, 0, 0])
        bbox = (int(bbox_raw[0]), int(bbox_raw[1]), int(bbox_raw[2]), int(bbox_raw[3]))
        controls.append(
            ShallowControl(
                name=str(item.get("name", ""))[:80],
                control_type=str(item.get("control_type", "")),
                bbox=bbox,
                is_password=is_pw,
                value="[REDACTED_PASSWORD]" if is_pw else str(item.get("value", ""))[:80],
            )
        )
    return ShallowUiaResult(ok=True, status="ok", message="ok", controls=controls)


def _probe_hwnd_identity(hwnd: int) -> tuple[str, str, bool]:
    """Resolve real (process_name, window_title, is_elevated) from HWND via Win32. Fail-closed."""
    if sys.platform != "win32" or hwnd <= 0:
        return "", "", True
    import ctypes
    from ctypes import wintypes

    user32 = ctypes.WinDLL("user32", use_last_error=True)
    user32.GetWindowTextLengthW.argtypes = [wintypes.HWND]
    user32.GetWindowTextLengthW.restype = ctypes.c_int
    user32.GetWindowTextW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
    user32.GetWindowTextW.restype = ctypes.c_int
    user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
    user32.GetWindowThreadProcessId.restype = wintypes.DWORD

    title_len = int(user32.GetWindowTextLengthW(hwnd))
    title = ""
    if title_len > 0:
        buf = ctypes.create_unicode_buffer(title_len + 1)
        user32.GetWindowTextW(hwnd, buf, title_len + 1)
        title = buf.value.strip()

    pid = wintypes.DWORD(0)
    user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    from bob_pilot.host.safety import _query_process_name_and_elevation

    proc_name, is_elevated = _query_process_name_and_elevation(int(pid.value))
    return proc_name, title, is_elevated


def _run_worker(hwnd: int, max_depth: int, max_controls: int) -> int:
    """Short-lived subprocess entrypoint executing independently gated bounded UIA read."""
    try:
        # Independently verify real HWND owner & enforce ActionGate before touching UIA.
        real_proc, real_title, is_elevated = _probe_hwnd_identity(int(hwnd))
        if is_elevated or not real_proc:
            print(json.dumps({"ok": False, "status": "denied", "message": "Target window is elevated or unverifiable"}))
            return 0
        decision = ActionGate().evaluate(
            ActionRequest(
                channel="desktop",
                action="read_ui_tree",
                origin_or_process=real_proc,
                window_title=real_title,
            )
        )
        if not decision.allowed:
            print(json.dumps({"ok": False, "status": "denied", "message": decision.reason}, ensure_ascii=False))
            return 0

        import uiautomation as auto

        root = auto.ControlFromHandle(int(hwnd))
        if root is None:
            print(json.dumps({"ok": False, "status": "not_found", "message": "ControlFromHandle returned None"}))
            return 0

        results: list[dict[str, Any]] = []

        def _walk(ctrl: Any, depth: int) -> None:
            if len(results) >= max_controls or depth > max_depth:
                return
            try:
                rect = ctrl.BoundingRectangle
                is_pw = bool(getattr(ctrl, "IsPassword", False))
                name = "[REDACTED_PASSWORD]" if is_pw else str(getattr(ctrl, "Name", "") or "")[:80]
                val = "[REDACTED_PASSWORD]" if is_pw else ""
                results.append(
                    {
                        "name": name,
                        "control_type": str(getattr(ctrl, "ControlTypeName", "") or ""),
                        "bbox": [int(rect.left), int(rect.top), int(rect.right), int(rect.bottom)],
                        "is_password": is_pw,
                        "value": val,
                    }
                )
                if depth < max_depth:
                    for child in ctrl.GetChildren():
                        if len(results) >= max_controls:
                            break
                        _walk(child, depth + 1)
            except Exception:
                return

        _walk(root, 0)
        print(json.dumps({"ok": True, "controls": results}, ensure_ascii=False))
        return 0
    except Exception as exc:
        print(json.dumps({"ok": False, "status": "worker_error", "message": str(exc)}, ensure_ascii=False))
        return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Bounded isolated shallow UIA worker.")
    parser.add_argument("--worker", action="store_true")
    parser.add_argument("--hwnd", type=int, default=0)
    parser.add_argument("--max-depth", type=int, default=2)
    parser.add_argument("--max-controls", type=int, default=20)
    args = parser.parse_args(argv)
    if args.worker:
        return _run_worker(args.hwnd, min(MAX_ALLOWED_DEPTH, args.max_depth), min(MAX_ALLOWED_CONTROLS, args.max_controls))
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
