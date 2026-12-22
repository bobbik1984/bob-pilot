"""Exercise an isolated Windows desktop without switching to it or sending input."""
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


def fixture(name):
    assert name.startswith("BobPilotFixture") and len(name) == 47
    desktop = function("OpenDesktopW", w.HANDLE, w.LPCWSTR, w.DWORD, w.BOOL, w.DWORD)(name, 0, False, 0x01ff)
    assert desktop and function("SetThreadDesktop", w.BOOL, w.HANDLE)(desktop), c.get_last_error()
    current = function("GetThreadDesktop", w.HANDLE, w.DWORD)(kernel.GetCurrentThreadId())
    buf = c.create_unicode_buffer(100)
    assert function("GetUserObjectInformationW", w.BOOL, w.HANDLE, c.c_int, c.c_void_p, w.DWORD,
                    c.c_void_p)(current, 2, buf, c.sizeof(buf), None) and buf.value == name
    user.SetProcessDPIAware()
    create = function("CreateWindowExW", w.HWND, w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD,
                      c.c_int,c.c_int,c.c_int,c.c_int,w.HWND,w.HMENU,w.HINSTANCE,c.c_void_p)
    hwnd = create(0, "STATIC", "Fixture", 0x90000000, 120,120,480,300,None,None,None,None)
    assert hwnd
    function("SetForegroundWindow", w.BOOL, w.HWND)(hwnd)
    fg = function("GetForegroundWindow", w.HWND)

    find = function("FindWindowW", w.HWND, w.LPCWSTR, w.LPCWSTR)
    get_rect = function("GetWindowRect", w.BOOL, w.HWND, c.POINTER(w.RECT))
    def position():
        guide = find("BobPilot.Guide", None)
        r = w.RECT()
        if guide and get_rect(guide, c.byref(r)):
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
            end=time.monotonic()+4
            while reply.empty() and time.monotonic()<end:
                while user.PeekMessageW(c.byref(msg),None,0,0,1):
                    user.TranslateMessage(c.byref(msg))
                    user.DispatchMessageW(c.byref(msg))
                time.sleep(.01)
            return json.loads(json.loads(reply.get(timeout=.1))["result"]["content"][0]["text"])
        try:
            assert call("pilot_modes",control_mode="tutor")["modes"]["control_mode"]=="tutor"
            assert call("pilot_modes",control_mode="auto")["status"]=="local_mode_change_required"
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
    else:
        run(Path(sys.argv[1]).resolve(strict=True))
