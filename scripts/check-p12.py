"""Default to an isolated desktop. Visible setup may opt in to a verified shell click."""
import ctypes as c
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
import time
from uuid import uuid4

user = c.WinDLL("user32", use_last_error=True)
kernel = c.WinDLL("kernel32", use_last_error=True)


def function(name, result, *args):
    fn = getattr(user, name)
    fn.argtypes = args
    fn.restype = result
    return fn


def run(exe, *, p23=False):
    name = "BobPilotFixture" + uuid4().hex
    create = function("CreateDesktopW", w.HANDLE, w.LPCWSTR, c.c_void_p, c.c_void_p,
                      w.DWORD, w.DWORD, c.c_void_p)
    desktop = create(name, None, None, 0, 0x01ff, None)
    if not desktop:
        raise c.WinError(c.get_last_error())
    try:
        with TemporaryDirectory(prefix="bp-p12-") as tmp:
            root = Path(tmp)
            shutil.copy2(exe, root / "bob-pilot.exe")
            state = root / "state"
            state.mkdir()
            (state / "brain_config.json").write_text("{}", encoding="utf-8")
            env = {k: os.environ[k] for k in ("SYSTEMROOT", "WINDIR", "TEMP", "TMP", "PATH") if k in os.environ}
            env.update(LOCALAPPDATA=tmp, APPDATA=tmp, HOME=tmp, USERPROFILE=tmp, BOB_PILOT_STATE_DIR=str(state))
            # Set the process desktop explicitly. Merely calling SetThreadDesktop
            # does not select a default desktop for child processes.
            class Startup(c.Structure):
                _fields_ = [("cb",w.DWORD), ("reserved",w.LPWSTR), ("desktop",w.LPWSTR),
                            ("title",w.LPWSTR),("dimensions",w.DWORD*8),("show",w.WORD),
                            ("extra",w.WORD),("reserved2",c.c_void_p),("streams",w.HANDLE*3)]
            class Info(c.Structure):
                _fields_ = [("process",w.HANDLE),("thread",w.HANDLE),("pid",w.DWORD),("tid",w.DWORD)]
            si,pi=Startup(),Info()
            si.cb=c.sizeof(si)
            si.desktop=name
            interpreter = Path(sys.executable)
            script = Path(__file__).resolve()
            if p23:
                # A temporary process with the protected client name, on this desktop only.
                env.update(PYTHONHOME=sys.base_prefix, PATH=sys.base_prefix + os.pathsep + env["PATH"])
                interpreter = root / "Weixin.exe"
                shutil.copy2(sys.executable, interpreter)
                script = script.with_name("check-p23.py")
            command=c.create_unicode_buffer(sp.list2cmdline([str(interpreter),"-B","-X","utf8",str(script),"--fixture",name]))
            block=c.create_unicode_buffer("\0".join(k+"="+v for k,v in sorted(env.items()))+"\0")
            if not kernel.CreateProcessW(None,command,None,None,False,sp.CREATE_NO_WINDOW|0x400,block,tmp,c.byref(si),c.byref(pi)):
                raise c.WinError(c.get_last_error())
            kernel.CloseHandle(w.HANDLE(pi.thread))
            try:
                status=kernel.WaitForSingleObject(w.HANDLE(pi.process),35000 if p23 else 18000)
                log=(root/"fixture.log").read_text(encoding="utf-8")
                print(log)
                code=w.DWORD()
                assert kernel.GetExitCodeProcess(w.HANDLE(pi.process),c.byref(code))
                assert status==0 and code.value==0 and ("P23 OK" if p23 else "P12 OK") in log
            finally:
                kernel.CloseHandle(w.HANDLE(pi.process))
    finally:
        function("CloseDesktop", w.BOOL, w.HANDLE)(desktop)


