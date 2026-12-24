"""Opt-in HUD test. Opens a synthetic page in the default browser, no public requests."""
import json
import os
import sys
import threading
import time
import tempfile
import ctypes
from importlib import import_module
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from uuid import uuid4
import win32process as wp

fixture = import_module("check-onboarding-trial")
gui, wc = fixture.gui, fixture.wc
marker = "BobPilot-" + uuid4().hex[:12]
exe = Path(__file__).resolve().parents[1]/"dist"/"bob-pilot-p23d-preview.exe"
if "--debug" in sys.argv:
    exe = exe.with_name("bob-pilot-p23d-debug-preview.exe")
seen = []
hits = []


class Model(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send_body(self, body, kind):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/?q=" + marker:
            hits.append(1)
        self.send_body(f"<title>{marker}</title><h1>Test result</h1>".encode("utf-8"), "text/html")

    def do_POST(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        index = len(seen)
        seen.append(gui.GetForegroundWindow())
        msg = {"role":"assistant", "content":"done"}
        if index == 0:
            name = "browser_open_url"
            args = {"url":f"http://127.0.0.1:{self.server.server_port}/?q={marker}"}
        elif index == 1:
            def find():
                wins = []
                gui.EnumWindows(lambda h, _: wins.append(h) if gui.IsWindowVisible(h) and marker in gui.GetWindowText(h) else None, None)
                return wins[0] if len(wins)==1 else None
            target = fixture.wait(find, "no fixture page", 6)
            time.sleep(.45)
            assert marker in gui.GetWindowText(target)
            fg = gui.GetForegroundWindow()
            print("page directly active", target == fg, "owned surface", gui.GetWindow(fg, wc.GW_OWNER) == target)
            name = "desktop_zoom_crop"
            args = dict(hwnd=target, x1_norm=25, y1_norm=255, x2_norm=450, y2_norm=735)
        if index < 2:
            msg["tool_calls"] = [dict(id=f"t{index}", type="function", function=dict(name=name, arguments=json.dumps(args)))]
        self.send_body(json.dumps({"choices":[{"message":msg}]}).encode("utf-8"),"application/json")


def run(folder, server, origin):
    for key in list(os.environ):
        if key.upper().startswith(("BOB_PILOT_", "WEBVIEW2_", "BP_TEST_")) or key.upper().endswith("_API_KEY"):
            os.environ.pop(key)
    root = folder / "bob-pilot"
    root.mkdir()
    cfg = dict(provider="fixture", model="fixture", vision=True, supports_vision=True, api_key=uuid4().hex,
               base_url=f"http://127.0.0.1:{server.server_port}/v1")
    (root/"brain_config.json").write_text(json.dumps(cfg),encoding="utf-8")
    (root/"hud_prefs.json").write_text(json.dumps(dict(control_mode="auto")),encoding="utf-8")
    # The OS protocol handler inherits our environment. Redirect only BobPilot,
    # never the browser's account, profile, or extension directory.
    os.environ["BOB_PILOT_STATE_DIR"] = str(root)
    handle, pid = fixture.launch(exe)
    try:
        fixture.wait(lambda:fixture.find(pid,fixture.ORB),"orb",8)
        time.sleep(.5)
        assert gui.GetForegroundWindow()==origin, "foreground changed before submission"
        fixture.click_orb(pid)
        host = fixture.wait(lambda:fixture.find(pid,"BobPilotEditHostRs"),"host",4)
        child = fixture.wait(lambda:gui.FindWindowEx(host,0,"Edit",None),"edit",4)
        time.sleep(.3)
        assert (root/"logs/audit.jsonl").exists(), "isolated state root required"
        assert wp.GetWindowThreadProcessId(child)[1]==pid and gui.IsWindowVisible(child) and not gui.GetWindowText(child)
        assert ctypes.windll.user32.SendMessageW(child,wc.WM_SETTEXT,0,ctypes.c_wchar_p("Web search for a fixture"))
        gui.PostMessage(child,wc.WM_KEYDOWN,13,0)
        start = time.monotonic()
        old = None
        audit = root/"logs/audit.jsonl"
        while time.monotonic()-start<24:
            gui.PumpWaitingMessages()
            now = gui.GetForegroundWindow()
            if now!=old:
                old = now
                print(round(time.monotonic()-start,2), "origin" if now==origin else gui.GetClassName(now) if now else "none")
            events = [json.loads(x) for x in audit.read_text(encoding="utf-8").splitlines()] if audit.exists() else []
            if any(e["event"]=="task_end" for e in events):
                break
            time.sleep(.03)
        print([(e["event"],e.get("status"),e.get("reason"),e.get("method"),e.get("steps")) for e in events])
        print("original",gui.GetForegroundWindow()==origin, "page requests",len(hits))
        assert any(e["event"]=="task_end" and e["ok"] for e in events)
        assert len(hits)==1 and gui.GetForegroundWindow()==origin
        assert any(e["event"]=="focus_return" and e["ok"] for e in events)
    finally:
        fixture.close_fixture(pid,handle)


if __name__ == "__main__":
    if "--open-test-tab" not in sys.argv:
        raise SystemExit("Opt in with --open-test-tab to open one loopback URL in your default browser.")
    with tempfile.TemporaryDirectory(prefix="bp-test-search-",ignore_cleanup_errors=True) as tmp, ThreadingHTTPServer(("127.0.0.1",0),Model) as server:
        threading.Thread(target=server.serve_forever,daemon=True).start()
        origin = gui.CreateWindow("STATIC", "Search origin", wc.WS_OVERLAPPEDWINDOW,
                                  90, 90, 330, 150, 0, 0, 0, None)
        try:
            gui.ShowWindow(origin,wc.SW_SHOWMINNOACTIVE)
            gui.ShowWindow(origin,wc.SW_RESTORE)
            gui.PumpWaitingMessages()
            start=gui.GetForegroundWindow()
            assert start==origin, "fixture needs foreground"
            run(Path(tmp),server,start)
        finally:
            gui.DestroyWindow(origin)
            server.shutdown()
