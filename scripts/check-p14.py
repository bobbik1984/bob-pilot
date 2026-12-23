"""Live synthetic windows only. All observation and focus requests go through the candidate MCP."""
import base64
import ctypes
import hashlib
import platform
import statistics
import io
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
from PIL import Image


class CursorProbe:
    """Aggregate visibility / busy transitions. Never store coordinates or input."""
    def __init__(self):
        self.end=threading.Event()
        self.thread=threading.Thread(target=self.watch,daemon=True)
    def watch(self):
        class Info(ctypes.Structure):
            _fields_=[("cb",ctypes.c_uint),("flags",ctypes.c_uint),("cursor",ctypes.c_void_p),
                      ("unused",ctypes.c_long*2)]
        api=ctypes.windll.user32
        api.LoadCursorW.restype=ctypes.c_void_p
        busy={api.LoadCursorW(None,i) for i in (32514,32650)}
        prev=None
        changes=hidden=waiting=samples=0
        while not self.end.wait(.006):
            info=Info()
            info.cb=ctypes.sizeof(info)
            if not api.GetCursorInfo(ctypes.byref(info)):
                continue
            now=(info.flags,info.cursor)
            if prev and now!=prev:
                changes+=1
            prev=now
            hidden+=int(info.flags!=1)
            waiting+=int(info.cursor in busy)
            samples+=1
        print("cursor samples",samples,"shape_or_visibility_changes",changes,"hidden",hidden,"busy",waiting)
    def start(self):
        self.thread.start()
    def finish(self):
        self.end.set()
        self.thread.join()


def sample(proc):
    k=ctypes.windll.kernel32
    result=metrics(ctypes.c_void_p(int(proc._handle)))
    class Entry(ctypes.Structure):
        _fields_=[("size",ctypes.c_uint),("use",ctypes.c_uint),("pid",ctypes.c_uint),
                  ("heap",ctypes.c_size_t),("module",ctypes.c_uint),("threads",ctypes.c_uint),
                  ("parent",ctypes.c_uint),("priority",ctypes.c_long),("flags",ctypes.c_uint),
                  ("image",ctypes.c_wchar*260)]
    k.CreateToolhelp32Snapshot.restype=k.OpenProcess.restype=ctypes.c_void_p
    snap=ctypes.c_void_p(k.CreateToolhelp32Snapshot(2,0))
    try:
        e=Entry()
        e.size=ctypes.sizeof(e)
        ok=k.Process32FirstW(snap,ctypes.byref(e))
        while ok:
            if e.parent==proc.pid and e.image.lower()==Path(proc.args[0]).name.lower():
                handle=ctypes.c_void_p(k.OpenProcess(0x1010,False,e.pid))
                if handle:
                    try:
                        result["worker"]=metrics(handle)
                    finally:
                        k.CloseHandle(handle)
            ok=k.Process32NextW(snap,ctypes.byref(e))
    finally:
        k.CloseHandle(snap)
    return result


