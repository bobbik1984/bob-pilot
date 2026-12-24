"""Standalone foreground handback. Synthetic windows, no keystrokes or clicks."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from uuid import uuid4

import win32con as wc
import win32gui as gui


def pump(delay):
    end = time.monotonic() + delay
    while time.monotonic() < end:
        gui.PumpWaitingMessages()
        time.sleep(.004)


def check(exe, origin, target, changed):
    marker = uuid4().hex
    gui.SetWindowText(target, marker)
    gui.ShowWindow(target, wc.SW_SHOWMINNOACTIVE)
    gui.ShowWindow(origin, wc.SW_SHOWMINNOACTIVE)
    gui.ShowWindow(origin, wc.SW_RESTORE)
    pump(.4)
    assert gui.GetForegroundWindow() == origin and gui.IsIconic(target), "fixture needs foreground"
    visits = []
    change = threading.Event()
    ready = threading.Event()

    class Model(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            self.rfile.read(int(self.headers["Content-Length"]))
            visits.append(gui.GetForegroundWindow())
            msg = {"role": "assistant", "content": "done"}
            if len(visits) == 1 and visits[0] == origin:
                args = dict(hwnd=target, temporary=True)
                msg["tool_calls"] = [dict(id="t1", type="function", function=dict(
                    name="desktop_focus_window", arguments=json.dumps(args)))]
            elif changed and visits[-1] == target:
                change.set()
                assert ready.wait(2)
            body = json.dumps({"choices": [{"message": msg}]}).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    with tempfile.TemporaryDirectory(prefix="p23-return-") as temp, HTTPServer(("127.0.0.1", 0), Model) as server:
        env = {k: os.environ[k] for k in ("SYSTEMROOT", "WINDIR", "TMP", "TEMP", "PATH") if k in os.environ}
        env.update(BOB_PILOT_STATE_DIR=temp, LOCALAPPDATA=temp, APPDATA=temp, USERPROFILE=temp)
        cfg = dict(provider="fixture", model="fixture", vision=False, api_key=uuid4().hex,
                   base_url=f"http://127.0.0.1:{server.server_port}/v1")
        (Path(temp)/"brain_config.json").write_text(json.dumps(cfg), encoding="utf-8")
        (Path(temp)/"hud_prefs.json").write_text(json.dumps(dict(control_mode="copilot")), encoding="utf-8")
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            with subprocess.Popen([exe, "ask", "Visit the fixture temporarily"], env=env, stdout=subprocess.PIPE,
                                  stderr=subprocess.DEVNULL, creationflags=subprocess.CREATE_NO_WINDOW, encoding="utf-8") as proc:
                while proc.poll() is None:
                    pump(.01)
                    if change.is_set() and not ready.is_set():
                        gui.SetWindowText(target, "different " + marker)
                        ready.set()
                reply = json.load(proc.stdout)
                pump(.2)
        finally:
            server.shutdown()
        events = (Path(temp)/"logs/audit.jsonl").read_text(encoding="utf-8").splitlines()
        result = [e for e in map(json.loads, events) if e["event"] == "focus_return"]
        print("two visits", visits == [origin,target], reply["status"], [(e["status"],e["method"],e["reason"]) for e in result])
        assert visits == [origin, target] and reply["ok"] and len(result) == 1
        assert result[0]["ok"] == (not changed)
        if changed:
            assert result[0]["reason"] == "visited_window_changed"
        assert gui.GetForegroundWindow() == (target if changed else origin)


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve(strict=True) if len(sys.argv) > 1 else Path(__file__).resolve().parents[1]/"dist"/"bob-pilot-p23d-preview.exe"
    windows = [gui.CreateWindow("STATIC", "BobPilot " + name, wc.WS_OVERLAPPEDWINDOW,
                                80+idx*350, 100, 320, 180, 0, 0, 0, None)
               for idx,name in enumerate(["origin", "target"])]
    try:
        for changed in (False, True):
            check(binary, *windows, changed)
        print("PASS standalone handback and changed document refusal")
    finally:
        for hwnd in reversed(windows):
            gui.DestroyWindow(hwnd)
