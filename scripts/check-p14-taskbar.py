"""Opt-in live Explorer test. Tk owns disposable targets. --takeover simulates a one-pixel user movement."""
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


def require_idle(timeout=0):
    # Never start a fresh case in the middle of user input.
    data=(ctypes.c_uint32*2)(8,0)
    end = time.monotonic() + timeout
    while True:
        assert ctypes.windll.user32.GetLastInputInfo(ctypes.byref(data))
        idle=(ctypes.windll.kernel32.GetTickCount()-data[1]) & 0xffffffff
        if idle>=3000:
            return
        if time.monotonic() >= end:
            raise SystemExit("SKIP active user before fixture")
        time.sleep(.2)


def run(exe, grouped, direct, second, ambiguous):
    require_idle(45 if "--wait-idle" in sys.argv else 0)
    suffix = uuid4().hex[:8]
    assert ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID(
        "Local.WindowTest." + suffix) == 0
    source = None
    root = None
    counts = [0, 0]
    moved = []
    wheel = []
    take_over = False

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
            if take_over and not moved:
                import win32gui
                def nudge():
                    point=pointer()
                    assert point and win32gui.GetForegroundWindow()==target
                    x,y=point
                    dst=(x+1,y)
                    for spot in (point,dst):
                        assert win32gui.GetAncestor(win32gui.WindowFromPoint(spot),2)==target
                    assert not ctypes.windll.user32.GetAsyncKeyState(1)&0x8000
                    assert pointer()==point and ctypes.windll.user32.SetCursorPos(*dst)
                    moved.append(dst)
                root.after(120,nudge)
        btn = tk.Button(win, text="Check", command=click)
        btn.bind("<MouseWheel>",lambda event:wheel.append(event.delta))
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
            if "--pointer" in sys.argv:
                # A generated origin with a stable title. Never try to return
                # to a changing document in the user's application.
                require_idle()
                source=subprocess.Popen([sys.executable,"-B","-X","utf8",__file__,"--source",suffix],
                    stdin=subprocess.PIPE,stdout=subprocess.PIPE,encoding="utf-8",
                    creationflags=subprocess.CREATE_NO_WINDOW)
                start=(int(source.stdout.readline()),source.pid)
                pump(.4)
                if observe()[0]!=start:
                    require_idle()
                    # Click the blank synthetic origin only if fully exposed.
                    import win32api,win32gui,win32process
                    l,t,r,b=win32gui.GetWindowRect(start[0])
                    point=((l+r)//2,(t+b)//2)
                    def exposed():
                        return win32gui.GetAncestor(win32gui.WindowFromPoint(point),2)==start[0] and win32process.GetWindowThreadProcessId(start[0])[1]==source.pid
                    assert exposed()
                    win32api.SetCursorPos(point)
                    pump(.15)
                    assert pointer()==point and exposed()
                    assert not any(win32api.GetAsyncKeyState(k)&0x8000 for k in (1,2,16,17,18,91,92))
                    win32api.mouse_event(2,0,0)
                    win32api.mouse_event(4,0,0)
                    pump(1.8)
            orig,windows=observe()
            if "--pointer" not in sys.argv and orig != start and orig is not None and orig[1] == os.getpid():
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
            origin=pointer()
            assert origin
            res=call("focus_window",**args)
            pump(.32)
            if not res.get("ok"):
                # The fixture's own event counters are still available after a pause.
                print("stopped without business click",counts)
                raise AssertionError(res.get("status"))
            if "--pointer" in sys.argv:
                assert pointer()==origin, "taskbar left pointer behind"
                print("PASS taskbar returned to original pixel")
            active,_=observe()
            print("correct target",active==(target,os.getpid()))
            assert res["ok"] and active==(target,os.getpid()) and res.get("return_saved")
            assert observe()[0]==active
            result=call("click",hwnd=target,button="left",x_norm=500,y_norm=500)
            assert result["ok"],result.get("status")
            pump(.22)
            print("fixture clicks",counts)
            assert counts==([0,1] if second else [1,0]) and observe()[0]==active
            if "--pointer" in sys.argv:
                assert pointer()==origin
                assert call("scroll",hwnd=target,x_norm=450,y_norm=600,dy=120)["ok"]
                pump(.18)
                assert pointer()==origin and len(wheel)==1
                assert call("drag",hwnd=target,x1_norm=300,y1_norm=560,x2_norm=640,y2_norm=620)["ok"]
                pump(.18)
                assert pointer()==origin and observe()[0]==active
                print("PASS click, wheel and drag returned to original pixel")
                before=sum(counts)
                steps=[dict(op="click",x_norm=300,y_norm=500),dict(op="sleep",ms=550)]
                if "--takeover" in sys.argv:
                    take_over=True
                    assert call("batch",hwnd=target,steps=steps)["ok"]
                    assert len(moved)==1 and pointer()==moved[0] and sum(counts)==before+1
                    print("PASS external one-pixel move retained, no snap back")
                    return
                steps.append(dict(op="click",x_norm=630,y_norm=500))
                assert call("batch",hwnd=target,steps=steps)["ok"]
                pump(.18)
                assert sum(counts)==before+2 and pointer()==origin
                print("PASS two-click batch returned to original pixel")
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
            if "--pointer" in sys.argv:
                assert pointer()==origin
            assert not call("focus_window",hwnd=target,restore_previous=True)["ok"]
            assert observe()[0]==orig
            if direct:
                assert res["method"] in (["taskbar_thumbnail"] if grouped else ["taskbar_label","taskbar_logo"])
            print("PASS",flush=True)
        finally:
            if root is not None:
                root.destroy()
            if source is not None:
                source.stdin.close()
                source.wait(timeout=5)
            p.stdin.close()
            code=p.wait(timeout=5)
            assert code==0


if __name__=="__main__" and sys.argv[1:2]==["--source"]:
    assert ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID("Local.Source."+sys.argv[2])==0
    host=tk.Tk()
    host.title("Pointer origin "+sys.argv[2])
    host.geometry("300x150+230+530")
    tk.Label(host,text="Pointer return test").pack(expand=True)
    host.update()
    print(ctypes.windll.user32.GetAncestor(host.winfo_id(),2),flush=True)
    done=threading.Event()
    def listen():
        sys.stdin.read()
        done.set()
    threading.Thread(target=listen,daemon=True).start()
    while not done.wait(.01):
        host.update()
    host.destroy()
elif __name__=="__main__":
    run(str(Path(sys.argv[1]).resolve(strict=True)),
        bool({"--group","--second","--ambiguous","--standalone"}.intersection(sys.argv)),
        "--taskbar" in sys.argv,"--second" in sys.argv,"--ambiguous" in sys.argv)
