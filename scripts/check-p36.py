"""Offline reading contract. A private generated window, no input, model or image files."""
import ctypes
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import time
import tkinter as tk
from contextlib import contextmanager

@contextmanager
def client(exe, root):
    env = {k: os.environ[k] for k in ("TEMP", "TMP", "PATH", "WINDIR", "SYSTEMROOT")}
    env.update(LOCALAPPDATA=root, APPDATA=root, BOB_PILOT_STATE_DIR=root)
    p = subprocess.Popen([exe, "mcp"], env=env, cwd=Path(exe).parent, stdin=subprocess.PIPE,
                         stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                         creationflags=subprocess.CREATE_NO_WINDOW, encoding="utf-8")
    def call(hwnd, **args):
        start = time.perf_counter()
        pid = ctypes.c_ulong()
        ctypes.windll.user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        assert pid.value == os.getpid()
        req = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(
            name="pilot_desktop_capture_window", arguments=dict(hwnd=hwnd, **args)))
        p.stdin.write(json.dumps(req)+"\n")
        p.stdin.flush()
        parts = json.loads(p.stdout.readline())["result"]["content"]
        meta = json.loads(parts[0]["text"])
        assert meta.get("ok"), (list(meta),meta.get("status"),meta.get("message"))
        n = sum(len(x.get("data","")) for x in parts)
        print("call_ms", round(1000*(time.perf_counter()-start)), flush=True)
        return meta.get("reading",{}), n
    try:
        yield call
    finally:
        p.stdin.close()
        p.wait(timeout=8)

def run(exe):
    ctypes.windll.user32.SetProcessDPIAware()
    win = tk.Tk()
    win.title("Synthetic reading test")
    win.geometry("920x610+50+50")
    canvas = tk.Canvas(win, background="white", highlightthickness=0)
    canvas.pack(fill="both",expand=True)
    english = "--english" in sys.argv
    a,b = ("Alpha","Beta") if english else ("项目动态","审批进度")
    def draw(name, changed=False):
        canvas.delete("all")
        def label(x,y,t):
            canvas.create_text(x,y,text=t,font=("Arial",-24) if english else ("Microsoft YaHei",-22),anchor="nw")
        label(95,155,a)
        label(95,245,b)
        canvas.create_oval(67,158,85,176, fill="red", outline="red")
        canvas.create_line(290,0,290,590)
        label(355,27 if english else 12,name)
        label(355,155,("Project delivery" if name==a else "Confirm schedule") if english else ("项目交付时间" if name==a else "确认排期信息"))
        label(355,250,"Final approval" if english else "申请流程结束")
        if changed:
            canvas.create_rectangle(824,350,853,375,fill="blue")
        win.update_idletasks()
    draw(a)
    win.update()
    hwnd = ctypes.windll.user32.GetAncestor(win.winfo_id(), 2)
    outcome = queue.Queue()
    def check():
        try:
            items = [dict(label=a,expected=2),dict(label=b,expected=1)]
            opts = dict(batch="fixture",items=items,column=110,index=1,
                        quotes=["delivery","approval"] if english else ["交付时间","申请流程"],boundary=True,delta=True,resume=True)
            with tempfile.TemporaryDirectory() as root:
                with client(exe,root) as call:
                    normal, full = call(hwnd)
                    if "p35" in exe.lower():
                        sizes = [call(hwnd)[1],call(hwnd)[1]]
                        win.after(0,draw,a,True)
                        time.sleep(.35)
                        sizes.append(call(hwnd)[1])
                        print("baseline image base64 lengths",sizes)
                        return
                    assert not normal and full
                    r, size = call(hwnd,reading=opts)
                    assert r["needs_review"]==[2] and r["matched_units"]==2 and r["checkpoint_saved"], r
                    assert r["target"], r
                    repeated, same = call(hwnd,reading=opts)
                    assert repeated["image"]=="unchanged" and not same and repeated["ocr_reused"]
                    win.after(0,draw,a,True)
                    time.sleep(.35)
                    changed, delta = call(hwnd,reading=opts)
                    assert 0 < delta < size and changed["title_matched"], changed
                    print("candidate image base64 lengths",[size,same,delta])
                    opts.update(index=2,quotes=["schedule"] if english else ["确认排期"])
                    wrong,_ = call(hwnd,reading=opts)
                    assert not wrong["title_matched"] and wrong["needs_review"]==[2]
                    win.after(0,draw,b)
                    time.sleep(.35)
                    ok,_ = call(hwnd,reading=opts)
                    assert ok["matched_units"]==3 and not ok["needs_review"], ok
                with client(exe,root) as call:
                    resumed,_ = call(hwnd,reading=opts)
                    assert resumed["prior_observed"]==[1,2] and resumed["needs_review"]==[1],resumed
                    print("verified synthetic units 3/3; fresh evidence after restart 1/3; prior observations 2/2")
        except Exception as e:
            outcome.put(e)
        finally:
            win.after(0,win.quit)
    win.after(350,lambda:threading.Thread(target=check,daemon=True).start())
    def timeout():
        outcome.put(TimeoutError('fixture timed out'))
        win.quit()
    win.after(45000,timeout)
    win.mainloop()
    win.destroy()
    if not outcome.empty():
        raise outcome.get()

if __name__ == "__main__":
    run(str(Path(sys.argv[1]).resolve(strict=True)))
