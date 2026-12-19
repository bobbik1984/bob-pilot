"""Zero-dependency Phase 0 environment probe for BobPilot."""

from __future__ import annotations

import argparse
import ctypes
import importlib.util
import json
import os
import platform
import shutil
import sys
from dataclasses import asdict, dataclass, field
from typing import Any

# Win32 constants for virtual desktop geometry and Per-Monitor DPI v2 awareness.
_DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = ctypes.c_void_p(-4)
_SM_XVIRTUALSCREEN = 76
_SM_YVIRTUALSCREEN = 77
_SM_CXVIRTUALSCREEN = 78
_SM_CYVIRTUALSCREEN = 79
_SM_CMONITORS = 80

DEFAULT_CLI_TOOLS: tuple[str, ...] = ("git", "gh", "codex", "agy")
DEFAULT_OPTIONAL_MODULES: tuple[str, ...] = (
    "yaml",
    "pydantic",
    "uiautomation",
    "win32gui",
    "playwright",
    "dxcam",
    "PIL",
    "imagehash",
    "openai",
    "mcp",
    "sounddevice",
    "onnxruntime",
)


@dataclass(frozen=True)
class VirtualDesktopMetrics:
    """Physical pixel bounds across all connected monitors."""

    origin_x: int
    origin_y: int
    width: int
    height: int
    monitor_count: int
    dpi_v2_applied: bool


@dataclass(frozen=True)
class EnvironmentReport:
    """Structured snapshot of the local host environment."""

    os_name: str
    os_release: str
    is_windows: bool
    python_version: str
    python_executable_name: str
    virtual_desktop: VirtualDesktopMetrics | None
    cli_tools: dict[str, bool] = field(default_factory=dict)
    browsers: dict[str, bool] = field(default_factory=dict)
    optional_modules: dict[str, bool] = field(default_factory=dict)
    notes: list[str] = field(default_factory=list)

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


def _probe_browsers() -> dict[str, bool]:
    """Detect installed Chromium-family browsers without hardcoding user-specific paths."""
    result = {
        "msedge": shutil.which("msedge") is not None,
        "chrome": shutil.which("chrome") is not None,
    }
    if sys.platform != "win32":
        return result

    prog_files = [
        os.environ.get("PROGRAMFILES", ""),
        os.environ.get("PROGRAMFILES(X86)", ""),
        os.environ.get("LOCALAPPDATA", ""),
    ]
    edge_rel = os.path.join("Microsoft", "Edge", "Application", "msedge.exe")
    chrome_rel = os.path.join("Google", "Chrome", "Application", "chrome.exe")
    for root in prog_files:
        if not root:
            continue
        if not result["msedge"] and os.path.isfile(os.path.join(root, edge_rel)):
            result["msedge"] = True
        if not result["chrome"] and os.path.isfile(os.path.join(root, chrome_rel)):
            result["chrome"] = True
    return result


def _probe_windows_desktop() -> tuple[VirtualDesktopMetrics | None, list[str]]:
    notes: list[str] = []
    if sys.platform != "win32":
        return None, ["non-Windows host: skipped Win32 DPIv2/virtual-desktop probe"]

    user32 = ctypes.windll.user32
    dpi_applied = False
    try:
        fn = user32.SetProcessDpiAwarenessContext
        fn.argtypes = [ctypes.c_void_p]
        fn.restype = ctypes.c_bool
        dpi_applied = bool(fn(_DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2))
        if not dpi_applied:
            # Error 5 (ACCESS_DENIED) usually means DPI awareness was already set by the host.
            err = ctypes.GetLastError()
            notes.append(f"SetProcessDpiAwarenessContext returned False (last_error={err})")
    except Exception as exc:  # pragma: no cover - defensive Win32 guard
        notes.append(f"DPIv2 probe error: {exc}")

    try:
        metrics = VirtualDesktopMetrics(
            origin_x=int(user32.GetSystemMetrics(_SM_XVIRTUALSCREEN)),
            origin_y=int(user32.GetSystemMetrics(_SM_YVIRTUALSCREEN)),
            width=int(user32.GetSystemMetrics(_SM_CXVIRTUALSCREEN)),
            height=int(user32.GetSystemMetrics(_SM_CYVIRTUALSCREEN)),
            monitor_count=int(user32.GetSystemMetrics(_SM_CMONITORS)),
            dpi_v2_applied=dpi_applied,
        )
        return metrics, notes
    except Exception as exc:  # pragma: no cover - defensive Win32 guard
        notes.append(f"GetSystemMetrics error: {exc}")
        return None, notes


def _check_module(name: str) -> bool:
    try:
        return importlib.util.find_spec(name) is not None
    except (ImportError, ValueError):
        return False


def collect_environment_report(
    cli_tools: tuple[str, ...] = DEFAULT_CLI_TOOLS,
    optional_modules: tuple[str, ...] = DEFAULT_OPTIONAL_MODULES,
) -> EnvironmentReport:
    """Collect a read-only, zero-dependency baseline report of the current machine."""
    virtual_desktop, notes = _probe_windows_desktop()
    cli_status = {tool: (shutil.which(tool) is not None) for tool in cli_tools}
    browser_status = _probe_browsers()
    module_status = {mod: _check_module(mod) for mod in optional_modules}

    if not cli_status.get("gh", True):
        notes.append("gh CLI not found (optional; needed only to create/manage GitHub repos via CLI)")

    return EnvironmentReport(
        os_name=platform.system(),
        os_release=platform.release(),
        is_windows=(sys.platform == "win32"),
        python_version=platform.python_version(),
        python_executable_name=os.path.basename(sys.executable),
        virtual_desktop=virtual_desktop,
        cli_tools=cli_status,
        browsers=browser_status,
        optional_modules=module_status,
        notes=notes,
    )


def format_report(report: EnvironmentReport) -> str:
    """Render a compact human-readable report suitable for UTF-8 terminals."""
    lines: list[str] = [
        "=== BobPilot Doctor (Phase 0 Probe) ===",
        f"OS: {report.os_name} {report.os_release} (windows={report.is_windows})",
        f"Python: {report.python_version} ({report.python_executable_name})",
    ]
    if report.virtual_desktop is not None:
        vd = report.virtual_desktop
        lines.append(
            f"VirtualDesktop: origin=({vd.origin_x}, {vd.origin_y}) "
            f"size={vd.width}x{vd.height} monitors={vd.monitor_count} "
            f"dpi_v2_applied={vd.dpi_v2_applied}"
        )
    else:
        lines.append("VirtualDesktop: unavailable")

    cli_summary = ", ".join(f"{k}={'OK' if v else 'missing'}" for k, v in report.cli_tools.items())
    lines.append(f"CLI: {cli_summary}")

    browser_summary = ", ".join(f"{k}={'OK' if v else 'missing'}" for k, v in report.browsers.items())
    lines.append(f"Browsers: {browser_summary}")

    installed = [k for k, v in report.optional_modules.items() if v]
    missing = [k for k, v in report.optional_modules.items() if not v]
    lines.append(f"Optional modules installed: {', '.join(installed) if installed else '(none)'}")
    lines.append(f"Optional modules missing: {', '.join(missing) if missing else '(none)'}")

    if report.notes:
        lines.append("Notes:")
        for note in report.notes:
            lines.append(f"  - {note}")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="BobPilot Phase 0 environment probe.")
    parser.add_argument("--json", action="store_true", help="Emit JSON output.")
    args = parser.parse_args(argv)

    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")

    report = collect_environment_report()
    if args.json:
        print(json.dumps(report.to_dict(), ensure_ascii=False, indent=2))
    else:
        print(format_report(report))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
