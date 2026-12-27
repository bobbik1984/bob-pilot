"""P29. Exercise the candidate over stdio on temporary native windows only."""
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
import win32api as api
import win32con as wc
import win32gui as gui

user = ctypes.windll.user32
user.SetProcessDpiAwarenessContext(-4)
now = time.monotonic
getpos = gui.GetCursorPos
front = gui.GetForegroundWindow


def pump(seconds):
    end = now() + seconds
    while now() < end:
        gui.PumpWaitingMessages()
        time.sleep(.003)


def run(exe, root):
    monitors = [api.GetMonitorInfo(m[0])["Work"] for m in api.EnumDisplayMonitors()]
    print("active work areas", monitors, flush=True)
    a, b = monitors[0], monitors[-1]
    if len(monitors) == 1:
        assert a[2]-a[0] > 1080
    limit=now()+30
    while True:
        stamp=(ctypes.c_uint*2)(8,0)
        assert user.GetLastInputInfo(stamp)
        if (ctypes.windll.kernel32.GetTickCount()-stamp[1]) % (2**32) >= 2500:
            break
        assert now()<limit, "desktop busy before fixture startup"
        pump(.1)
    old, old_pos = front(), getpos()
    windows = []
    clicks = []
    during = []
    def wnd(h, msg, wp, lp):
        if msg == wc.WM_COMMAND and (wp >> 16) == wc.LBN_SELCHANGE:
            clicks.append(now())
            # Simulate a human moving inside the same list just after the click.
            if during and front()==target and gui.WindowFromPoint(getpos())==lb:
                x,y=during[0]
                vx,vy,vw,vh=[user.GetSystemMetrics(k) for k in range(76,80)]
                if gui.WindowFromPoint((x,y))==lb:
                    api.mouse_event(0xC001,int((x-vx+.5)*65536/vw),int((y-vy+.5)*65536/vh),0,0)
        return gui.DefWindowProc(h, msg, wp, lp)
    c = gui.WNDCLASS()
    c.hInstance = api.GetModuleHandle(None)
    c.lpszClassName = "BobPilotConcurrentFixture"
    c.lpfnWndProc = wnd
    c.hbrBackground = wc.COLOR_WINDOW + 1
    gui.RegisterClass(c)

    def panel(title, area, right=False, top=0):
        x = area[2]-490 if right else area[0]+45
        y = area[1]+65+top
        h = gui.CreateWindow(c.lpszClassName, title, wc.WS_OVERLAPPEDWINDOW, x,y,440,340,0,0,c.hInstance,None)
        windows.append(h)
        gui.ShowWindow(h,wc.SW_SHOWNORMAL if not right and not top else wc.SW_SHOWNOACTIVATE)
        return h

    target = panel("BobPilot P29 - B",b,True)
    lb = gui.CreateWindow("LISTBOX","",wc.WS_CHILD|wc.WS_VISIBLE|wc.WS_VSCROLL|wc.LBS_NOTIFY,
                           25,25,345,238,target,42,c.hInstance,None)
    for i in range(70):
        gui.SendMessage(lb,wc.LB_ADDSTRING,0,"Sample row %02d" % i)
    left = panel("BobPilot P29 - A",a)
    alternate = panel("BobPilot P29 - C",a,False,98)
    gui.ShowWindow(alternate,wc.SW_HIDE)
    edit = gui.CreateWindow("EDIT","",wc.WS_CHILD|wc.WS_VISIBLE|wc.WS_BORDER,20,12,250,30,left,44,c.hInstance,None)
    env = {k:os.environ[k] for k in ("SYSTEMROOT","WINDIR","TMP","TEMP","PATH") if k in os.environ}
    env.update(BOB_PILOT_STATE_DIR=str(root),LOCALAPPDATA=str(root),APPDATA=str(root))
    (root/"hud_prefs.json").write_text(json.dumps({"control_mode":"copilot"}),encoding="utf-8")
    def session():
        return subprocess.Popen([exe,"mcp"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                         creationflags=subprocess.CREATE_NO_WINDOW,encoding="utf-8",env=env)
    p = session()
    q = Queue()
    def request(tool, args, activity=None):
        p.stdin.write(json.dumps({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":"pilot_desktop_"+tool,"arguments":args}})+"\n")
        p.stdin.flush()
        threading.Thread(target=lambda:q.put(p.stdout.readline()),daemon=True).start()
        start = now()
        while q.empty() and now()-start < (40 if "--long-gap" in sys.argv else 24):
            pump(.006)
            if activity:
                activity(now()-start)
        response = json.loads(q.get(timeout=.2))
        data = json.loads(next(b["text"] for b in response["result"]["content"] if b["type"]=="text"))
        pump(.14)
        print(tool, {k:data.get(k) for k in ("status","execution_status","method","wait_ms","borrow_ms",
            "separate_monitor","pointer_returned","focus_returned","keyboard_focus_returned","user_intervened","readback_verified")
            if k in data},flush=True)
        return data

    def activate(h):
        gui.ShowWindow(h,wc.SW_SHOW)
        if front()!=h:
            user.SetForegroundWindow(h)
            pump(.15)
        assert front()==h, "fixture needs foreground, no input dispatched"
        gui.SetFocus(h)
        pump(.08)
        assert front()==h, "fixture not foreground"
    owned = None
    def move(h,i):
        nonlocal owned
        assert front()==h and (owned is None or getpos()==owned), "user takeover"
        pos=gui.ClientToScreen(h,(82+i%110,146))
        assert gui.WindowFromPoint(pos)==h
        # Absolute movements stay inside fixture A or C. No keyboard or click injection by the harness.
        vx,vy,vw,vh = [user.GetSystemMetrics(k) for k in range(76,80)]
        api.mouse_event(0xC001, int((pos[0]-vx+.5)*65536/vw),int((pos[1]-vy+.5)*65536/vh),0,0)
        pump(.015)
        owned=getpos()
        assert gui.WindowFromPoint(owned)==h
    def args(y):
        rect = (ctypes.c_long*4)()
        assert ctypes.windll.dwmapi.DwmGetWindowAttribute(target,9,ctypes.byref(rect),16)==0
        x0,y0,x1,y1=rect
        pt=gui.ClientToScreen(lb,(120,y))
        assert gui.WindowFromPoint(pt)==lb
        return dict(hwnd=target,cooperative=True,x_norm=(pt[0]-x0)*1000/(x1-x0-1),y_norm=(pt[1]-y0)*1000/(y1-y0-1))
    try:
        activate(left)
        move(left,2)
        before=gui.SendMessage(lb,wc.LB_GETTOPINDEX,0,0)
        result=request("scroll",dict(args(70),dy=120))
        after=gui.SendMessage(lb,wc.LB_GETTOPINDEX,0,0)
        print("scroll indices",before,after,flush=True)
        assert result["ok"] and result["readback_verified"] and after>before and front()==left and getpos()==owned
        print("background scroll verified",before,after)
        # A changed scroll index can precede composition of the new row.
        # Finish this fixture step before declaring the independent click target.
        gui.UpdateWindow(lb)
        pump(.5)
        assert ctypes.windll.dwmapi.DwmFlush() == 0
        assert gui.SendMessage(lb,wc.LB_GETTOPINDEX,0,0) == after
        switched=False
        last=0
        def working(t):
            nonlocal switched,last
            if "--long-gap" in sys.argv and t>=20.8:
                if t<21.45 and t-last>.12:
                    assert front()==alternate and getpos()==owned and gui.WindowFromPoint(owned)==alternate
                    api.mouse_event(wc.MOUSEEVENTF_WHEEL,0,0,120,0)
                    last=t
                return
            if ("--long-gap" not in sys.argv and t>=4.45) or t-last<.115:
                return
            if t>=1.55 and not switched:
                activate(alternate)
                switched=True
            move(alternate if switched else left,int(t*200))
            last=t
        result=request("click",args(76),working)
        print("clicks",len(clicks),"pointer restored",getpos()==owned,"latest owner",front()==alternate,flush=True)
        assert result["ok"] and len(clicks)==1 and result["readback_verified"] and switched and result["wait_ms"]>=5650
        assert getpos()==owned and front()==alternate and result["focus_returned"] and result["pointer_returned"]
        assert result["separate_monitor"]==(len(monitors)>1)
        if "--long-gap" in sys.argv:
            assert last>=20.8 and 1.4 <= result["wait_ms"]/1000-last < 3.4, "wheel gap after sustained activity"
        activate(left)
        move(left,24)
        gui.SetFocus(edit)
        left_editor=False
        def editing(t):
            nonlocal left_editor
            if t>=3.9 and not left_editor:
                assert front()==left and gui.GetFocus()==edit and len(clicks)==1
                gui.SetFocus(left)
                left_editor=True
        result=request("click",args(127),editing)
        assert left_editor and result["ok"] and result["readback_verified"] and result["wait_ms"]>=7150 and len(clicks)==2 and front()==left and getpos()==owned
        assert result["keyboard_focus_returned"] and result["pointer_returned"]
        print("PASS held active editor until focus left it, then returned focus",flush=True)
        gui.SetFocus(left)
        move(left,50)
        pt=args(106)
        cover=panel("BobPilot P29 - occluder",b,True)
        gui.SetWindowPos(cover,wc.HWND_TOPMOST,0,0,0,0,wc.SWP_NOMOVE|wc.SWP_NOSIZE|wc.SWP_NOACTIVATE)
        pump(.2)
        result=request("click",pt)
        assert not result["ok"] and result["status"]=="point_occluded" and len(clicks)==2
        gui.ShowWindow(cover,wc.SW_HIDE)
        # Change the selected row without changing HWND, title or window geometry.
        move(left,55)
        changed=False
        def reorder(t):
            nonlocal changed
            if not changed and t>.35:
                gui.SendMessage(lb,wc.LB_SETTOPINDEX,15,0)
                changed=True
        result=request("click",args(86),reorder)
        assert changed and result["status"]=="target_changed" and len(clicks)==2
        assert getpos()==owned and front()==left
        # Exercise the same desktop dispatcher via the standalone task loop.
        from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
        visits=[]
        command=args(184)
        class Model(BaseHTTPRequestHandler):
            def log_message(self,*_):
                pass
            def do_POST(self):
                data=json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                visits.append(front()==left and getpos()==owned)
                msg={"role":"assistant","content":"checked"}
                if len(visits)==1:
                    assert any("cooperative" in t["function"]["parameters"]["properties"]
                        for t in data["tools"] if t["function"]["name"]=="desktop_click")
                    msg.update(content="",tool_calls=[{"id":"t1","type":"function","function":{
                        "name":"desktop_click","arguments":json.dumps(command)}}])
                response=json.dumps({"choices":[{"message":msg}]}).encode()
                self.send_response(200)
                self.send_header("Content-Length",str(len(response)))
                self.end_headers()
                self.wfile.write(response)
        with ThreadingHTTPServer(("127.0.0.1",0),Model) as server:
            threading.Thread(target=server.serve_forever,daemon=True).start()
            (root/"brain_config.json").write_text(json.dumps({
                "provider":"fixture","model":"fixture","api_key":"fixture",
                "supports_vision":False,"fallback_enabled":False,
                "base_url":f"http://127.0.0.1:{server.server_port}/v1"}),encoding="utf-8")
            try:
                move(left,40)
                with subprocess.Popen([exe,"ask","Select the sample list row"],env=env,stdout=subprocess.PIPE,
                                      encoding="utf-8",creationflags=subprocess.CREATE_NO_WINDOW) as standalone:
                    while standalone.poll() is None:
                        pump(.01)
                    answer=json.load(standalone.stdout)
                print("standalone",answer["status"],"owner at model calls",visits,flush=True)
                assert visits==[True,True] and len(clicks)==3 and answer["ok"]
            finally:
                server.shutdown()
        if "--p30" in sys.argv:
            activate(target)
            point=args(110)
            point.pop("cooperative")
            x,y=point["x_norm"],point["y_norm"]
            region=dict(hwnd=target,x1_norm=x-160,x2_norm=x+150,y1_norm=y-80,y2_norm=y+80,verify_stable=True)
            check=request("zoom_crop",region)
            assert check["stable_observation"]
            gui.SendMessage(lb,wc.LB_SETTOPINDEX,26,0)
            pump(.15)
            stale=request("click",dict(point,visual_guard=check["visual_guard"]))
            assert not stale["ok"] and stale["status"]=="target_changed" and len(clicks)==3
            new=request("zoom_crop",region)
            fresh=request("click",dict(point,visual_guard=new["visual_guard"]))
            assert fresh["ok"] and len(clicks)==4
            print("PASS guarded click rejected stale row, accepted fresh observation",flush=True)
            activate(left)
        previous_count=len(clicks)
        move(left,30)
        taken=False
        def takeover(t):
            nonlocal taken
            if not taken and t>.37:
                activate(target)
                taken=True
        result=request("click",args(175),takeover)
        assert not result["ok"] and result["status"]=="human_takeover" and len(clicks)==previous_count
        print("PASS latest owner, edit gap, no occluded or takeover click",flush=True)
        activate(left)
        move(left,33)
        assert request("click",args(58))["status"]=="paused_user_busy" and len(clicks)==previous_count
        # The takeover intentionally paused the first test session. Start an
        # independent fixture instead of resuming or altering the paused task.
        p.stdin.close()
        p.wait(timeout=8)
        p=session()
        during.append(gui.ClientToScreen(lb,(213,38)))
        result=request("click",args(58))
        assert len(clicks)==previous_count+1 and getpos()==during[0] and front()==target
        owned=during[0]
        assert result["user_intervened"] and result["do_not_replay"] and result["outcome_unknown"]
        assert not result["pointer_returned"] and not result["focus_returned"]
        print("PASS post-click takeover preserves new pointer and foreground",flush=True)
        if "--p32" in sys.argv:
            p.stdin.close()
            p.wait(timeout=8)
            p=session()
            before=len(clicks)
            blocked=request("click",args(58))
            assert blocked["status"]=="replay_blocked" and blocked["execution_status"]=="not_executed"
            assert len(clicks)==before
            print("PASS no second click after process restart",flush=True)
    finally:
        p.stdin.close()
        p.wait(timeout=8)
        if front() in windows:
            if getpos()==owned:
                api.SetCursorPos(old_pos)
            if gui.IsWindow(old):
                try:
                    gui.SetForegroundWindow(old)
                except gui.error:
                    pass
        for h in reversed(windows):
            gui.DestroyWindow(h)
        gui.PumpWaitingMessages()


if __name__=="__main__":
    with tempfile.TemporaryDirectory(prefix="bp-coop-") as d:
        run(str(Path(sys.argv[1]).resolve(strict=True)),Path(d))
