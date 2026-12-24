"""Windows live, synthetic windows only. No user files, input injection or paid APIs."""
from pathlib import Path
import ctypes as c
import json
import os
import queue
import subprocess as sp
import tempfile
import threading
import time
import sys
import tkinter as tk
import win32gui as gui
import win32process as wp

EXE = Path(__file__).resolve().parents[1] / ("dist/bob-pilot-p27-preview.exe" if "--p27" in sys.argv else "dist/bob-pilot-p26b-preview.exe" if "--p26b" in sys.argv else "dist/bob-pilot-p26-preview.exe")
clock = time.perf_counter

def usage(proc):
    h = int(proc._handle)
    ticks = [c.c_uint64() for _ in range(4)]
    assert c.windll.kernel32.GetProcessTimes(c.c_void_p(h), *(c.byref(v) for v in ticks))
    cycles=c.c_uint64()
    assert c.windll.kernel32.QueryProcessCycleTime(c.c_void_p(h), c.byref(cycles))
    mem = wp.GetProcessMemoryInfo(h)
    return (clock(), (ticks[2].value + ticks[3].value)/1e7,
            mem["PagefileUsage"]/1048576, mem["WorkingSetSize"]/1048576,
            mem["PeakWorkingSetSize"]/1048576,cycles.value)

def report(a, b):
    elapsed = b[0] - a[0]
    return dict(seconds=round(elapsed,2),cpu_one_core_pct=round(100*(b[1]-a[1])/elapsed,3),
                private_mib=round(b[2],2),working_set_mib=round(b[3],2),peak_mib=round(b[4],2),
                million_cycles_per_second=round((b[5]-a[5])/elapsed/1e6,2))

def spawn(*args):
    return sp.Popen([EXE,*map(str,args)],stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.DEVNULL,
                    encoding="utf-8",creationflags=sp.CREATE_NO_WINDOW)

def pump(w, seconds):
    end=clock()+seconds
    while clock()<end:
        w.update()
        time.sleep(.001 if "--preview-im" in sys.argv else .012)

def observer(w,hw,mode,seconds,events):
    rect=[] if mode=="window" else [12,12,140,98]
    w.title("BobPilot fixture")
    label.configure(text="80" if mode.startswith("number") else "",bg="#263446")
    pump(w,.25)
    proc=spawn("standby",seconds,mode,hw,*rect)
    q=queue.Queue()
    def collect():
        for line in proc.stdout:
            q.put(json.loads(line))
    thread=threading.Thread(target=collect,daemon=True)
    thread.start()
    start=clock()
    a=b=None
    timeline=[]
    actions=list(events)
    cover=None
    while proc.poll() is None and clock()-start<seconds+8:
        now=clock()-start
        if now>1 and a is None:
            a=usage(proc)
        if a and now<seconds-.25:
            b=usage(proc)
        if actions and now>=actions[0][0]:
            _,cmd=actions.pop(0)
            if cmd=="cover":
                cover=tk.Toplevel(w)
                cover.overrideredirect(True)
                cover.geometry(w.geometry())
                cover.attributes("-topmost",True)
            elif cmd=="uncover":
                cover.destroy()
            elif cmd=="title":
                w.title("BobPilot fixture complete")
            elif cmd.isdecimal():
                label.configure(text=cmd)
            else:
                label.configure(bg=cmd)
        w.update()
        time.sleep(.02)
    thread.join(1)
    while not q.empty():
        timeline.append(q.get())
    print(mode,report(a,b) if b else {},timeline,flush=True)
    return timeline

