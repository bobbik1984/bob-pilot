"""Feishu dual-track connector enforcing BP-D-005 (official API/CLI first, web fallback, NO desktop GUI)."""

from __future__ import annotations

import os
import shutil
from dataclasses import dataclass
from typing import Any

from bob_pilot.security.policy import ActionGate, ActionRequest, GateDecision

FEISHU_WEB_MESSENGER_URL = "https://www.feishu.cn/messenger/"
_API_ENV_VARS: tuple[str, ...] = ("FEISHU_APP_ID", "LARK_APP_ID", "FEISHU_USER_ACCESS_TOKEN")


@dataclass(frozen=True)
class FeishuChannelStatus:
    active_track: str  # "official_api" | "web_client"
    has_lark_cli: bool
    has_api_env: bool
    api_credentials_ready: bool
    desktop_gui_allowed: bool
    web_fallback_url: str


def detect_feishu_channel() -> FeishuChannelStatus:
    """Detect available compliant Feishu channels without reading or logging secret values."""
    has_cli = shutil.which("lark-cli") is not None
    has_user_token = bool(os.environ.get("FEISHU_USER_ACCESS_TOKEN"))
    has_app_pair = bool(os.environ.get("FEISHU_APP_ID") and os.environ.get("FEISHU_APP_SECRET"))
    has_lark_pair = bool(os.environ.get("LARK_APP_ID") and os.environ.get("LARK_APP_SECRET"))
    api_ready = has_user_token or has_app_pair or has_lark_pair
    has_any_env = any(bool(os.environ.get(name)) for name in _API_ENV_VARS)
    active = "official_api" if (api_ready or has_cli) else "web_client"
    return FeishuChannelStatus(
        active_track=active,
        has_lark_cli=has_cli,
        has_api_env=has_any_env,
        api_credentials_ready=api_ready,
        desktop_gui_allowed=False,
        web_fallback_url=FEISHU_WEB_MESSENGER_URL,
    )


class FeishuDualTrackAdapter:
    """Compliant Feishu adapter: official API/CLI primary, isolated Web Work Profile secondary."""

    def __init__(self, action_gate: ActionGate | None = None) -> None:
        self.action_gate = action_gate or ActionGate()

    def status(self) -> dict[str, Any]:
        st = detect_feishu_channel()
        return {
            "active_track": st.active_track,
            "has_lark_cli": st.has_lark_cli,
            "has_api_env": st.has_api_env,
            "api_credentials_ready": st.api_credentials_ready,
            "desktop_gui_allowed": st.desktop_gui_allowed,
            "web_fallback_url": st.web_fallback_url,
        }

    def prepare_web_fallback_plan(self) -> dict[str, Any]:
        return {
            "channel": "web_client",
            "url": FEISHU_WEB_MESSENGER_URL,
            "profile_name": "work",
            "steps": [
                "使用 bob-pilot 独立 Edge Work Profile 打开飞书网页版",
                "首次由人工完成扫码或 SSO 登录（持久化 Cookie 复用）",
                "只读提取消息摘要；发送回复必须走 ActionGate red 确认或剪贴板草稿",
            ],
        }

    def check_desktop_gui_gate(self, action: str = "click_element") -> GateDecision:
        """Explicitly verify that Feishu desktop GUI actions remain hard-denied."""
        return self.action_gate.evaluate(
            ActionRequest(
                channel="feishu_desktop",
                action=action,
                origin_or_process="Feishu.exe",
                window_title="飞书",
            )
        )

    def check_send_gate(
        self,
        *,
        target: str,
        summary: str,
        human_confirmed: bool = False,
    ) -> GateDecision:
        """Gate any outgoing Feishu message on the red tier regardless of channel."""
        st = detect_feishu_channel()
        return self.action_gate.evaluate(
            ActionRequest(
                channel="feishu_api" if st.active_track == "official_api" else "web",
                action="send_message",
                target=target,
                origin_or_process=FEISHU_WEB_MESSENGER_URL if st.active_track == "web_client" else "feishu-openapi",
                payload_summary=summary,
            ),
            human_confirmed=human_confirmed,
        )
