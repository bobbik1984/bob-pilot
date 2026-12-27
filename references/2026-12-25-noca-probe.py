"""Local, synthetic P31 research probe. Run from repository root on Windows."""
from pathlib import Path
import importlib, json, os, sys, tempfile, subprocess, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import win32con as wc
import win32gui as gui
import win32process
import win32crypt

sys.path.insert(0, str(Path("scripts").resolve()))
fixture = importlib.import_module("check-onboarding-trial")
exe = Path(sys.argv[1] if len(sys.argv) > 1 else "dist/bob-pilot.exe").resolve(strict=True)
windows = {}
markers = {"A": "Pineapple green", "B": "Coconut orange"}


def targets():
    for i, (k, marker) in enumerate(markers.items()):
        h = gui.CreateWindow("STATIC", "Synthetic " + k, wc.WS_OVERLAPPEDWINDOW,
                             80 + 330*i, 100, 300, 145, 0, 0, 0, None)
        gui.CreateWindow("STATIC", marker, wc.WS_CHILD | wc.WS_VISIBLE, 8, 22, 250, 42, h, 0, 0, None)
        gui.ShowWindow(h, wc.SW_SHOWNOACTIVATE)
        windows[k] = h
    gui.PumpMessages()


def trial(sequence, declare, cite=False):
    events, calls, observed_ids = [], [], []
    planned = [("plan_checks", {"checks": ["desktop_inspect_html"] * 2})] if declare else []
    for k in sequence:
        assert win32process.GetWindowThreadProcessId(windows[k])[1] == os.getpid()
        planned.append(("desktop_inspect_html", {"hwnd": windows[k]}))

    class Model(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            messages = request["messages"]
            tools = {t["function"]["name"] for t in request.get("tools", [])}
            for message in messages:
                if message.get("role") != "tool":
                    continue
                key = message["tool_call_id"]
                if key not in calls:
                    calls.append(key)
                    result = json.loads(message["content"])
                    observed = [k for k, marker in markers.items() if marker in message["content"]]
                    events.append((result.get("ok"), "".join(observed) or "-"))
                    if observed and result.get("subject_ref"):
                        observed_ids.append(result["observation_id"])
            if cite and len(calls) == len(sequence) and len(planned) == len(sequence):
                planned.append(("plan_checks", {"checks": ["desktop_inspect_html"] * len(sequence),
                                                 "observations": list(observed_ids)}))
            msg = {"role": "assistant", "content": "Both synthetic records checked."}
            if len(calls) < len(planned):
                tool, args = planned[len(calls)]
                assert tool in tools
                msg.update(content="", tool_calls=[{"id": "call"+str(len(calls)), "type": "function",
                           "function": {"name": tool, "arguments": json.dumps(args)}}])
            data = json.dumps({"choices": [{"message": msg, "finish_reason":
                               "tool_calls" if "tool_calls" in msg else "stop"}]}).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    with tempfile.TemporaryDirectory(prefix="bp-checklist-") as tmp, ThreadingHTTPServer(("127.0.0.1", 0), Model) as server:
        root = Path(tmp)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        env = {k: v for k, v in os.environ.items() if not k.upper().endswith("_API_KEY")
               and not k.upper().startswith(("BOB_PILOT_", "BP_TEST_", "WEBVIEW2_"))}
        env["BOB_PILOT_STATE_DIR"] = tmp
        (root / "brain_config.json").write_text(json.dumps({
            "provider": "fixture", "model": "fixture", "api_key": "local-fixture-only",
            "base_url": f"http://127.0.0.1:{server.server_port}/v1",
            "fallback_enabled": False, "supports_vision": False}), encoding="utf-8")
        (root / "hud_prefs.json").write_text(json.dumps({
            "control_mode": "observe", "pin_input": True, "mouse_only": True}), encoding="utf-8")
        p = subprocess.Popen([str(exe), "hud"], env=env, cwd=root, creationflags=subprocess.CREATE_NO_WINDOW,
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        orb = fixture.wait(lambda: fixture.find(p.pid, fixture.ORB), "orb")
        try:
            host = fixture.wait(lambda: fixture.find(p.pid, "BobPilotEditHostRs"), "host")
            edit = fixture.wait(lambda: gui.FindWindowEx(host, 0, "EDIT", None), "edit")
            assert win32process.GetWindowThreadProcessId(edit)[1] == p.pid
            time.sleep(.35)
            question = "Inspect the values in two synthetic windows A and B separately and compare them."
            gui.SendMessage(edit, wc.WM_SETTEXT, 0, question)
            gui.SendMessageTimeout(edit, wc.WM_KEYDOWN, wc.VK_RETURN, 0, wc.SMTO_ABORTIFHUNG, 3000)
            path = root / "memory/history.dat"
            fixture.wait(path.exists, "history")
            turn = json.loads(win32crypt.CryptUnprotectData(path.read_bytes(), None, None, None, 1)[1])["turns"][0]
            expected = ([(True, "-")] if declare else []) + [(True, key) for key in sequence]
            if cite:
                expected.append((True, "-"))
            assert events == expected, "Scheduled observations did not match actual observations"
            if "--verify-p32" in sys.argv:
                success = sequence in ("AB","BA")
                assert (turn["status"] == "ok") == success
                assert ("Both synthetic records checked." in turn["answer"]) == success
                assert len(set(observed_ids)) == len(sequence)
            print("plan", declare, "cited", cite, "sequence", sequence, "observed", events, "stored status", turn["status"],
                  "claim visible", "Both synthetic records checked." in turn["answer"], flush=True)
        finally:
            gui.PostMessage(orb, wc.WM_CLOSE, 0, 0)
            assert p.wait(8) == 0
            server.shutdown()


if __name__ == "__main__":
    threading.Thread(target=targets, daemon=True).start()
    fixture.wait(lambda: len(windows) == 2, "fixtures")
    try:
        for i in range(3):
            print("Round", i + 1, flush=True)
            for s, declared in [("AB", True), ("BA", True), ("A", True), ("AA", True), ("A", False)]:
                trial(s, declared)
            if "--verify-p32" in sys.argv:
                trial("AB", False, True)
    finally:
        for h in windows.values():
            gui.PostMessage(h, wc.WM_CLOSE, 0, 0)