def check_hotkeys():
    # Match ask and push to force a deterministic conflict. No key injection.
    state = Path(os.environ["BOB_PILOT_STATE_DIR"])
    prefs = state / "hud_prefs.json"
    audit = state / "logs/audit.jsonl"

    def configure(disabled):
        patch = dict(ask_key="V", push_key="V", mouse_only=disabled)
        stage = prefs.with_suffix(".tmp")
        stage.write_text(json.dumps(patch), encoding="utf-8")
        stage.replace(prefs)

    configure(False)
    with sp.Popen([str(Path.cwd()/"bob-pilot.exe"), "hud", "--smoke-exit-ms", "3200"],
                  creationflags=sp.CREATE_NO_WINDOW, stdout=sp.DEVNULL, stderr=sp.DEVNULL) as child:
        n = 0
        while child.poll() is None and n < 3:
            time.sleep(.05)
            if not audit.exists():
                continue
            try:
                rows = [json.loads(line) for line in audit.read_text(encoding="utf-8").splitlines()]
            except json.JSONDecodeError:
                continue
            events = [row for row in rows if row["event"] == "hud_shortcuts"]
            if len(events) <= n:
                continue
            event = events[n]
            assert event["mouse_only"] == (n == 1), event
            if n == 1:
                assert event["registered"] == event["conflicts"] == 0, event
            else:
                assert event["conflicts"] >= 1 and event["registered"] <= 5, event
            n += 1
            if n < 3:
                configure(n == 1)
        assert child.wait(timeout=5) == 0 and n == 3, n
    prefs.write_text("{}", encoding="utf-8")
    print("HUD OK | conflict detected | mouse only | registrations restored")


