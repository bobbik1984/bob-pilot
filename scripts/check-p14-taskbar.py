"""Opt-in live Explorer test. Only BobPilot drives input; Tk owns the disposable targets."""
import ctypes
import json
import os
from pathlib import Path
from queue import Queue
import subprocess
import sys
import tempfile
import threading
import time
import tkinter as tk
from uuid import uuid4


def standalone(exe, env, targets, pump):
    """Two real temporary visits with a loopback-only scripted model. Never replay."""
    from http.server import BaseHTTPRequestHandler, HTTPServer
    seen = []
    class Model(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            self.rfile.read(int(self.headers["Content-Length"]))
            index = len(seen)
            seen.append(ctypes.windll.user32.GetForegroundWindow())
            msg = {"role": "assistant", "content": "done"}
            if index < len(targets) and (index == 0 or seen[-1] == targets[index-1]):
                args = dict(hwnd=targets[index], temporary=True, taskbar_fallback=True,
                            taskbar_only=True)
                msg["tool_calls"] = [dict(id=f"t{index}", type="function", function=dict(
                    name="desktop_focus_window", arguments=json.dumps(args)))]
            body = json.dumps({"choices": [{"message": msg}]}).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    state = Path(env["BOB_PILOT_STATE_DIR"])
    with HTTPServer(("127.0.0.1", 0), Model) as server:
        cfg = dict(provider="fixture", model="fixture", vision=False, api_key=uuid4().hex,
                   base_url=f"http://127.0.0.1:{server.server_port}/v1")
        (state/"brain_config.json").write_text(json.dumps(cfg), encoding="utf-8")
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            with subprocess.Popen([exe, "ask", "Visit the two test windows temporarily"],
                                  stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                  creationflags=subprocess.CREATE_NO_WINDOW, encoding="utf-8", env=env) as proc:
                while proc.poll() is None:
                    pump(.012)
                reply = json.load(proc.stdout)
        finally:
            server.shutdown()
    events = [json.loads(line) for line in
              (state/"logs"/"audit.jsonl").read_text(encoding="utf-8").splitlines()]
    returns = [e for e in events if e["event"] == "focus_return"]
    print("standalone", reply["status"], "visited in order", seen[1:] == targets,
          "automatic return", [(r["status"], r["method"]) for r in returns])
    assert reply["ok"] and seen[1:] == targets and len(returns) == 1 and returns[0]["ok"]
    assert not ({"hwnd", "title", "process_name"} & returns[0].keys())


def require_idle():
    # Never start a fresh case in the middle of user input.
    data=(ctypes.c_uint32*2)(8,0)
    assert ctypes.windll.user32.GetLastInputInfo(ctypes.byref(data))
    idle=(ctypes.windll.kernel32.GetTickCount()-data[1]) & 0xffffffff
    if idle<3000:
        raise SystemExit("SKIP active user before fixture")


def run(exe, grouped, direct, second, ambiguous):
    require_idle()
    suffix = uuid4().hex[:8]
    assert ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID(
        "Local.WindowTest." + suffix) == 0
    root = None
    counts = [0, 0]

    def pointer():
        xy = (ctypes.c_long * 2)()
        if not ctypes.windll.user32.GetCursorPos(ctypes.byref(xy)):
            return None
        return tuple(xy)

    def make(win, idx):
        win.title("Window " + ("Alpha" if idx==0 else "Beta") + " " + suffix)
        win.geometry(f"320x160+{250+idx*370}+225")
        def click():
            counts[idx] += 1
            btn.configure(text="Checked")
        btn = tk.Button(win, text="Check", command=click)
        btn.pack(expand=True, fill="both")
        win.update()
        return win.title()
    def pump(seconds):
        end = time.monotonic()+seconds
        while time.monotonic()<end:
            if root is not None:
                root.update()
            time.sleep(.008)
    with tempfile.TemporaryDirectory(prefix="p14-live-") as temp:
        env = {k: os.environ[k] for k in ("SYSTEMROOT","WINDIR","TMP","TEMP","PATH") if k in os.environ}
        env.update(BOB_PILOT_STATE_DIR=temp, LOCALAPPDATA=temp, APPDATA=temp)
        p = subprocess.Popen([exe, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                             creationflags=subprocess.CREATE_NO_WINDOW, encoding="utf-8", stderr=subprocess.DEVNULL, env=env)
        def call(name, **args):
            p.stdin.write(json.dumps(dict(jsonrpc="2.0",id=1,method="tools/call",
                params=dict(name="pilot_desktop_"+name, arguments=args)))+"\n")
            p.stdin.flush()
            q=Queue()
            threading.Thread(target=lambda:q.put(p.stdout.readline()),daemon=True).start()
            end=time.monotonic()+14
            last = pointer() if name == "click" else None
            transitions = 0
            while q.empty() and time.monotonic()<end:
                pump(.009)
                if last is not None:
                    now = pointer()
                    transitions += int(now is not None and now != last)
                    last = now
            if name == "click":
                print("observed_pointer_transitions", transitions if last else "unavailable", flush=True)
            line=q.get(timeout=.2)
            assert line, "candidate exited"
            res=json.loads(json.loads(line)["result"]["content"][0]["text"])
            if name!="list_windows":
                print(name,{k:v for k,v in res.items() if k in (
                    "execution_status","method","status","shell_result","completed_inputs",
                    "duration_ms","set_foreground_returned","restoring","return_saved","diagnostics",
                    "restore_requested","was_minimized","shell_result","return_reason","shell_method","taskbar_dpi","target_monitor","auto_hide_hover")},flush=True)
            return res
        def observe():
            rows=call("list_windows",max_windows=100)["windows"]
            fg=next(((w["hwnd"],w["pid"]) for w in rows if w["is_foreground"]),None)
            return fg,{w["title"]:w for w in rows if w["pid"]==os.getpid()}
        try:
            pump(1)
            start,_=observe()
            if start is None:
                pump(1.5)
                start,_=observe()
            if start is None:
                raise RuntimeError("Original foreground absent or private")
            root = tk.Tk()
            root.withdraw()
            # Unique local icon so the fixture never shares another program's taskbar group.
            icon = tk.PhotoImage(width=32, height=32)
            for index, color in enumerate(("steelblue", "gold", "darkgreen", "coral")):
                icon.put(color, to=(index*8, 0, index*8+8, 32))
            root.iconphoto(True, icon)
            name=make(root,0)
            root.deiconify()
            pump(.28)
            if grouped:
                sibling=tk.Toplevel(root)
                other=make(sibling,1)
                if second:
                    name=other
            pump(1)
            if not grouped:
                root.iconify()
                pump(.55)
            pump(.5)
            orig,windows=observe()
            if orig != start and orig is not None and orig[1] == os.getpid():
                # Some launchers give the fixture the foreground on creation.
                # Only return from our own fixture to the exact pre-test window.
                rows=call("list_windows",max_windows=100)["windows"]
                assert any((w["hwnd"],w["pid"])==start for w in rows)
                require_idle()
                assert call("focus_window",hwnd=start[0])["ok"]
                pump(.35)
                orig,windows=observe()
            print("grouped",grouped,"own windows",len(windows),"original foreground still active",orig==start)
            assert orig==start and len(windows)==1+int(grouped)
            target=windows[name]["hwnd"]
            if "--standalone" in sys.argv:
                standalone(exe, env, [target, windows[other]["hwnd"]], pump)
                pump(.35)
                assert observe()[0] == orig and counts == [0,0]
                print("PASS standalone returned to original after two visits")
                return
            if not grouped:
                assert windows[name]["is_minimized"]
            args=dict(hwnd=target,temporary=True,taskbar_fallback=True)
            if direct or ambiguous:
                args["taskbar_only"]=True
            if ambiguous:
                sibling.title(name)
                pump(.5)
                res=call("focus_window",**args)
                assert not res["ok"] and res.get("shell_result")=="ambiguous_title"
                assert not res.get("completed_inputs") and counts==[0,0] and observe()[0]==orig
                print("PASS same-title group refused before input")
                return
            res=call("focus_window",**args)
            pump(.32)
            if not res.get("ok"):
                # The fixture's own event counters are still available after a pause.
                print("stopped without business click",counts)
                raise AssertionError(res.get("status"))
            active,_=observe()
            print("correct target",active==(target,os.getpid()))
            assert res["ok"] and active==(target,os.getpid()) and res.get("return_saved")
            assert observe()[0]==active
            result=call("click",hwnd=target,button="left",x_norm=500,y_norm=500)
            assert result["ok"],result.get("status")
            pump(.22)
            print("fixture clicks",counts)
            assert counts==([0,1] if second else [1,0]) and observe()[0]==active
            if "--changed" in sys.argv:
                # The same HWND now represents a different document. Do not take focus away.
                (sibling if second else root).title("Changed " + suffix)
                pump(.25)
                refusal=call("focus_window",hwnd=target,restore_previous=True)
                assert refusal["status"]=="target_changed" and not refusal["ok"]
                assert observe()[0]==active
                (sibling if second else root).title(name)
                pump(.2)
                assert not call("focus_window",hwnd=target,restore_previous=True)["ok"]
                assert observe()[0]==active
                print("PASS changed target refused, return consumed")
                return
            back=call("focus_window",hwnd=target,restore_previous=True)
            pump(.45)
            assert back.get("ok"),back.get("status")
            returned=observe()[0]==orig
            print("original restored",returned)
            assert back["ok"] and returned and back["hwnd"]==orig[0]
            assert not call("focus_window",hwnd=target,restore_previous=True)["ok"]
            assert observe()[0]==orig
            if direct:
                assert res["method"] in (["taskbar_thumbnail"] if grouped else ["taskbar_label","taskbar_logo"])
            print("PASS",flush=True)
        finally:
            if root is not None:
                root.destroy()
            p.stdin.close()
            code=p.wait(timeout=5)
            assert code==0


if __name__=="__main__":
    run(str(Path(sys.argv[1]).resolve(strict=True)),
        bool({"--group","--second","--ambiguous","--standalone"}.intersection(sys.argv)),
        "--taskbar" in sys.argv,"--second" in sys.argv,"--ambiguous" in sys.argv)