def metrics(handle):
    count = ctypes.c_ulong()
    assert ctypes.windll.kernel32.GetProcessHandleCount(handle, ctypes.byref(count))
    class Memory(ctypes.Structure):
        _fields_ = [("cb", ctypes.c_ulong), ("faults", ctypes.c_ulong),
                    ("peak", ctypes.c_size_t), ("rss", ctypes.c_size_t),
                    ("rest", ctypes.c_size_t * 6)]
    m = Memory()
    assert ctypes.windll.psapi.GetProcessMemoryInfo(handle, ctypes.byref(m), ctypes.sizeof(m))
    t = (ctypes.c_ulonglong * 4)()
    assert ctypes.windll.kernel32.GetProcessTimes(handle,*[ctypes.byref(t,i*8) for i in range(4)])
    return dict(handles=count.value,rss_mib=round(m.rss/1048576,1),cpu_ms=(t[2]+t[3])//10000)


def run(exe):
    print(platform.version(), hashlib.sha256(Path(exe).read_bytes()).hexdigest(),
          "monitors",ctypes.windll.user32.GetSystemMetrics(80))
    n = int(sys.argv[2]) if len(sys.argv)>2 and sys.argv[2].isdigit() else 0
    if "--secondary" in sys.argv:
        import win32api, win32gui
        ctypes.windll.user32.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4))
        work = next(d["Work"] for d in (win32api.GetMonitorInfo(m) for m,_,_ in win32api.EnumDisplayMonitors()) if not d["Flags"] & 1)
        assert work[2]-work[0]>=720 and work[3]-work[1]>=620
    mixed = n >= 1000
    root = tk.Tk()
    back, front = ("Fixture " + uuid4().hex for _ in range(2))
    root.title(back)
    root.geometry("320x240+220+220")
    root.configure(background="blue")
    root.update()
    cover = tk.Toplevel(root)
    cover.title(front)
    cover.geometry("400x320+180+180")
    cover.configure(background="orange")
    root.update()
    cover.lift(root)
    root.update()
    with tempfile.TemporaryDirectory(prefix="bp-fixture-") as temp:
        env = {k: os.environ[k] for k in ("SYSTEMROOT","WINDIR","TMP","TEMP","PATH") if k in os.environ}
        env.update(BOB_PILOT_STATE_DIR=temp, LOCALAPPDATA=temp, APPDATA=temp)
        p = subprocess.Popen([exe, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                             creationflags=subprocess.CREATE_NO_WINDOW, encoding="utf-8", env=env)
        def call(tool, **args):
            p.stdin.write(json.dumps(dict(jsonrpc="2.0",id=1,method="tools/call",
                params=dict(name="pilot_desktop_"+tool, arguments=args)))+"\n")
            p.stdin.flush()
            q = Queue()
            threading.Thread(target=lambda:q.put(p.stdout.readline()),daemon=True).start()
            end = time.monotonic()+9
            while q.empty() and time.monotonic()<end:
                root.update()
                time.sleep(.005)
            parts = json.loads(q.get(timeout=.1))["result"]["content"]
            data = json.loads(parts[0]["text"])
            if data.get("ok") and tool in ("capture_window","zoom_crop"):
                assert len(parts)>1
            if len(parts)>1:
                img = Image.open(io.BytesIO(base64.b64decode(parts[1]["data"])))
                r,g,b = img.convert("RGB").getpixel((img.width//2,img.height//2))
                assert b>190 and r<50 and g<50, "covered pixels incorrect"
                if tool=="zoom_crop":
                    assert img.convert("RGB").getchannel("R").getextrema()[1]<50, "foreign pixels"
            return data
        def windows():
            v=call("list_windows",max_windows=100)
            rows=v if isinstance(v,list) else v["windows"]
            return {w["title"]:w for w in rows if w["title"] in (back,front)}
        try:
            for _ in range(30):
                root.update()
                time.sleep(.01)
            w=windows()
            if "--secondary" in sys.argv:
                # Tk may resize again after WM_DPICHANGED. Stabilize both frames before binding.
                for attempt in range(3):
                    for title,offset,width,height in [(back,220,320,240),(front,160,440,360)]:
                        win32gui.MoveWindow(w[title]["hwnd"],work[0]+offset,work[1]+offset,width,height,True)
                        root.update()
                    for _ in range(30):
                        root.update()
                        time.sleep(.015)
                    w=windows()
                    if all(abs(w[k]["right"]-w[k]["left"]-width)<30 for k,width in [(front,440),(back,320)]):
                        break
                for row in w.values():
                    assert work[0]<=row["left"]<row["right"]<=work[2] and work[1]<=row["top"]<row["bottom"]<=work[3]
                print("secondary",w[back]["left"],w[back]["top"])
            read_only="--read-only" in sys.argv
            if w[back]["is_foreground"] and not read_only:
                # A launcher can foreground the Tk root after mapping the cover.
                # Only use native candidate activation between our two fixtures.
                setup=call("focus_window",hwnd=w[front]["hwnd"])
                assert setup.get("ok"),setup.get("status")
                w=windows()
                assert w[front]["is_foreground"]
            assert read_only or not w[back]["is_foreground"]
            a,b=w[back],w[front]
            assert b["left"]<a["left"]<a["right"]<b["right"]
            assert b["top"]<a["top"]<a["bottom"]<b["bottom"]
            target=w[back]["hwnd"]
            for name,args in (("capture_window",{}),("zoom_crop",dict(x1_norm=300,y1_norm=300,x2_norm=700,y2_norm=700)),
                              ("inspect_html",dict(visual_fallback=True))):
                result=call(name,hwnd=target,**args)
                print(name,result.get("capture_source"),result.get("status"),result.get("message") if not result.get("ok") else "",flush=True)
                if name=="inspect_html" and not result.get("capture_source"):
                    print("structured",result.get("node_count"),result.get("quality_score"),result.get("value_redacted"),result.get("capture_error"))
                    assert result.get("ok") and result.get("quality_score",0)>=.35
                else:
                    assert result.get("capture_source")=="windows_graphics_capture"
                assert read_only or not windows()[back]["is_foreground"]
            if n:
                times=[]
                probe=CursorProbe()
                probe.start()
                print("warmup",sample(p))
                for i in range(n):
                    if mixed and i % 100 == 50:
                        root.geometry(f"{330+(i//100%2)*20}x240+220+220")
                        root.update()
                        time.sleep(.12)
                    if mixed and i % 100 == 75:
                        # Destroy only our disposable target, prove stale handles are rejected.
                        if i==75:
                            tmp=tk.Toplevel(root)
                            tmp.title(back+" disposable")
                            tmp.update()
                            tmp_id=next(r["hwnd"] for r in call("list_windows",max_windows=100)["windows"]
                                        if r["title"]==tmp.title())
                            tmp.destroy()
                            root.update()
                            assert not call("capture_window",hwnd=tmp_id)["ok"]
                        root.title("Password fixture")
                        root.update()
                        assert not call("capture_window",hwnd=target)["ok"]
                        root.title(back)
                        root.update()
                    started=time.monotonic()
                    data=(call("capture_window",hwnd=target) if mixed and i%10==0 else
                          call("zoom_crop",hwnd=target,x1_norm=200,y1_norm=300,x2_norm=800,y2_norm=750))
                    assert data.get("capture_source")=="windows_graphics_capture", (i,data.get("status"))
                    times.append(round((time.monotonic()-started)*1000,1))
                    if (i+1)%100==0:
                        print(i+1,sample(p), "median_ms",statistics.median(times[-100:]),flush=True)
                probe.finish()
                print("PASS reads",n, "median_ms",statistics.median(times),"max_ms",max(times))
            for _ in range(12):
                assert call("zoom_crop",hwnd=target,x1_norm=400,y1_norm=300,x2_norm=600,y2_norm=650)["capture_source"]=="windows_graphics_capture"
                assert read_only or not windows()[back]["is_foreground"]
            print("12 successive reads passed")
            root.title("Password fixture")
            root.update()
            denied=call("inspect_html",hwnd=target,visual_fallback=True)
            assert denied.get("status")=="privacy_blacklist" and "capture_source" not in denied
            assert not call("capture_window",hwnd=target)["ok"]
            root.title(back)
            root.update()
            print("privacy rejection passed")
            if "--overlay" in sys.argv:
                # The small orange popup misses all five legacy sample points.
                cover.overrideredirect(True)
                cover.geometry("28x26+318+350")
                if "--secondary" in sys.argv:
                    root.update()
                    h=win32gui.GetParent(cover.winfo_id()) or cover.winfo_id()
                    win32gui.MoveWindow(h,a["left"]+98,a["top"]+130,28,26,True)
                    root.update()
                    assert win32gui.WindowFromPoint((a["left"]+108,a["top"]+140)) in [h,cover.winfo_id()]
                cover.attributes("-topmost",True)
                root.update()
                time.sleep(.3)
                res=call("zoom_crop",hwnd=target,x1_norm=150,y1_norm=300,x2_norm=850,y2_norm=850)
                assert res.get("capture_source")=="windows_graphics_capture",res.get("status")
                print("PASS off-center overlay")
                return
            if "--read-only" in sys.argv:
                return
            if not windows()[front]["is_foreground"]:
                print("Focus check skipped because another app owns the foreground")
                return
            # Only native activation of the fixture is permitted. No input or taskbar clicks.
            res=call("focus_window",hwnd=target,temporary=True)
            print("native",res.get("status"),res.get("method"))
            assert res.get("return_saved") and windows()[back]["is_foreground"]
            res=call("focus_window",hwnd=target,restore_previous=True)
            print("return",res.get("status"))
            assert res["ok"] and windows()[front]["is_foreground"]
            assert not call("focus_window",hwnd=target,restore_previous=True)["ok"]
            if "--takeover" in sys.argv:
                assert windows()[front]["is_foreground"]
                res=call("focus_window",hwnd=target,temporary=True)
                assert res.get("return_saved") and windows()[back]["is_foreground"]
                other=tk.Toplevel(root)
                other.title("Fixture "+uuid4().hex)
                other.geometry("270x140+410+260")
                other.update()
                other.focus_force()
                root.update()
                takeover=ctypes.windll.user32.GetAncestor(other.winfo_id(),2)
                assert takeover and ctypes.windll.user32.GetForegroundWindow()==takeover
                refused=call("focus_window",hwnd=target,restore_previous=True)
                assert not refused["ok"] and refused["execution_status"]=="not_executed"
                assert ctypes.windll.user32.GetForegroundWindow()==takeover
                print("PASS focus takeover",refused.get("return_reason"),refused["status"])
            print("P14 OK")
        finally:
            p.stdin.close()
            code=p.wait(timeout=5)
            assert code==0, f"MCP exit={code:#x}"
            root.destroy()


if __name__ == "__main__":
    run(str(Path(sys.argv[1]).resolve(strict=True)))