def message(w,hw,animated):
    w.overrideredirect("--borderless" in sys.argv)
    w.geometry("380x260+180+150")
    w.title("BobPilot sticker fixture")
    pump(w,.4)
    hw=gui.GetAncestor(w.winfo_id(),2)
    assert wp.GetWindowThreadProcessId(hw)[1]==os.getpid()
    print("fixture",hex(gui.GetWindowLong(hw,-16)&0xffffffff),hex(gui.GetWindowLong(hw,-20)&0xffffffff),flush=True)
    cover=None
    if "--covered" in sys.argv:
        cover=tk.Toplevel(w)
        cover.overrideredirect(True)
        cover.geometry(w.geometry())
        cover.attributes("-topmost",True)
        cover.configure(bg="#ff0080")
        pump(w,.3)
        assert gui.GetAncestor(gui.WindowFromPoint((300,275)),2)==gui.GetAncestor(cover.winfo_id(),2)
    if "--protected" in sys.argv:
        assert c.windll.user32.SetWindowDisplayAffinity(hw,1)
    args=dict(hwnd=hw,x1_norm=50,y1_norm=280,x2_norm=950,y2_norm=930,message_mode="motion")
    req=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="pilot_desktop_zoom_crop",arguments=args))
    child=spawn("mcp")
    out=[]
    reader=threading.Thread(target=lambda:out.append(child.communicate(json.dumps(req)+"\n",timeout=18)[0]))
    reader.start()
    i=0
    while reader.is_alive():
        if animated:
            label.configure(bg=f"#{(i*43)%250:02x}6ac0")
            if "--sample" in __import__("sys").argv:
                label.configure(text="👏"*(1+i//5%3))
        pump(w,.068)
        i+=1
    reply=json.loads(out[0].splitlines()[0])["result"]["content"]
    data=json.loads(reply[0]["text"])
    if cover:
        cover.destroy()
    if "--protected" in sys.argv:
        assert not data["ok"] and len(reply)==1
        print("protected capture refused",flush=True)
        return
    frames=data.get("message_frames",{}).get("order","")
    print("motion" if animated else "still",data["ok"],frames,data.get("capture_source"),flush=True)
    if not data["ok"]:
        print(data.get("status"),data.get("message"),data.get("reason"))
    elif "--sample" in __import__("sys").argv:
        print("sample",reply[1]["data"])
    assert data["ok"] and reply[1]["type"]=="image"
    assert ("single" not in frames)==animated
    if "--borderless" in sys.argv:
        from PIL import Image
        import base64,io
        pixels=Image.open(io.BytesIO(base64.b64decode(reply[1]["data"]))).convert("RGB")
        assert pixels.width==data["width"] and pixels.height==data["height"]*(3 if animated else 1)
        for n in range(3 if animated else 1):
            color=pixels.getpixel((4,n*data["height"]+5))
            if animated:
                assert color[1:]==(106,192), color
            else:
                assert color==((21,48,87) if "--sample" in sys.argv else (38,52,70)), color
        print("verified target RGB",flush=True)

def hud_trial(w,hw):
    # Only send local window messages addressed to our own candidate PID.
    import win32con as wc
    proc=spawn("hud","--smoke-exit-ms",90000)
    def find(name):
        wins=[]
        def check(h,_):
            if gui.IsWindowVisible(h) and wp.GetWindowThreadProcessId(h)[1]==proc.pid and gui.GetClassName(h)==name:
                wins.append(h)
        gui.EnumWindows(check,None)
        return next(iter(wins),None)
    def wait(name,timeout=5):
        t=clock()
        while clock()-t<timeout:
            h=find(name)
            if h:return h
            pump(w,.045)
        raise AssertionError("missing "+name)
    def post(h,msg,key=0,pos=0):
        assert wp.GetWindowThreadProcessId(h)[1]==proc.pid
        gui.PostMessage(h,msg,key,pos)
    def pos(x,y):
        return (y<<16)|x
    orb=wait("BobPilotOrbHudRs")
    try:
        pump(w,1.5)
        a=usage(proc)
        pump(w,3 if "--quick" in sys.argv else (24 if "--idle" in sys.argv else 14))
        b=usage(proc)
        print(EXE.name,"HUD idle",report(a,b),flush=True)
        if "--idle" in sys.argv:
            return
        def inspect(hits=None):
            post(orb,wc.WM_RBUTTONUP)
            panel=wait("BobPilotContextMenuRs")
            l,t,r,b=gui.GetWindowRect(panel)
            # Normal layout: second button directly below "Ask region".
            scale=(r-l)/280
            post(panel,wc.WM_LBUTTONDOWN,1,pos(round(204*scale),round(315*scale)))
            menu=wait("#32768")
            print("HUD menu visible",flush=True)
            hm=gui.SendMessage(menu,0x01e1,0,0) # MN_GETHMENU
            assert hm and gui.GetMenuItemCount(hm)>=9
            print("entries",gui.GetMenuItemCount(hm),gui.GetMenuItemID(hm,1),flush=True)
            if hits is not None:
                assert gui.GetMenuItemCount(hm)==(15 if "--p27" in sys.argv else 12)
                value=c.create_unicode_buffer(120)
                c.windll.user32.GetMenuStringW(c.c_void_p(hm),9,value,120,0x400)
                print("task",value.value,flush=True)
                assert "#1" in value.value and f"· {hits} " in value.value
            else:
                assert gui.GetMenuItemCount(hm)==(14 if "--p27" in sys.argv else 11)
            return hm
        def choose(hm,idx):
            for _ in range(18):
                selected=[k for k in range(gui.GetMenuItemCount(hm)) if c.windll.user32.GetMenuState(hm,k,0x400)&128]
                key=wc.VK_RETURN if selected==[idx] else wc.VK_DOWN
                post(orb,wc.WM_KEYDOWN,key)
                post(orb,wc.WM_KEYUP,key)
                pump(w,.15)
                if key==wc.VK_RETURN: break
        if "--preview-im" in sys.argv:
            assert "--p27" in sys.argv
            if "--caption" in sys.argv:
                w.overrideredirect(False)
                w.title("Local IM fixture")
            label.configure(text="BOB STATUS",font=("Segoe UI",24))
            w.geometry("430x140+180+150")
            pump(w,.6)
            hw=gui.GetAncestor(w.winfo_id(),2)
            assert wp.GetWindowThreadProcessId(hw)[1]==os.getpid()
            if "--native-im" in sys.argv:
                import win32api
                hw = gui.CreateWindowEx(wc.WS_EX_TOPMOST | wc.WS_EX_TOOLWINDOW, "STATIC", "BOB STATUS",
                    wc.WS_VISIBLE | wc.WS_POPUP | wc.SS_CENTER | wc.SS_CENTERIMAGE,
                    180,150,430,140,0,0,win32api.GetModuleHandle(None),None)
                font=c.windll.gdi32.CreateFontW(-36,0,0,0,400,0,0,0,1,0,0,5,0,"Arial")
                gui.SendMessage(hw,wc.WM_SETFONT,font,1)
                pump(w,.5)
                assert wp.GetWindowThreadProcessId(hw)[1]==os.getpid()
            if "--check-ocr" in sys.argv:
                args=dict(hwnd=hw,x1_norm=28,y1_norm=86,x2_norm=972,y2_norm=914,ocr=True)
                req=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name="pilot_desktop_zoom_crop",arguments=args))
                child=spawn("mcp")
                child.stdin.write(json.dumps(req)+"\n")
                child.stdin.close()
                reply=[]
                reader=threading.Thread(target=lambda:reply.append(child.stdout.readline()),daemon=True)
                reader.start()
                start=clock()
                while reader.is_alive() and clock()-start<9:pump(w,.04)
                print("fixture OCR",json.loads(json.loads(reply[0])["result"]["content"][0]["text"]).get("ocr"),flush=True)
            choose(inspect(),12)
        else:
            choose(inspect(),1)
        overlay=wait("BobPilot.Guide")
        l,t,_,_=gui.GetWindowRect(overlay)
        x,y,r,b=gui.GetWindowRect(hw)
        assert wp.GetWindowThreadProcessId(hw)[1]==os.getpid()
        if "--caption" in sys.argv:
            x,y=gui.ClientToScreen(hw,(0,0))
            r,b=gui.ClientToScreen(hw,gui.GetClientRect(hw)[2:])
        post(overlay,wc.WM_LBUTTONDOWN,1,pos(x+12-l,y+12-t))
        pump(w,.15)
        post(overlay,wc.WM_LBUTTONUP,0,pos(r-12-l,b-12-t))
        reply="BobPilotReplyCardRs"
        wait(reply)
        pump(w,2)
        pump(w,1)
        if "--preview-im" in sys.argv:
            import base64,io,win32ui
            from PIL import Image
            card=wait(reply)
            assert wp.GetWindowThreadProcessId(card)[1]==proc.pid
            left,top,right,bottom=gui.GetWindowRect(card)
            dc=gui.GetWindowDC(card)
            src=win32ui.CreateDCFromHandle(dc)
            dst=src.CreateCompatibleDC()
            bmp=win32ui.CreateBitmap()
            size=(right-left,bottom-top)
            bmp.CreateCompatibleBitmap(src,*size)
            old=dst.SelectObject(bmp)
            try:
                assert c.windll.user32.PrintWindow(card,dst.GetSafeHdc(),2)
                out=io.BytesIO()
                Image.frombytes("RGB",size,bmp.GetBitmapBits(True),"raw","BGRX").save(out,"PNG")
                print("sample",base64.b64encode(out.getvalue()).decode("ascii"),flush=True)
            finally:
                dst.SelectObject(old)
                gui.DeleteObject(bmp.GetHandle())
                dst.DeleteDC()
                gui.ReleaseDC(card,dc)
            return
        if "--p27-im" in sys.argv:
            assert "--p27" in sys.argv and os.environ["BOB_PILOT_STATE_DIR"]==temp
            from check_p27_im import exercise
            exercise(EXE,Path(temp),wait,inspect,choose,post,orb,lambda n:pump(w,n),label,hw,pos)
            return
        a=usage(proc)
        pump(w,4 if "--quick" in __import__("sys").argv else 20)
        b=usage(proc)
        print("HUD watching",report(a,b),flush=True)
        visible=bool(find(reply))
        print("prior card visible",visible,flush=True)
        inspect(0)
        post(orb,wc.WM_CANCELMODE)
        pump(w,.6)
        begin=clock()
        label.configure(bg="#1dbd62")
        if not visible:
            wait(reply,5)
            print("HUD local alert ms",round((clock()-begin)*1000),flush=True)
        pump(w,2)
        choose(inspect(1),10) # pause all
        pump(w,1)
        label.configure(bg="#922051")
        pump(w,1.5)
        choose(inspect(1),10) # resume and rebaseline
        pump(w,1.6)
        inspect(1)
        post(orb,wc.WM_CANCELMODE)
        pump(w,.5)
        label.configure(bg="#263446")
        pump(w,1.6)
        choose(inspect(2),11) # stop all
        pump(w,.6)
        inspect()
        print("HUD stopped",flush=True)
    finally:
        if gui.IsWindow(orb):
            post(orb,wc.WM_CANCELMODE)
            post(orb,wc.WM_CLOSE)
        proc.wait(8)

