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


def run(exe):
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
            command=c.create_unicode_buffer(sp.list2cmdline([sys.executable,"-B","-X","utf8",str(Path(__file__).resolve()),"--fixture",name]))
            block=c.create_unicode_buffer("\0".join(k+"="+v for k,v in sorted(env.items()))+"\0")
            if not kernel.CreateProcessW(None,command,None,None,False,sp.CREATE_NO_WINDOW|0x400,block,tmp,c.byref(si),c.byref(pi)):
                raise c.WinError(c.get_last_error())
            kernel.CloseHandle(w.HANDLE(pi.thread))
            try:
                status=kernel.WaitForSingleObject(w.HANDLE(pi.process),18000)
                log=(root/"fixture.log").read_text(encoding="utf-8")
                print(log)
                code=w.DWORD()
                assert kernel.GetExitCodeProcess(w.HANDLE(pi.process),c.byref(code))
                assert status==0 and code.value==0 and "P12 OK" in log
            finally:
                kernel.CloseHandle(w.HANDLE(pi.process))
    finally:
        function("CloseDesktop", w.BOOL, w.HANDLE)(desktop)


def fixture(name, visible=False):
    if not visible:
        assert name.startswith("BobPilotFixture") and len(name) == 47
        desktop = function("OpenDesktopW", w.HANDLE, w.LPCWSTR, w.DWORD, w.BOOL, w.DWORD)(name, 0, False, 0x01ff)
        assert desktop and function("SetThreadDesktop", w.BOOL, w.HANDLE)(desktop), c.get_last_error()
        current = function("GetThreadDesktop", w.HANDLE, w.DWORD)(kernel.GetCurrentThreadId())
        buf = c.create_unicode_buffer(100)
        assert function("GetUserObjectInformationW", w.BOOL, w.HANDLE, c.c_int, c.c_void_p, w.DWORD,
                        c.c_void_p)(current, 2, buf, c.sizeof(buf), None) and buf.value == name
    if visible:
        assert c.windll.shell32.SetCurrentProcessExplicitAppUserModelID("Local.GuideTest."+uuid4().hex)==0
    user.SetProcessDPIAware()
    create = function("CreateWindowExW", w.HWND, w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD,
                      c.c_int,c.c_int,c.c_int,c.c_int,w.HWND,w.HMENU,w.HINSTANCE,c.c_void_p)
    # The optional foreground fixture contains synthetic controls only.
    # Never inject input, switch desktops, or activate any third-party window.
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
                if visible:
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
                frames=[position()]
                for step in [2,3]:
                    show(buttons[step-1],5)
                    wait(step)
                    frames.append(position())
                assert None not in frames and len(set(frames))==3, frames
                assert call("pilot_modes",guide_action="cancel")["status"]=="idle"
                time.sleep(.45)
                assert position() is None and fg()==hwnd
                print("P12d OK | visible fixture | UIA 1 -> 2 -> 3 | three overlay positions | cancel | no input | mouse assist",result["mouse_assist"])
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
    elif len(sys.argv) in (3,4) and sys.argv[2]=="--visible-fixture":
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
