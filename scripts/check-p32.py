"""Isolated headless form + candidate stdio. No personal browser, network or input."""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Thread
import time

sys.path.insert(0, str(Path(__file__).resolve().parent / "model-bench"))
from web_fixture import page

HTML = b"""<!doctype html><title>Synthetic P32</title>
<form id="apply" action="/accept"><input id="entry"><button type="submit">Apply</button></form>
<button type="button" aria-pressed="false" onclick="this.setAttribute('aria-pressed','true')">Expand</button>
<script>
const send=()=>{let x=new XMLHttpRequest(); x.open("POST","/accept",false); x.send("fixture")};
let button=document.querySelector("button");
document.querySelector("form").onsubmit=e=>{e.preventDefault();send()};
document.querySelector("input").onkeydown=e=>{if(e.key==="Enter")send()};
const click=button.click.bind(button);
button.click=()=>{click(); throw Error("synthetic lost result")};
</script>"""


class Form(BaseHTTPRequestHandler):
    count = 0

    def log_message(self, *args):
        pass

    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(HTML)

    def do_POST(self):
        assert self.path == "/accept"
        assert self.rfile.read(int(self.headers["Content-Length"])) == b"fixture"
        Form.count += 1
        self.send_response(204)
        self.end_headers()


@contextmanager
def client(exe, root):
    env = {k: os.environ[k] for k in ("TEMP", "TMP", "PATH", "WINDIR", "SYSTEMROOT")}
    env.update(LOCALAPPDATA=str(root), APPDATA=str(root), BOB_PILOT_STATE_DIR=str(root))
    p = subprocess.Popen([exe, "mcp"], env=env, cwd=root, stdin=subprocess.PIPE,
                         stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                         creationflags=subprocess.CREATE_NO_WINDOW, encoding="utf-8")

    def call(name, **args):
        req = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name="pilot_" + name, arguments=args))
        p.stdin.write(json.dumps(req) + "\n")
        p.stdin.flush()
        res = json.loads(p.stdout.readline())
        return json.loads(res["result"]["content"][0]["text"])

    try:
        yield call
    finally:
        p.stdin.close()
        assert p.wait(timeout=8) == 0


def review_fixture(exe, root, expected_id):
    # Only address the private HUD's dialog, holding this exact fixture ID.
    import importlib
    import win32gui as gui
    import win32con as wc
    ui = importlib.import_module("check-onboarding-trial")
    (root / "brain_config.json").write_text(json.dumps({
        "provider": "fixture", "model": "fixture", "api_key": "fixture",
        "base_url": "http://127.0.0.1:1/v1", "fallback_enabled": False
    }), encoding="utf-8")
    (root / "hud_prefs.json").write_text(json.dumps({
        "control_mode": "copilot", "browser_mode": "cdp_edge", "pin_input": True, "mouse_only": True
    }), encoding="utf-8")
    env = {k: os.environ[k] for k in ("TEMP", "TMP", "PATH", "WINDIR", "SYSTEMROOT")}
    env.update(LOCALAPPDATA=str(root), APPDATA=str(root), BOB_PILOT_STATE_DIR=str(root))
    p = subprocess.Popen([exe, "hud"], cwd=root, env=env, creationflags=subprocess.CREATE_NO_WINDOW)
    orb = ui.wait(lambda: ui.find(p.pid, ui.ORB), "fixture HUD")
    try:
        host = ui.wait(lambda: ui.find(p.pid, "BobPilotEditHostRs"), "edit host")
        edit = ui.wait(lambda: gui.FindWindowEx(host, 0, "EDIT", None), "edit")
        time.sleep(.4)
        for choice in [wc.IDNO, wc.IDYES]:
            gui.SendMessage(edit, wc.WM_SETTEXT, 0, "/review")
            gui.PostMessage(edit, wc.WM_KEYDOWN, wc.VK_RETURN, 0)
            dialog = ui.wait(lambda: ui.find(p.pid, "#32770"), "local review")
            texts = []
            gui.EnumChildWindows(dialog, lambda h, _: texts.append(gui.GetWindowText(h)), None)
            # UI shows only a suffix. Bind to the full ID inside this private fixture.
            pending=list((root / "pending-effects").glob("web-*.pending"))
            assert len(pending)==1 and pending[0].read_text(encoding='utf-8')==expected_id
            assert len(expected_id)==16 and not any(expected_id in t for t in texts)
            assert any(t.rstrip().endswith(expected_id[-4:]) for t in texts)
            gui.PostMessage(dialog, wc.WM_COMMAND, choice, 0)
            ui.wait(lambda: not gui.IsWindow(dialog), "dismiss")
            assert bool(list((root / "pending-effects").glob("*.pending"))) == (choice == wc.IDNO)
            assert Form.count == 1
    finally:
        dialog = ui.find(p.pid, "#32770")
        if dialog:
            gui.PostMessage(dialog, wc.WM_CLOSE, 0, 0)
        gui.PostMessage(orb, wc.WM_CLOSE, 0, 0)
        assert p.wait(timeout=8) == 0