if __name__=="__main__":
    c.windll.user32.SetProcessDPIAware()
    with tempfile.TemporaryDirectory(prefix="bp-watch-",ignore_cleanup_errors=True) as temp:
        for name in list(os.environ):
            if name.upper().endswith("_API_KEY") or name.upper().startswith(("BOB_PILOT_", "WEBVIEW2_")):
                del os.environ[name]
        os.environ["BOB_PILOT_STATE_DIR"]=temp
        w=tk.Tk()
        w.overrideredirect(True)
        w.geometry("154x112+180+150")
        w.attributes("-topmost",True)
        label=tk.Label(w,font=("Segoe UI",30),fg="white",bg="#263446",text="")
        label.pack(fill="both",expand=True)
        pump(w,.4)
        hw=gui.GetAncestor(w.winfo_id(),2)
        assert wp.GetWindowThreadProcessId(hw)[1]==os.getpid()
        if "--hud" in sys.argv or "--idle" in sys.argv:
            hud_trial(w,hw)
            w.destroy()
            raise SystemExit(0)
        results=[]
        def run(mode,seconds,events,expected):
            events=observer(w,hw,mode,seconds,events)
            results.append(bool(events) and events[-1].get("events")==expected and events[-1]["reads"]>1)
        if "--sample" in __import__("sys").argv:
            label.configure(font=("Segoe UI Emoji",14),text="好的  🙂     好的  🙃",pady=25,bg="#153057")
            message(w,hw,False)
            label.configure(text="👍  👏")
            message(w,hw,True)
            w.destroy()
            raise SystemExit(0)
        if "--frames" in __import__("sys").argv:
            message(w,hw,False)
            message(w,hw,True)
            w.destroy()
            raise SystemExit(0)
        run("icon",40,[],0)
        run("icon",7,[(1.05,"#bd3417"),(1.34,"#263446"),(1.66,"#bd3417"),(2,"#263446"),
                      (2.34,"#bd3417"),(2.65,"#263446")],1)
        run("green",7,[(1,"#a33f18"),(2.1,"#15b250"),(4.5,"#263446")],1)
        run("change",7,[(1,"cover"),(3.4,"uncover"),(4.5,"#c24d38")],1)
        run("window",5,[(1.55,"title")],1)
        run("number=100",18,[(6.5,"125")],1)
        message(w,hw,False)
        message(w,hw,True)
        w.destroy()
        print("checks",results,flush=True)
        assert all(results)