def fixture(name, visible=False):
    if not visible:
        assert name.startswith("BobPilotFixture") and len(name) == 47
        desktop = function("OpenDesktopW", w.HANDLE, w.LPCWSTR, w.DWORD, w.BOOL, w.DWORD)(name, 0, False, 0x01ff)
        assert desktop and function("SetThreadDesktop", w.BOOL, w.HANDLE)(desktop), c.get_last_error()
        current = function("GetThreadDesktop", w.HANDLE, w.DWORD)(kernel.GetCurrentThreadId())
        buf = c.create_unicode_buffer(100)
        assert function("GetUserObjectInformationW", w.BOOL, w.HANDLE, c.c_int, c.c_void_p, w.DWORD,
                        c.c_void_p)(current, 2, buf, c.sizeof(buf), None) and buf.value == name
        check_hotkeys()
    if visible:
        assert c.windll.shell32.SetCurrentProcessExplicitAppUserModelID("Local.GuideTest."+uuid4().hex)==0
    if visible:
        assert function("SetThreadDpiAwarenessContext",w.HANDLE,w.HANDLE)(-4)
    else:
        user.SetProcessDPIAware()
    create = function("CreateWindowExW", w.HWND, w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD,
                      c.c_int,c.c_int,c.c_int,c.c_int,w.HWND,w.HMENU,w.HINSTANCE,c.c_void_p)
    # The optional foreground fixture contains synthetic controls only.
    # Only --click-through permits mouse input inside this fixture. Never activate any third-party window.
    if visible:
        import tkinter as tk
        root=tk.Tk()
        root.withdraw()
        icon=tk.PhotoImage(width=32,height=32)
        for index,color in enumerate(("steelblue","gold","darkgreen","coral")):
            icon.put(color,to=(index*8,0,index*8+8,32))
        root.iconphoto(True,icon)
        root.title('Guide '+''.join(chr(65+x%26) for x in uuid4().bytes[:8]))
        root.geometry('480x300+120+120')
        root.deiconify()
        root.update()
        hwnd=function("GetAncestor",w.HWND,w.HWND,w.UINT)(root.winfo_id(),2)
    else:
        hwnd=create(0,"STATIC","BobPilot Guide Fixture",0x80c00000,120,120,480,300,None,None,None,None)
    assert hwnd
    function("ShowWindow",w.BOOL,w.HWND,c.c_int)(hwnd,1)
    function("SetForegroundWindow", w.BOOL, w.HWND)(hwnd)
    fg = function("GetForegroundWindow", w.HWND)

    show=function("ShowWindow",w.BOOL,w.HWND,c.c_int)
    labels=["View","Panels","Layers"]
    buttons=[create(0,"BUTTON",label,0x40000000,20+i*125,60+i*60,104,40,root.winfo_id() if visible else hwnd,None,None,None)
             for i,label in enumerate(labels)]
    assert all(buttons)
    show(buttons[0],5)
    find = function("FindWindowW", w.HWND, w.LPCWSTR, w.LPCWSTR)
    get_rect = function("GetWindowRect", w.BOOL, w.HWND, c.POINTER(w.RECT))
    def position():
        guide = find("BobPilot.Guide", None)
        r = w.RECT()
        pid=w.DWORD()
        if guide:
            function("GetWindowThreadProcessId",w.DWORD,w.HWND,c.POINTER(w.DWORD))(guide,c.byref(pid))
        if guide and pid.value==proc.pid and get_rect(guide, c.byref(r)):
            return r.left, r.top
        return None


    with sp.Popen([Path.cwd() / "bob-pilot.exe", "mcp"], stdin=sp.PIPE, stdout=sp.PIPE,
                  stderr=sp.DEVNULL, encoding="utf-8", creationflags=sp.CREATE_NO_WINDOW,
                  close_fds=True) as proc:
        def call(tool, **args):
            req = dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(name=tool,arguments=args))
            proc.stdin.write(json.dumps(req)+"\n")
            proc.stdin.flush()
            import threading
            from queue import Queue
            reply = Queue()
            threading.Thread(target=lambda:reply.put(proc.stdout.readline()),daemon=True).start()
            msg=w.MSG()
            end=time.monotonic()+(14 if tool=="pilot_desktop_focus_window" else 4)
            while reply.empty() and time.monotonic()<end:
                if visible and threading.current_thread() is threading.main_thread():
                    root.update()
                while user.PeekMessageW(c.byref(msg),None,0,0,1):
                    user.TranslateMessage(c.byref(msg))
                    user.DispatchMessageW(c.byref(msg))
                time.sleep(.001)
            return json.loads(json.loads(reply.get(timeout=.1))["result"]["content"][0]["text"])
        try:
            if visible and fg()!=hwnd:
                # A taskbar click is opt-in and only for activating this
                # fixture before entering tutor. No input into the guide.
                root.update()
                for _ in range(80):
                    root.update()
                    time.sleep(.01)
                focus=call("pilot_desktop_focus_window",hwnd=hwnd,taskbar_fallback="--allow-setup-taskbar" in sys.argv)
                assert focus.get("ok") and fg()==hwnd,(focus.get("status"),focus.get("shell_result"))
            assert call("pilot_modes",control_mode="tutor")["modes"]["control_mode"]=="tutor"
            assert call("pilot_modes",control_mode="auto")["status"]=="local_mode_change_required"
            assert call("pilot_modes",guide_action="status")["status"]=="idle"
            assert call("pilot_modes",guide_action="click")["status"]=="invalid_guide_action"
            assert call("pilot_desktop_click",hwnd=hwnd,guide_path=["View"],click=True)["status"]=="invalid_guide_path"
            if not visible:
                for level in range(3):
                    if level:
                        show(buttons[level],5)
                    sample=call("pilot_desktop_inspect_html",hwnd=hwnd)
                    found=[label in sample.get("pseudo_html","") for label in labels]
                    assert found==[n<=level for n in range(3)], (level,found,sample.get("status"))
                print("UIA readback 1 -> 2 -> 3",flush=True)
            if not fg():
                denied=call("pilot_desktop_click",hwnd=hwnd,guide_path=["View","Panels","Layers"])
                assert denied["status"]=="guide_target_changed" and denied["execution_status"]=="not_executed"
            if visible:
                def wait(step):
                    end=time.monotonic()+3
                    while time.monotonic()<end:
                        root.update()
                        assert fg()==hwnd
                        current=call("pilot_modes",guide_action="status")
                        if current["status"]=="guiding" and current["step"]==step:
                            assert current["guide_mode"]=="tutor" and current["last_assist"] is None
                            return
                        for _ in range(12):
                            root.update()
                            time.sleep(.002)
                    raise AssertionError(current)
                result=call("pilot_desktop_click",hwnd=hwnd,guide_path=labels)
                assert result["status"]=="tutor_guided" and result["execution_status"]=="not_executed",result
                wait(1)
                def settle(check):
                    until=time.monotonic()+2
                    while time.monotonic()<until:
                        root.update()
                        if check(): return
                        time.sleep(.015)
                    raise AssertionError((position(),fg()==hwnd))
                def verify_frame(index):
                    b=w.RECT()
                    assert get_rect(buttons[index],c.byref(b))
                    px,py=(b.left+b.right)//2,(b.top+b.bottom)//2
                    def valid():
                        pos=position()
                        if not pos: return False
                        rect=w.RECT()
                        if not get_rect(find("BobPilot.Guide",None),c.byref(rect)): return False
                        return rect.left<=px<rect.right and rect.top<=py<rect.bottom
                    settle(valid)
                    hit=function("WindowFromPoint",w.HWND,w.POINT)(w.POINT(px,py))
                    assert hit==buttons[index], "overlay blocked hit"
                    assert fg()==hwnd
                    if "--click-through" in sys.argv:
                        import win32api
                        win32api.SetCursorPos((px,py))
                        root.update()
                        time.sleep(.12)
                        root.update()
                        assert fg()==hwnd and win32api.GetCursorPos()==(px,py)
                        assert user.WindowFromPoint(w.POINT(px,py))==buttons[index]
                        assert not any(win32api.GetAsyncKeyState(k)&0x8000 for k in (1,2,16,17,18,91,92))
                        capture=function("GetCapture",w.HWND)
                        try:
                            win32api.mouse_event(2,0,0)
                            settle(lambda:capture()==buttons[index])
                        finally:
                            win32api.mouse_event(4,0,0)
                            root.update()
                        settle(lambda:not capture())
                        assert fg()==hwnd
                        print('PASS mouse capture and release through guide',index+1)
                    print('guide',index+1,'dpi',function("GetDpiForWindow",w.UINT,w.HWND)(hwnd),'center',px,py,'hit ok',flush=True)
                verify_frame(0)
                frames=[position()]
                for step in [2,3]:
                    show(buttons[step-1],5)
                    wait(step)
                    verify_frame(step-1)
                    frames.append(position())
                assert None not in frames and len(set(frames))==3, frames
                assert call("pilot_modes",guide_action="cancel")["status"]=="idle"
                settle(lambda:position() is None)
                assert fg()==hwnd
                if "--popup" in sys.argv:
                    import threading
                    # A real owner-thread #32768 popup. Only read status while the modal
                    # loop runs. Dismiss our own window's menu without injected input.
                    item="Fixture Entry"
                    for button in buttons[1:]:show(button,0)
                    root.update()
                    res=call("pilot_desktop_click",hwnd=hwnd,guide_path=[labels[0],item])
                    assert res["status"]=="tutor_guided",res["status"]
                    wait(1)
                    before=position()
                    menu=function("CreatePopupMenu",w.HMENU)()
                    assert menu and function("AppendMenuW",w.BOOL,w.HMENU,w.UINT,c.c_size_t,w.LPCWSTR)(menu,0,7001,item)
                    box=w.RECT()
                    assert get_rect(hwnd,c.byref(box))
                    observed=[]
                    cancel=function("PostMessageW",w.BOOL,w.HWND,w.UINT,w.WPARAM,w.LPARAM)
                    def watch():
                        try:
                            until=time.monotonic()+4
                            while time.monotonic()<until:
                                time.sleep(.09)
                                status=call("pilot_modes",guide_action="status")
                                observed.append((status.get("status"),status.get("step"),position()!=before))
                                if observed[-1]==("guiding",2,True): break
                        finally:
                            cancel(hwnd,0x001f,0,0)
                    observer=threading.Thread(target=watch,daemon=True)
                    observer.start()
                    selected=function("TrackPopupMenu",w.UINT,w.HMENU,w.UINT,c.c_int,c.c_int,c.c_int,w.HWND,c.c_void_p)(menu,0x180,box.left+245,box.top+160,0,hwnd,None)
                    observer.join(timeout=5)
                    function("DestroyMenu",w.BOOL,w.HMENU)(menu)
                    assert not observer.is_alive() and not selected
                    assert observed and observed[-1]==("guiding",2,True),observed[-3:]
                    assert call("pilot_modes",guide_action="cancel")["status"]=="idle"
                    settle(lambda:position() is None)
                    print("PASS native popup, no item selected")
                if "--displays" in sys.argv:
                    import win32api
                    for mon,_,bounds in win32api.EnumDisplayMonitors():
                        x,y,r,b=win32api.GetMonitorInfo(mon)["Work"]
                        if r-x<650 or b-y<500:continue
                        assert function("MoveWindow",w.BOOL,w.HWND,c.c_int,c.c_int,c.c_int,c.c_int,w.BOOL)(hwnd,x+96,y+94,520,360,True)
                        root.update()
                        for button in buttons[1:]:show(button,0)
                        res=call("pilot_desktop_click",hwnd=hwnd,guide_path=labels)
                        assert res["status"]=="tutor_guided",res["status"]
                        for index in range(3):
                            show(buttons[index],5)
                            wait(index+1)
                            verify_frame(index)
                        assert call("pilot_modes",guide_action="cancel")["status"]=="idle"
                        settle(lambda:position() is None)
                        assert fg()==hwnd
                    assert function("SetWindowTextW",w.BOOL,w.HWND,w.LPCWSTR)(buttons[1],labels[0])
                    root.update()
                    duplicate=call("pilot_desktop_click",hwnd=hwnd,guide_path=labels)
                    assert duplicate["status"]=="guide_ambiguous" and duplicate["execution_status"]=="not_executed",duplicate["status"]
                    assert position() is None
                    print("duplicate labels blocked")
                print("P12d OK | visible fixture | UIA 1 -> 2 -> 3 | three overlay positions | cancel | mouse assist",result["mouse_assist"])
                return
            windows=call("pilot_desktop_list_windows")
            assert str(hwnd) in json.dumps(windows), "fixture window not found in candidate desktop"

            r=call("pilot_desktop_click",hwnd=hwnd,x_norm=500,y_norm=500,step=1,total=3,
                   label="View",target_rect=[400,400,600,600])

            if fg() is None:
                assert (r["status"],r["execution_status"]) == ("guide_target_changed","not_executed")
                assert position() is None
                assert call("pilot_desktop_focus_window",hwnd=hwnd)["status"]=="mode_tutor_only"
                call("pilot_kill_switch",mode="trigger")
                assert call("pilot_desktop_zoom_crop",at_cursor=True)["status"]=="emergency_stopped"
                print("P12 OK | isolated HWND | no escalation | no foreground -> refused | focus refused | stop blocked crop | visible guide test skipped",flush=True)
                return
            assert r["status"]=="tutor_guided" and r["execution_status"]=="not_executed", r["status"]
            assert r["source"]=="explicit" and fg()==hwnd
            before = position()
            assert before is not None
            time.sleep(2.4)
            assert position()==before, "guide vanished prematurely"
            assert function("MoveWindow",w.BOOL,w.HWND,c.c_int,c.c_int,c.c_int,c.c_int,w.BOOL)(hwnd,150,140,480,300,True)
            time.sleep(.45)
            assert position()==(before[0]+30,before[1]+20) and fg()==hwnd
            call("pilot_modes",control_mode="observe")
            time.sleep(.45)
            assert position() is None
            print("P12 OK | isolated desktop | no mode escalation | guide >2.4s | focus retained | followed +30,+20 | dismissed")
        finally:
            proc.stdin.close()
            assert proc.wait(timeout=4)==0



if __name__ == "__main__":
    if len(sys.argv)==3 and sys.argv[1]=="--fixture":
        # The window lifetime is confined to this process. Do not run a GUI
        # shutdown or switch desktops in the parent.
        sys.stdout=sys.stderr=open("fixture.log","w",encoding="utf-8",buffering=1)
        try:
            fixture(sys.argv[2])
        except BaseException:
            import traceback
            traceback.print_exc()
            sys.stderr.flush()
            os._exit(1)
        sys.stdout.flush()
        os._exit(0)
    elif len(sys.argv) in (3,4,5,6,7) and sys.argv[2]=="--visible-fixture":
        with TemporaryDirectory(prefix="bp-visible-") as tmp:
            shutil.copy2(Path(sys.argv[1]).resolve(strict=True), Path(tmp)/"bob-pilot.exe")
            os.environ["BOB_PILOT_STATE_DIR"]=tmp
            (Path(tmp)/"brain_config.json").write_text("{}",encoding="utf-8")
            prev=Path.cwd()
            try:
                os.chdir(tmp)
                fixture(None,True)
            finally:
                os.chdir(prev)
    else:
        run(Path(sys.argv[1]).resolve(strict=True))
