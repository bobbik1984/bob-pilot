"""Isolated persistent browser Work Profile manager with HITL pause/resume state machine."""

from __future__ import annotations

import json
import os
import re
import secrets
import shutil
import subprocess
import urllib.request
import uuid
from dataclasses import dataclass
from enum import Enum
from pathlib import Path
from typing import Any
from urllib.parse import urlparse

from bob_pilot.security.audit import strip_url_for_audit

_SAFE_PROFILE_RE = re.compile(r"^[a-zA-Z0-9][a-zA-Z0-9_-]{0,48}$")
_LOOPBACK_HOSTS = frozenset({"127.0.0.1", "localhost", "::1"})


def validate_loopback_cdp_url(cdp_url: str) -> str:
    """Ensure CDP attach URLs point strictly to loopback hosts."""
    cleaned = str(cdp_url or "").strip()
    parsed = urlparse(cleaned)
    scheme = parsed.scheme.lower()
    host = (parsed.hostname or "").lower()
    if scheme not in {"http", "https", "ws", "wss"} or host not in _LOOPBACK_HOSTS:
        raise ValueError(f"CDP URL must use a loopback host (127.0.0.1/localhost/::1): {cdp_url!r}")
    return cleaned


def probe_loopback_cdp(port: int = 9222, *, timeout_s: float = 0.35) -> str | None:
    """Return loopback CDP HTTP URL if a real browser debugging endpoint is live."""
    cdp_url = f"http://127.0.0.1:{int(port)}"
    try:
        with urllib.request.urlopen(f"{cdp_url}/json/version", timeout=timeout_s) as resp:
            if resp.status != 200:
                return None
            data = json.loads(resp.read().decode("utf-8", errors="replace"))
        if isinstance(data, dict) and data.get("webSocketDebuggerUrl"):
            return cdp_url
    except Exception:
        return None
    return None


