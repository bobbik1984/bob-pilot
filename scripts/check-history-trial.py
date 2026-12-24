"""Exercise two independent HUD launches and a synthetic window. No paid service or desktop input."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from importlib import import_module
from pathlib import Path
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
import win32gui as gui
import win32con as wc
import win32process

fixture = import_module("check-onboarding-trial")


def run(exe, root, over_reminder=False, check_pause=False, check_review=False, fallback=False, refusal=False, baseline=False):
    refusal = refusal or baseline
    fallback = fallback or refusal
    check_review = check_review or fallback
    owner = []
    seen = []
    tools = []
    marker = "Alpha [2] Beta [1] Other [0]" if check_review else "sample-A 12 versus sample-B 15"

    if fallback:
        marker = "A[1] B[1] C[1] D[1] E[1] Other[0]"

    def window():
        hwnd = gui.CreateWindow("STATIC", "Synthetic conversation", wc.WS_OVERLAPPEDWINDOW,
                                80, 80, 390, 180, 0, 0, 0, None)
        gui.CreateWindow("STATIC", marker, wc.WS_CHILD | wc.WS_VISIBLE, 16, 28, 350, 48, hwnd, 0, 0, None)
        gui.ShowWindow(hwnd, wc.SW_SHOWNOACTIVATE)
        owner.append(hwnd)
        gui.PumpMessages()

    class LocalModel(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])).decode("utf-8"))
            has_source = marker in json.dumps(body["messages"])
            seen.append((bool(body.get("tools")), has_source))
            msg = {"role": "assistant", "content": "fixture summary"}
            if len(seen) == 1:
                tools.extend(t["function"]["name"] for t in body.get("tools", []))
                msg.update(content="", tool_calls=[{"id": "local", "type": "function", "function": {
                    "name": "desktop_focus_window" if check_pause else "desktop_inspect_html", "arguments": json.dumps({"hwnd": owner[0]})}}])
            elif fallback:
                assert has_source
                assert len(seen) <= 4
                msg["content"] = "Other is unrelated. Only previews. Which chats should I open?"
                if len(seen) == 4:
                    assert not body.get("tools")
                    if not refusal:
                        msg["content"] = json.dumps({
                            "outcome": "review", "hwnd": owner[0], "threads": [
                                {"label": name, "unread": 1, "x_norm": 100, "y_norm": 200 + 130*i}
                                for i, name in enumerate("ABCDE")]})
            elif check_review and len(seen) == 2:
                assert any(t["function"]["name"] == "request_unread_review" for t in body["tools"])
                assert not any(t["function"]["name"] == "desktop_click" for t in body["tools"])
                msg.update(content="", tool_calls=[{"id": "review", "type": "function", "function": {
                    "name": "request_unread_review", "arguments": json.dumps({
                        "hwnd": owner[0], "threads": [
                            {"label": "Alpha", "unread": 2, "x_norm": 100, "y_norm": 200},
                            {"label": "Beta", "unread": 1, "x_norm": 100, "y_norm": 320}]})}}])
            elif len(seen) == 3:
                msg["content"] = (json.dumps({"outcome": "count", "badge": 1, "visible": 1})
                                  if check_pause or over_reminder else "fixture comparison")
            response = {"choices": [{"message": msg, "finish_reason":
                        "tool_calls" if "tool_calls" in msg else "stop"}]}
            if over_reminder:
                response["usage"] = {"prompt_tokens": 30000, "completion_tokens": 20}
            data = json.dumps(response).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    def submit(pid, text):
        host = fixture.wait(lambda: fixture.find(pid, "BobPilotEditHostRs"), "edit host")
        edit = fixture.wait(lambda: gui.FindWindowEx(host, 0, "EDIT", None), "edit")
        assert win32process.GetWindowThreadProcessId(edit)[1] == pid
        gui.SendMessage(edit, wc.WM_SETTEXT, 0, text)
        gui.SendMessageTimeout(edit, wc.WM_KEYDOWN, wc.VK_RETURN, 0, wc.SMTO_ABORTIFHUNG, 3000)

    with ThreadingHTTPServer(("127.0.0.1", 0), LocalModel) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        threading.Thread(target=window, daemon=True).start()
        fixture.wait(lambda: owner, "fixture window")
        env = {k: v for k, v in os.environ.items() if not k.upper().endswith("_API_KEY")
               and not k.upper().startswith(("BOB_PILOT_", "BP_TEST_", "WEBVIEW2_"))}
        env.update(BOB_PILOT_STATE_DIR=str(root))
        (root / "brain_config.json").write_text(json.dumps({
            "provider": "fixture", "model": "fixture", "api_key": "local-fixture-only",
            "base_url": f"http://127.0.0.1:{server.server_port}/v1",
            "max_task_usd": 0.02, "fallback_enabled": False, "supports_vision": False}), encoding="utf-8")
        (root / "hud_prefs.json").write_text(json.dumps({
            "control_mode": "observe", "pin_input": True, "mouse_only": True}), encoding="utf-8")
        if check_pause:
            subprocess.run(["cargo", "test", "--offline", "--manifest-path",
                            str(Path(__file__).resolve().parents[1] / "rust/Cargo.toml"),
                            "hitl::read_resume::tests::native_uia_cooldown_resume", "--", "--ignored", "--exact"],
                           env=dict(env, BP_TEST_STATIC=str(owner[0]), BP_TEST_OWNER=str(os.getpid())),
                           check=True, timeout=120)
        path = root / "memory/history.dat"
        try:
            prompt = (f"Read unread messages in the synthetic conversation hwnd={owner[0]}"
                      if over_reminder else "Read messages in the synthetic conversation")
            if check_pause:
                prompt = "看看模拟聊天有没有未读信息 synthetic"
            prompts = [prompt, "#1 compare"]
            if check_review:
                prompts = ["看一下润工作有没有未读信息，帮我看看哪些重要"]
            for i, text in enumerate(prompts):
                process = subprocess.Popen([str(exe), "hud"], env=env, cwd=root,
                                           creationflags=subprocess.CREATE_NO_WINDOW,
                                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                orb = None
                try:
                    orb = fixture.wait(lambda: fixture.find(process.pid, fixture.ORB), "candidate HUD")
                    time.sleep(.35)
                    previous = path.read_bytes() if path.exists() else None
                    if i:
                        submit(process.pid, "/history synthetic")
                        time.sleep(.35)
                        assert len(seen) == (3 if check_pause or over_reminder else 2) and path.read_bytes() == previous
                    submit(process.pid, text)
                    if check_review and not refusal:
                        def find_prompt():
                            result = []
                            def visit(hwnd, _):
                                if win32process.GetWindowThreadProcessId(hwnd)[1] != process.pid:
                                    return
                                if gui.GetClassName(hwnd).lower() != "static" or not gui.IsWindowVisible(hwnd):
                                    return
                                if all(gui.FindWindowEx(hwnd, 0, "Button", label)
                                       for label in ("打开并分析", "仅看预览", "取消")):
                                    result.append(hwnd)
                            gui.EnumWindows(visit, None)
                            return result[0] if result else None
                        panel = fixture.wait(find_prompt, "review decision panel")
                        assert gui.GetForegroundWindow() != owner[0]
                        gui.PostMessage(panel, wc.WM_CLOSE, 0, 0)  # cancel only
                        print("PASS original request -> visible three-way choice -> close without grant")
                    fixture.wait(lambda: path.exists() and path.read_bytes() != previous, "history write")
                    assert all(s not in path.read_bytes() for s in
                               [marker.encode(), b"fixture summary", b"fixture comparison", text.encode()])
                    if i == 0:
                        expected = [(True, False), (True, True)]
                        if check_pause or over_reminder:
                            expected.append((True, True))
                        if baseline:
                            expected.append((True, True))
                        elif fallback:
                            expected.extend([(True, True), (False, True)])
                        assert seen == expected, seen
                        if check_pause:
                            assert tools and set(tools) <= {"desktop_list_windows", "desktop_capture_window",
                                                           "desktop_zoom_crop", "desktop_inspect_html"}, tools
                            assert gui.GetForegroundWindow() != owner[0]
                            print("PASS unsolicited focus request handled as passive window read")
                    else:
                        assert seen[3 if check_pause or over_reminder else 2:] == [(False, True)], seen
                    if check_review:
                        assert len(seen) == (3 if baseline else 4 if fallback else 2)
                        continue
                    print("PASS", ["window text -> encrypted record", "relaunch -> local lookup -> tool-free source recall"][i])
                finally:
                    if orb:
                        gui.PostMessage(orb, wc.WM_CLOSE, 0, 0)
                    assert process.wait(8) == 0
            audit = (root / "logs/audit.jsonl").read_text(encoding="utf-8")
            assert marker not in audit and "fixture summary" not in audit
            if baseline:
                assert any('"task_end"' in line and json.loads(line).get("ok") is True
                           for line in audit.splitlines()), "Did not reproduce pre-fix behavior"
                print("REPRODUCED baseline accepted second prose reply without local review")
            elif fallback:
                assert "Which chats" not in audit
                assert any('"task_end"' in line and json.loads(line).get("ok") is False
                           for line in audit.splitlines()), "Unexpected task completion"
                print("PASS no false success after " + ("model refusal" if refusal else "two prose replies and cancelled local review"))
            if over_reminder:
                ledger = json.loads((root / "budget_ledger.json").read_text(encoding="utf-8"))
                assert ledger["monthly_spend_usd"] >= 0.09
                print("PASS scoped read and follow-up after exceeding simulated task reminder")
            print("PASS no excerpts in audit")
        finally:
            gui.PostMessage(owner[0], wc.WM_CLOSE, 0, 0)
            server.shutdown()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="bp-history-") as directory:
        run(Path(sys.argv[1]).resolve(strict=True), Path(directory), "--over-reminder" in sys.argv[2:],
            "--check-pause" in sys.argv[2:], "--check-review" in sys.argv[2:],
            "--check-review-fallback" in sys.argv[2:], "--check-refusal" in sys.argv[2:], "--baseline-prose" in sys.argv[2:])
