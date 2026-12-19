"""Isolated persistent browser Work Profile manager with HITL pause/resume state machine."""

from __future__ import annotations

import re
import uuid
from dataclasses import dataclass
from enum import Enum
from pathlib import Path
from typing import Any

_SAFE_PROFILE_RE = re.compile(r"^[a-zA-Z0-9][a-zA-Z0-9_-]{0,48}$")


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
        self.state: SessionState = SessionState.CLOSED
        self.pause_info: HitlPauseInfo | None = None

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

    def open(
        self,
        profile_name: str = "work",
        *,
        headless: bool = False,
        accept_downloads: bool = True,
        downloads_dir: Path | None = None,
    ) -> Any:
        if self.is_open:
            self.close()

        # Lazy import keeps module importable without Playwright installed.
        from playwright.sync_api import sync_playwright

        target_dir = self.profile_dir(profile_name)
        target_dir.mkdir(parents=True, exist_ok=True)
        dl_dir = Path(downloads_dir) if downloads_dir else (self.state_root / "downloads" / profile_name)
        dl_dir.mkdir(parents=True, exist_ok=True)

        self._playwright = sync_playwright().start()
        last_err: Exception | None = None
        ctx = None
        used = ""

        launch_kwargs: dict[str, Any] = {
            "headless": headless,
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
        self.state = SessionState.RUNNING
        self.pause_info = None
        return self._page

    def pause_for_human(self, reason: str, *, pending_action: str = "") -> HitlPauseInfo:
        url = ""
        try:
            if self._page is not None:
                url = str(self._page.url)
        except Exception:
            pass
        info = HitlPauseInfo(reason=reason, url=url, pending_action=pending_action)
        self.state = SessionState.PAUSED_FOR_HUMAN
        self.pause_info = info
        return info

    def resume_from_human(self) -> dict[str, str]:
        if not self.is_open:
            raise RuntimeError("Cannot resume: browser session is closed")
        self.state = SessionState.RUNNING
        self.pause_info = None
        return {
            "state": self.state.value,
            "url": str(self._page.url),
            "title": str(self._page.title()),
        }

    def close(self) -> None:
        if self._context is not None:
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
        self.state = SessionState.CLOSED
        self.pause_info = None