def run(exe, root, port):
    (root / "hud_prefs.json").write_text(json.dumps({
        "control_mode": "copilot", "browser_mode": "cdp_edge"
    }), encoding="utf-8")
    with page(root / "edge", lambda *args, **kw: {"ok": True}) as web:
        web.js(f"location.replace('http://localhost:{port}/form'); true")
        for _ in range(60):
            if web.js("document.title") == "Synthetic P32":
                break
            time.sleep(.05)
        assert web.js("document.title") == "Synthetic P32", web.js("document.body.innerText.match(/ERR_[A-Z_]+/)?.[0] || document.readyState")
        common = dict(port=web.port, target_id=web.target)
        with client(exe, root) as call:
            v = call("browser_snapshot", port=web.port)
            assert v.get("evidence_kind") == "web_view", v.get("status")
            assert [el["id"] for el in v["elements"]] == ["b1", "b2", "b3"]
            r = call("browser_act", action="click", element_id="b2", **common)
            assert r.get("outcome_unknown") and Form.count == 1, (r.get("status"), Form.count)
            assert r["review_required"]
            pending_id = r["operation_id"]
        with client(exe, root) as call:
            assert call("modes", handoff="new_task")["ok"]
            for action in ("type", "click"):
                view = call("browser_snapshot", port=web.port)
                assert view["ok"] and view["subject_ref"] == v["subject_ref"]
                kw = dict(element_id="b1", press_enter=True, text="fixture") if action == "type" else dict(element_id="b2")
                r = call("browser_act", action=action, **kw, **common)
                assert r["status"] == "replay_blocked" and r["execution_status"] == "not_executed", r["status"]
            assert call("browser_snapshot", port=web.port)["ok"]
            result = call("browser_act", action="click", element_id="b3", **common)
            assert result["ok"] and result["readback_verified"], result.get("status")
            assert call("modes", handoff="status")["safety_review"]["pending_operations"] == 1
            assert Form.count == 1
        review_fixture(exe, root, pending_id)
        with client(exe, root) as call:
            assert call("modes", handoff="status")["safety_review"]["pending_operations"] == 0
            assert Form.count == 1
            assert call("browser_snapshot", port=web.port)["ok"]
            second = call("browser_act", action="type", element_id="b1", press_enter=True, text="new", **common)
            assert second["ok"] and second["replay_hold"] and Form.count == 2
        print("PASS local No preserves hold, Yes clears only that hold, no automatic repeat, new explicit operation succeeds")
        print("PASS one POST, unknown receipt, process restart, Enter + click blocked, read and unrelated action allowed")


if __name__ == "__main__":
    with TemporaryDirectory(prefix="p32-form-") as tmp, ThreadingHTTPServer(("127.0.0.1", 0), Form) as http:
        Thread(target=http.serve_forever, daemon=True).start()
        try:
            run(Path(sys.argv[1]).resolve(strict=True), Path(tmp), http.server_port)
        finally:
            http.shutdown()