def find_native_edge_executable() -> str | None:
    """Locate native Microsoft Edge executable (never Playwright Chromium)."""
    found = shutil.which("msedge")
    if found:
        return found
    candidates = [
        Path(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
        Path(r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"),
    ]
    local_app = os.environ.get("LOCALAPPDATA")
    if local_app:
        candidates.append(Path(local_app) / "Microsoft" / "Edge" / "Application" / "msedge.exe")
    for cand in candidates:
        if cand.exists():
            return str(cand)
    return None


def build_clean_edge_launch_args(
    exe_path: str,
    profile_dir: Path,
    *,
    port: int = 9222,
    start_url: str = "",
) -> list[str]:
    """Build native Edge launch flags WITHOUT --enable-automation (avoids Google login blocks)."""
    args = [
        str(exe_path),
        f"--user-data-dir={profile_dir}",
        f"--remote-debugging-port={int(port)}",
        "--no-first-run",
        "--no-default-browser-check",
    ]
    if str(start_url or "").strip():
        args.append(str(start_url).strip())
    return args


def launch_clean_edge_for_cdp(
    state_root: Path,
    *,
    port: int = 9222,
    start_url: str = "https://www.youtube.com/",
) -> dict[str, Any]:
    """Launch a normal native Edge work window for one-time user sign-in with loopback CDP."""
    existing = probe_loopback_cdp(port)
    if existing:
        return {
            "ok": True,
            "status": "already_running",
            "cdp_url": existing,
            "message": "正常 Edge 工作窗已在运行，可直接附着使用。",
        }
    exe_path = find_native_edge_executable()
    if not exe_path:
        return {
            "ok": False,
            "status": "edge_not_found",
            "message": "未找到本机 Microsoft Edge 可执行文件。",
        }
    profile_dir = Path(state_root) / "profiles" / "edge_cdp"
    profile_dir.mkdir(parents=True, exist_ok=True)
    args = build_clean_edge_launch_args(exe_path, profile_dir, port=port, start_url=start_url)
    subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return {
        "ok": True,
        "status": "launched",
        "cdp_url": f"http://127.0.0.1:{int(port)}",
        "profile_dir": str(profile_dir),
        "message": "已启动原版正常 Edge 工作窗（无自动化测试标记）。请在此窗口登录 Google/YouTube/飞书一次，之后 BobPilot 将自动附着复用。",
    }


class SessionState(str, Enum):
    IDLE = "idle"
    RUNNING = "running"
    PAUSED_FOR_HUMAN = "paused_for_human"
    CLOSED = "closed"


@dataclass
class HitlPauseInfo:
    reason: str
    url: str = ""
    pending_action: str = ""


class BrowserSessionManager:
    """Manages an isolated Edge/Chrome persistent context (never touches daily profiles)."""

    def __init__(
        self,
        state_root: Path,
        *,
        preferred_channels: tuple[str, ...] = ("msedge", "chrome"),
    ) -> None:
        self.state_root = Path(state_root)
        self.preferred_channels = preferred_channels
        self._playwright: Any = None
        self._context: Any = None
        self._page: Any = None
        self.profile_name: str = ""
        self.context_id: str = ""
        self.page_id: str = ""
        self.channel_used: str = ""
        self.headless: bool = False
        self.background: bool = False
        self._cdp_browser: Any = None
        self._cdp_owned_page: Any = None
        self.cdp_attached: bool = False
        self.cdp_url: str = ""
        self.state: SessionState = SessionState.CLOSED
        self.pause_info: HitlPauseInfo | None = None
        self._pending_resume_token: str = ""

    def profile_dir(self, profile_name: str) -> Path:
        if not _SAFE_PROFILE_RE.match(profile_name):
            raise ValueError(f"Invalid profile name: {profile_name!r}")
        return self.state_root / "profiles" / profile_name

    @property
    def page(self) -> Any:
        if self._page is None or self.state == SessionState.CLOSED:
            raise RuntimeError("Browser session is not open")
        return self._page

    @property
    def is_open(self) -> bool:
        return self._context is not None and self.state != SessionState.CLOSED

    @property
    def pages(self) -> list[Any]:
        if self._context is None:
            return []
        try:
            return list(self._context.pages)
        except Exception:
            return []

    def adopt_page(self, new_page: Any) -> Any:
        """Switch active control to a newly opened tab (only brings to front when not background)."""
        self._page = new_page
        self.page_id = f"pg-{uuid.uuid4().hex[:8]}"
        if not self.background:
            try:
                new_page.bring_to_front()
            except Exception:
                pass
        return self._page

    def open(
        self,
        profile_name: str = "work",
        *,
        headless: bool = False,
        background: bool = False,
        accept_downloads: bool = True,
        downloads_dir: Path | None = None,
    ) -> Any:
        if self.is_open:
            self.close()

        # Lazy import keeps module importable without Playwright installed.
        from playwright.sync_api import sync_playwright

        effective_headless = bool(headless or background)
        target_dir = self.profile_dir(profile_name)
        target_dir.mkdir(parents=True, exist_ok=True)
        dl_dir = Path(downloads_dir) if downloads_dir else (self.state_root / "downloads" / profile_name)
        dl_dir.mkdir(parents=True, exist_ok=True)

        self._playwright = sync_playwright().start()
        last_err: Exception | None = None
        ctx = None
        used = ""

        launch_kwargs: dict[str, Any] = {
            "headless": effective_headless,
            "accept_downloads": accept_downloads,
            "downloads_path": str(dl_dir),
            "viewport": {"width": 1280, "height": 800},
        }
        for channel in (*self.preferred_channels, None):
            try:
                if channel is not None:
                    ctx = self._playwright.chromium.launch_persistent_context(
                        str(target_dir),
                        channel=channel,
                        **launch_kwargs,
                    )
                    used = channel
                else:
                    ctx = self._playwright.chromium.launch_persistent_context(
                        str(target_dir),
                        **launch_kwargs,
                    )
                    used = "chromium"
                break
            except Exception as exc:
                last_err = exc

        if ctx is None:
            self._playwright.stop()
            self._playwright = None
            raise RuntimeError(f"Failed to launch persistent browser context: {last_err}")

        self._context = ctx
        self._page = ctx.pages[0] if ctx.pages else ctx.new_page()
        self.profile_name = profile_name
        self.context_id = f"ctx-{uuid.uuid4().hex[:8]}"
        self.page_id = f"pg-{uuid.uuid4().hex[:8]}"
        self.channel_used = used
        self.headless = effective_headless
        self.background = bool(background)
        self.cdp_attached = False
        self.cdp_url = ""
        self._cdp_browser = None
        self._cdp_owned_page = None
        self.state = SessionState.RUNNING
        self.pause_info = None
        self._pending_resume_token = ""
        try:
            self._hitl_file().unlink(missing_ok=True)
        except OSError:
            pass
        return self._page

    def attach_cdp(
        self,
        cdp_url: str = "http://127.0.0.1:9222",
        *,
        open_new_tab: bool = True,
        background: bool = True,
    ) -> Any:
        """Attach to an existing loopback Edge/Chrome CDP browser without disturbing active tabs."""
        validated_url = validate_loopback_cdp_url(cdp_url)
        if self.is_open:
            self.close()

        from playwright.sync_api import sync_playwright

        self._playwright = sync_playwright().start()
        try:
            browser = self._playwright.chromium.connect_over_cdp(validated_url)
            ctx = browser.contexts[0] if browser.contexts else browser.new_context()
            if open_new_tab:
                page = ctx.new_page()
                owned_page = page
            else:
                page = ctx.pages[0] if ctx.pages else ctx.new_page()
                owned_page = None if ctx.pages else page
        except Exception:
            try:
                self._playwright.stop()
            except Exception:
                pass
            self._playwright = None
            raise

        self._cdp_browser = browser
        self._context = ctx
        self._page = page
        self._cdp_owned_page = owned_page
        self.cdp_attached = True
        self.cdp_url = validated_url
        self.profile_name = "cdp_attached"
        self.context_id = f"cdp-{uuid.uuid4().hex[:8]}"
        self.page_id = f"pg-{uuid.uuid4().hex[:8]}"
        self.channel_used = "cdp"
        self.headless = False
        self.background = bool(background)
        self.state = SessionState.RUNNING
        self.pause_info = None
        self._pending_resume_token = ""
        return self._page

    def _hitl_file(self) -> Path:
        return self.state_root / "hitl_pending.json"

    def peek_resume_token_for_local_human(self) -> str:
        """Local-only accessor (never exposed over MCP tools)."""
        return self._pending_resume_token

    def pause_for_human(self, reason: str, *, pending_action: str = "") -> HitlPauseInfo:
        url = ""
        try:
            if self._page is not None:
                url = strip_url_for_audit(str(self._page.url))
        except Exception:
            pass
        token = secrets.token_urlsafe(12)
        self._pending_resume_token = token
        # HitlPauseInfo intentionally omits resume_token so tool responses never leak it.
        info = HitlPauseInfo(reason=reason, url=url, pending_action=pending_action)
        self.state = SessionState.PAUSED_FOR_HUMAN
        self.pause_info = info
        try:
            self.state_root.mkdir(parents=True, exist_ok=True)
            tmp_path = self._hitl_file().with_suffix(".tmp")
            tmp_path.write_text(
                json.dumps(
                    {
                        "reason": reason,
                        "url": url,
                        "pending_action": pending_action,
                        "resume_token": token,
                    },
                    ensure_ascii=False,
                    indent=2,
                ),
                encoding="utf-8",
            )
            tmp_path.replace(self._hitl_file())
        except OSError:
            pass
        return info

    def resume_from_human(self, resume_token: str | None = None, *, require_token: bool = False) -> dict[str, str]:
        if not self.is_open:
            raise RuntimeError("Cannot resume: browser session is closed")
        if require_token:
            expected = self._pending_resume_token
            provided = str(resume_token) if isinstance(resume_token, str) else ""
            if not expected or not provided or not secrets.compare_digest(
                provided.encode("utf-8"), expected.encode("utf-8")
            ):
                raise PermissionError("Valid local human resume_token required to exit PAUSED_FOR_HUMAN")
        self.state = SessionState.RUNNING
        self.pause_info = None
        self._pending_resume_token = ""
        try:
            self._hitl_file().unlink(missing_ok=True)
        except OSError:
            pass
        return {
            "state": self.state.value,
            "url": strip_url_for_audit(str(self._page.url)),
            "title": str(self._page.title()),
        }

    def close(self) -> None:
        if self.cdp_attached:
            # Never close the user's browser context when detaching from CDP.
            if self._cdp_owned_page is not None:
                try:
                    self._cdp_owned_page.close()
                except Exception:
                    pass
                self._cdp_owned_page = None
            self._cdp_browser = None
            self._context = None
        elif self._context is not None:
            try:
                self._context.close()
            except Exception:
                pass
            self._context = None
        if self._playwright is not None:
            try:
                self._playwright.stop()
            except Exception:
                pass
            self._playwright = None
        self._page = None
        self.cdp_attached = False
        self.cdp_url = ""
        self.background = False
        self.state = SessionState.CLOSED
        self.pause_info = None
        self._pending_resume_token = ""
        try:
            self._hitl_file().unlink(missing_ok=True)
        except OSError:
            pass
