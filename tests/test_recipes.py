"""Unit & real Edge E2E tests for zero-cost deterministic Recipe storage and replay."""

from __future__ import annotations

import http.server
import shutil
import tempfile
import threading
import unittest
from pathlib import Path

from bob_pilot.executor.web_executor import WebExecutor
from bob_pilot.host.safety import KillSwitch
from bob_pilot.perception.browser_session import BrowserSessionManager
from bob_pilot.runtime.recipes import Recipe, RecipeReplayer, RecipeStep, RecipeStore
from bob_pilot.security.audit import AuditLogger
from bob_pilot.security.policy import ActionGate


class _RecipeFixtureHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, fmt: str, *args) -> None:  # noqa: A002
        return

    def do_GET(self) -> None:  # noqa: N802
        if self.path.startswith("/search"):
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.end_headers()
            self.wfile.write(
                (
                    "<html><head><title>Recipe Search</title></head><body>"
                    "<input name='q' placeholder='Search query'/>"
                    "<a href='/done'>Next Step</a>"
                    "</body></html>"
                ).encode("utf-8")
            )
            return
        if self.path.startswith("/done"):
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.end_headers()
            self.wfile.write("<html><head><title>Done</title></head><body><p>REPLAY_OK</p></body></html>".encode("utf-8"))
            return
        self.send_response(404)
        self.end_headers()


class RecipeTests(unittest.TestCase):
    def test_store_rejects_password_and_secrets(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            store = RecipeStore(Path(td) / "recipes")
            bad_pw = Recipe(
                name="bad_pw",
                origin="https://example.com",
                description="bad",
                steps=[RecipeStep(action="type_label", target_label="Password", text_template="abc")],
            )
            with self.assertRaises(ValueError):
                store.save(bad_pw)

            bad_secret = Recipe(
                name="bad_secret",
                origin="https://example.com",
                description="bad",
                steps=[RecipeStep(action="type_label", target_label="Note", text_template="sk-1234567890abcdef")],
            )
            with self.assertRaises(ValueError):
                store.save(bad_secret)

    def test_store_roundtrip_and_real_edge_replay(self) -> None:
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), _RecipeFixtureHandler)
        port = server.server_address[1]
        base_url = f"http://127.0.0.1:{port}"
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        tmp_dir = Path(tempfile.mkdtemp(prefix="bob_pilot_recipe_"))
        session = BrowserSessionManager(tmp_dir)
        try:
            store = RecipeStore(tmp_dir / "recipes")
            rec = Recipe(
                name="search_and_next",
                origin=base_url,
                description="Search with parameter then click Next Step",
                steps=[
                    RecipeStep(action="goto", url_template=f"{base_url}/search"),
                    RecipeStep(action="type_label", target_label="Search query", text_template="{{query}}"),
                    RecipeStep(action="click_label", target_label="Next Step"),
                ],
            )
            store.save(rec)
            loaded = store.load("search_and_next")
            self.assertEqual(len(store.list_recipes()), 1)

            session.open("recipe_prof", headless=True)
            ex = WebExecutor(
                session=session,
                action_gate=ActionGate(),
                kill_switch=KillSwitch(),
                audit_logger=AuditLogger(tmp_dir / "audit.jsonl"),
            )
            replayer = RecipeReplayer(ex)
            res = replayer.replay(loaded, params={"query": "bob-pilot"})
            self.assertTrue(res["ok"])
            self.assertEqual(res["completed_steps"], 3)
            self.assertEqual(res["llm_cost_usd"], 0.0)
        finally:
            session.close()
            server.shutdown()
            server.server_close()
            shutil.rmtree(tmp_dir, ignore_errors=True)


if __name__ == "__main__":
    unittest.main()
