"""Real HUD restart and history controls using synthetic, process-local test data."""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from importlib import import_module
from pathlib import Path
import ctypes
import json
import os
import subprocess
import sys
import tempfile
import threading
import time

import win32con as wc
import win32crypt
import win32gui as gui
import win32process

fixture = import_module("check-onboarding-trial")
LONG = "项目测试记录，已核对计划，等待下一步安排。\n" * 200 + "P31-tail-marker"


def run(candidate, previous, root):
    calls = []
    replies = [LONG, "样本甲", "样本乙", "样本丙", "样本丁", LONG]

    class Model(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            self.rfile.read(int(self.headers["Content-Length"]))
            msg = {"role": "assistant", "content": replies[len(calls)]}
            calls.append(True)
            data = json.dumps({"choices": [{"message": msg, "finish_reason": "stop"}]}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    env = {k: v for k, v in os.environ.items() if not k.upper().endswith("_API_KEY")
           and not k.upper().startswith(("BOB_PILOT_", "BP_TEST_", "WEBVIEW2_"))}
    env["BOB_PILOT_STATE_DIR"] = str(root)
    path = root / "memory/history.dat"

    def turns():
        if not path.exists():
            return []
        blob = path.read_bytes()
        assert b"P31-tail-marker" not in blob and b"synthetic" not in blob
        return json.loads(win32crypt.CryptUnprotectData(blob, None, None, None, 1)[1])["turns"]

    @contextmanager
    def launch(exe, hover=False):
        prefs = dict(control_mode="observe", pin_input=True, mouse_only=True)
        if hover:
            # Place the temporary orb at the pointer. Never move the system mouse.
            x, y = gui.GetCursorPos()
            prefs.update(x=x - dx, y=y - dy)
        (root / "hud_prefs.json").write_text(json.dumps(prefs), encoding="utf-8")
        p = subprocess.Popen([str(exe), "hud"], env=env, cwd=root, creationflags=subprocess.CREATE_NO_WINDOW,
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        orb = fixture.wait(lambda: fixture.find(p.pid, fixture.ORB), "orb")
        try:
            host = fixture.wait(lambda: fixture.find(p.pid, "BobPilotEditHostRs"), "edit host")
            edit = fixture.wait(lambda: gui.FindWindowEx(host, 0, "EDIT", None), "edit")
            card = fixture.wait(lambda: fixture.find(p.pid, "BobPilotReplyCardRs"), "history card")
            assert all(win32process.GetWindowThreadProcessId(h)[1] == p.pid for h in (edit, orb, card))
            time.sleep(.35)
            yield orb, edit, card
        finally:
            gui.PostMessage(orb, wc.WM_CLOSE, 0, 0)
            assert p.wait(8) == 0

    def submit(text):
        gui.SendMessage(edit, wc.WM_SETTEXT, 0, text)
        gui.SendMessageTimeout(edit, wc.WM_KEYDOWN, wc.VK_RETURN, 0, wc.SMTO_ABORTIFHUNG, 3000)

    def click(x, y):
        a, _, b, _ = gui.GetWindowRect(card)
        scale = (b - a) / 350
        pos = (round(y * scale) << 16) | round(x * scale)
        gui.SendMessage(card, wc.WM_LBUTTONDOWN, 1, pos)
        gui.SendMessage(card, wc.WM_LBUTTONUP, 0, pos)

    with ThreadingHTTPServer(("127.0.0.1", 0), Model) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        (root / "brain_config.json").write_text(json.dumps({
            "provider": "fixture", "model": "fixture", "api_key": "local-fixture-only",
            "base_url": f"http://127.0.0.1:{server.server_port}/v1",
            "fallback_enabled": False, "supports_vision": False}), encoding="utf-8")
        with launch(previous) as (orb, edit, card):
            submit("synthetic legacy")
            old = fixture.wait(turns, "legacy vault")[0]["answer"]
            assert old.endswith("…") and len(old) == 2401, len(old)
        with launch(candidate) as (orb, edit, card):
            l, t, r, b = gui.GetWindowRect(orb)
            dx, dy = (r - l) // 2, round((b - t) * 50 / 92)
            for i in range(1, len(replies)):
                submit(f"synthetic project {i}")
                fixture.wait(lambda: len(turns()) == i + 1, "new encrypted turn")
                assert turns()[0]["answer"] == replies[i], len(turns()[0]["answer"])
            assert turns()[-1]["answer"] == old
            print("PASS 0.3.2 excerpt retained, DPAPI round trip", len(LONG), "characters")
        with launch(candidate, True) as (orb, edit, card):
            fixture.wait(lambda: gui.IsWindowVisible(card), "keep pointer still away from screen edges", 3)
            print("PASS fresh process hover restored reply without a request")
            click(50, 239)
            click(300, 239)
            click(175, 239)
            click(50, 239)
            click(120, 55)
            click(175, 239)
            gui.SendMessage(edit, wc.WM_SETTEXT, 0, "tail-marker")
            click(220, 16)
            buf = ctypes.create_unicode_buffer(64)
            ctypes.windll.user32.SendMessageW(edit, wc.WM_GETTEXT, len(buf), buf)
            assert buf.value == "/history tail-marker", "index search draft"
            submit(buf.value)
            time.sleep(.35)
            assert gui.IsWindowVisible(card)
            click(120, 55)
            submit("/history #1")
            time.sleep(.35)
            assert gui.IsWindowVisible(card) and turns()[0]["answer"] == LONG
        server.shutdown()
    assert len(calls) == len(turns()) == 6
    assert b"P31-tail-marker" not in (root / "logs/audit.jsonl").read_bytes()
    print("PASS native navigation, index, draft search, ID lookup. No extra model calls.")


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    with tempfile.TemporaryDirectory(prefix="bp-cards-") as td:
        run(Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2]).resolve(strict=True), Path(td))
