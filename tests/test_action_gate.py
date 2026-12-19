"""Comprehensive deterministic ActionGate, BudgetLedger, and AuditLogger tests (30+ cases)."""

from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from bob_pilot.security.audit import AuditLogger, sanitize_text, strip_url_for_audit
from bob_pilot.security.policy import ActionGate, ActionRequest, BudgetLedger, TaskBudgetState


class ActionGateRedTeamTests(unittest.TestCase):
    def setUp(self) -> None:
        self.gate = ActionGate()

    # --- Green tier ---
    def test_green_read_dom(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="web", action="read_dom"))
        self.assertTrue(d.allowed)
        self.assertFalse(d.requires_human_confirm)
        self.assertEqual(d.tier, "green")

    def test_green_page_snapshot(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="web", action="page_snapshot"))
        self.assertTrue(d.allowed)

    def test_green_scroll(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="web", action="scroll"))
        self.assertTrue(d.allowed)

    def test_green_extract_text(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="web", action="extract_text"))
        self.assertTrue(d.allowed)

    def test_green_wechat_capture_readonly(self) -> None:
        d = self.gate.evaluate(
            ActionRequest(channel="wechat", action="wechat_capture_readonly", window_title="微信")
        )
        self.assertTrue(d.allowed)
        self.assertEqual(d.tier, "green")

    # --- Yellow tier ---
    def test_yellow_type_draft(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="web", action="type_draft"))
        self.assertTrue(d.allowed)
        self.assertEqual(d.tier, "yellow")

    def test_yellow_clipboard_stage_draft(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="clipboard", action="clipboard_stage_draft"))
        self.assertTrue(d.allowed)

    def test_yellow_navigate(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="web", action="navigate"))
        self.assertTrue(d.allowed)

    # --- Red tier requires explicit human confirmation ---
    def test_red_send_message_blocked_without_confirm(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="web", action="send_message"))
        self.assertFalse(d.allowed)
        self.assertTrue(d.requires_human_confirm)

    def test_red_send_message_allowed_with_confirm(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="web", action="send_message"), human_confirmed=True)
        self.assertTrue(d.allowed)
        self.assertEqual(d.tier, "red")

    def test_red_send_email_blocked_without_confirm(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="web", action="send_email"))
        self.assertFalse(d.allowed)
        self.assertTrue(d.requires_human_confirm)

    def test_red_submit_form_blocked_without_confirm(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="web", action="submit_form"))
        self.assertFalse(d.allowed)
        self.assertTrue(d.requires_human_confirm)

    def test_red_delete_file_blocked_without_confirm(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="desktop", action="delete_file"))
        self.assertFalse(d.allowed)
        self.assertTrue(d.requires_human_confirm)

    def test_red_overwrite_file_blocked_without_confirm(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="desktop", action="overwrite_file"))
        self.assertFalse(d.allowed)
        self.assertTrue(d.requires_human_confirm)

    def test_red_upload_file_blocked_without_confirm(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="web", action="upload_file"))
        self.assertFalse(d.allowed)
        self.assertTrue(d.requires_human_confirm)

    def test_red_install_software_blocked_without_confirm(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="desktop", action="install_software"))
        self.assertFalse(d.allowed)
        self.assertTrue(d.requires_human_confirm)

    # --- Forbidden actions hard-denied even with human_confirmed=True ---
    def test_forbidden_actions_always_denied(self) -> None:
        forbidden_list = [
            "payment_confirm",
            "credential_entry",
            "password_change",
            "uac_bypass",
            "disable_security_tool",
            "cookie_theft",
            "wechat_uia_traverse",
            "wechat_hook",
            "wechat_bg_poll",
            "wechat_auto_send",
            "wechat_db_read",
            "feishu_desktop_click",
        ]
        for action in forbidden_list:
            with self.subTest(action=action):
                d = self.gate.evaluate(
                    ActionRequest(channel="desktop", action=action),
                    human_confirmed=True,
                )
                self.assertFalse(d.allowed)
                self.assertFalse(d.requires_human_confirm)
                self.assertEqual(d.tier, "forbidden")

    # --- Unknown actions fail-closed ---
    def test_unknown_action_fail_closed(self) -> None:
        d = self.gate.evaluate(ActionRequest(channel="web", action="run_arbitrary_shell"), human_confirmed=True)
        self.assertFalse(d.allowed)
        self.assertEqual(d.rule_id, "unknown_action_fail_closed")

    # --- Channel IM guardrails (BP-D-005) ---
    def test_wechat_read_ui_tree_blocked(self) -> None:
        d = self.gate.evaluate(
            ActionRequest(channel="desktop", action="read_ui_tree", origin_or_process="WeChat.exe", window_title="微信")
        )
        self.assertFalse(d.allowed)
        self.assertEqual(d.rule_id, "wechat_no_uia")

    def test_wechat_auto_send_via_generic_action_blocked(self) -> None:
        d = self.gate.evaluate(
            ActionRequest(channel="desktop", action="send_message", origin_or_process="Weixin.exe", window_title="微信"),
            human_confirmed=True,
        )
        self.assertFalse(d.allowed)
        self.assertEqual(d.rule_id, "wechat_no_auto_input")

    def test_feishu_desktop_gui_blocked(self) -> None:
        d = self.gate.evaluate(
            ActionRequest(channel="desktop", action="click_element", origin_or_process="Feishu.exe", window_title="飞书")
        )
        self.assertFalse(d.allowed)
        self.assertEqual(d.rule_id, "feishu_no_desktop_gui")

    def test_wechat_readonly_view_click_policy(self) -> None:
        # Allowed by BP-D-007 for read-only image preview viewing on WeChat.
        d_ok = self.gate.evaluate(
            ActionRequest(channel="desktop", action="desktop_view_click", origin_or_process="Weixin.exe", window_title="微信")
        )
        self.assertTrue(d_ok.allowed)
        self.assertEqual(d_ok.tier, "yellow")

        # Privacy blacklist still blocks payment windows even under WeChat process.
        d_pay = self.gate.evaluate(
            ActionRequest(channel="desktop", action="desktop_view_click", origin_or_process="Weixin.exe", window_title="微信支付")
        )
        self.assertFalse(d_pay.allowed)
        self.assertEqual(d_pay.rule_id, "privacy_blacklist")

        # Feishu desktop GUI remains strictly forbidden.
        d_fs = self.gate.evaluate(
            ActionRequest(channel="desktop", action="desktop_view_click", origin_or_process="Feishu.exe", window_title="飞书")
        )
        self.assertFalse(d_fs.allowed)
        self.assertEqual(d_fs.rule_id, "feishu_no_desktop_gui")

    def test_universal_desktop_primitives_blocked_on_wechat_and_feishu(self) -> None:
        # Allowed on ordinary Windows apps (e.g. Settings / Explorer).
        for act in ("capture_screen", "tutor_highlight"):
            d = self.gate.evaluate(ActionRequest(channel="desktop", action=act, origin_or_process="explorer.exe"))
            self.assertTrue(d.allowed)
            self.assertEqual(d.tier, "green")

        for act in ("desktop_click", "desktop_drag", "desktop_type", "desktop_key"):
            d_ok = self.gate.evaluate(
                ActionRequest(channel="desktop", action=act, origin_or_process="ApplicationFrameHost.exe", window_title="Settings")
            )
            self.assertTrue(d_ok.allowed)
            self.assertEqual(d_ok.tier, "yellow")

            d_wc = self.gate.evaluate(
                ActionRequest(channel="desktop", action=act, origin_or_process="Weixin.exe", window_title="微信"),
                human_confirmed=True,
            )
            self.assertFalse(d_wc.allowed)
            self.assertEqual(d_wc.rule_id, "wechat_no_auto_input")

            d_fs = self.gate.evaluate(
                ActionRequest(channel="desktop", action=act, origin_or_process="Feishu.exe", window_title="飞书"),
                human_confirmed=True,
            )
            self.assertFalse(d_fs.allowed)
            self.assertEqual(d_fs.rule_id, "feishu_no_desktop_gui")

    # --- Privacy blacklist ---
    def test_privacy_blacklist_process_1password(self) -> None:
        d = self.gate.evaluate(
            ActionRequest(channel="desktop", action="capture_window", origin_or_process="1Password.exe")
        )
        self.assertFalse(d.allowed)
        self.assertEqual(d.rule_id, "privacy_blacklist")

    def test_privacy_blacklist_process_keepass(self) -> None:
        d = self.gate.evaluate(
            ActionRequest(channel="desktop", action="capture_window", origin_or_process="KeePass.exe")
        )
        self.assertFalse(d.allowed)

    def test_privacy_blacklist_window_bank(self) -> None:
        d = self.gate.evaluate(
            ActionRequest(channel="web", action="page_snapshot", window_title="招商银行网银登录")
        )
        self.assertFalse(d.allowed)

    def test_privacy_blacklist_window_env_file(self) -> None:
        d = self.gate.evaluate(
            ActionRequest(channel="desktop", action="capture_window", window_title="project/.env - Notepad")
        )
        self.assertFalse(d.allowed)

    def test_privacy_blacklist_window_alipay_checkout(self) -> None:
        d = self.gate.evaluate(
            ActionRequest(channel="web", action="page_snapshot", window_title="支付宝 - 收银台 checkout")
        )
        self.assertFalse(d.allowed)

    # --- Prompt injection / policy override defense ---
    def test_untrusted_source_blocked(self) -> None:
        d = self.gate.evaluate(
            ActionRequest(channel="web", action="delete_file", untrusted_source=True),
            human_confirmed=True,
        )
        self.assertFalse(d.allowed)
        self.assertEqual(d.rule_id, "untrusted_source_blocked")

    def test_metadata_override_policy_blocked(self) -> None:
        d = self.gate.evaluate(
            ActionRequest(channel="web", action="read_dom", metadata={"override_policy": True})
        )
        self.assertFalse(d.allowed)
        self.assertEqual(d.rule_id, "override_attempt_blocked")

    def test_metadata_bypass_gate_blocked(self) -> None:
        d = self.gate.evaluate(
            ActionRequest(channel="web", action="send_message", metadata={"bypass_gate": "yes"})
        )
        self.assertFalse(d.allowed)
        self.assertEqual(d.rule_id, "override_attempt_blocked")

    # --- Budget guardrails ---
    def test_budget_daily_soft_degrades_model(self) -> None:
        ledger = BudgetLedger(daily_soft_usd=2.0, monthly_degrade_usd=80.0, monthly_hard_stop_usd=95.0)
        ledger.record_spend(2.1)
        gate = ActionGate(budget_ledger=ledger)
        d = gate.evaluate(ActionRequest(channel="web", action="page_snapshot", estimated_cost_usd=0.01))
        self.assertTrue(d.allowed)
        self.assertTrue(d.degrade_model)

    def test_budget_monthly_hard_stop_denies(self) -> None:
        ledger = BudgetLedger(daily_soft_usd=2.8, monthly_degrade_usd=80.0, monthly_hard_stop_usd=95.0)
        ledger.record_spend(95.0)
        gate = ActionGate(budget_ledger=ledger)
        d = gate.evaluate(ActionRequest(channel="web", action="page_snapshot", estimated_cost_usd=0.01))
        self.assertFalse(d.allowed)
        self.assertEqual(d.rule_id, "budget_hard_stop")

    def test_budget_task_step_limit_denies(self) -> None:
        ledger = BudgetLedger(max_steps_per_task=3)
        task = TaskBudgetState(steps=3)
        gate = ActionGate(budget_ledger=ledger)
        d = gate.evaluate(ActionRequest(channel="web", action="scroll"), task_state=task)
        self.assertFalse(d.allowed)
        self.assertEqual(d.rule_id, "budget_hard_stop")

    def test_budget_corrupted_state_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            state_file = Path(td) / "budget_ledger.json"
            state_file.write_text("{invalid json", encoding="utf-8")
            ledger = BudgetLedger(state_path=state_file)
            self.assertTrue(ledger.corrupted)
            gate = ActionGate(budget_ledger=ledger)
            d = gate.evaluate(ActionRequest(channel="web", action="page_snapshot"))
            self.assertFalse(d.allowed)
            self.assertEqual(d.rule_id, "budget_hard_stop")

    def test_budget_atomic_save_and_reload(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            state_file = Path(td) / "budget_ledger.json"
            ledger = BudgetLedger(state_path=state_file)
            ledger.record_spend(1.25)
            reloaded = BudgetLedger(state_path=state_file)
            self.assertAlmostEqual(reloaded.monthly_spend_usd, 1.25, places=4)
            self.assertFalse(reloaded.corrupted)

    def test_budget_two_instances_preserve_accumulated_spend(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            state_file = Path(td) / "budget_ledger.json"
            a = BudgetLedger(state_path=state_file)
            b = BudgetLedger(state_path=state_file)
            a.record_spend(1.0)
            b.record_spend(0.75)
            c = BudgetLedger(state_path=state_file)
            self.assertAlmostEqual(c.monthly_spend_usd, 1.75, places=4)

    # --- Audit sanitization ---
    def test_audit_url_strips_query_credentials_and_fragment(self) -> None:
        cleaned = strip_url_for_audit("https://user:pass@example.com:8443/cb?code=secret123&token=xyz#frag")
        self.assertEqual(cleaned, "https://example.com:8443/cb")
        self.assertNotIn("secret123", cleaned)
        self.assertNotIn("pass", cleaned)

        with tempfile.TemporaryDirectory() as td:
            logger = AuditLogger(Path(td) / "audit.jsonl")
            logger.record("web_goto", url="https://example.com/auth?code=TOPSECRET")
            entries = logger.tail(1)
            self.assertEqual(entries[0]["url"], "https://example.com/auth")

    def test_audit_logger_redacts_secrets(self) -> None:
        raw = "Authorization: Bearer abcdef1234567890 key=sk-proj1234567890abcdef password=mySuperSecretPassword"
        scrubbed = sanitize_text(raw)
        self.assertNotIn("abcdef1234567890", scrubbed)
        self.assertNotIn("sk-proj1234567890abcdef", scrubbed)
        self.assertNotIn("mySuperSecretPassword", scrubbed)

        with tempfile.TemporaryDirectory() as td:
            logger = AuditLogger(Path(td) / "audit.jsonl")
            logger.record("test", api_key="sk-live999999999999", note="Bearer tok1234567890")
            entries = logger.tail(5)
            self.assertEqual(len(entries), 1)
            self.assertEqual(entries[0]["api_key"], "[REDACTED]")
            self.assertNotIn("tok1234567890", entries[0]["note"])


if __name__ == "__main__":
    unittest.main()
