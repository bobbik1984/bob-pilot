"""Test two synthetic protected windows on a private Win32 desktop. No input injection."""
from importlib import import_module
import ctypes as c
from ctypes import wintypes as w
import json
import os
from pathlib import Path
from queue import Queue
import subprocess as sp
import sys
import threading
import time

isolation = import_module("check-p12")
user, kernel, function = isolation.user, isolation.kernel, isolation.function


def check_desktop(name):
    assert name.startswith("BobPilotFixture") and len(name) == 47
    current = function("GetThreadDesktop", w.HANDLE, w.DWORD)(kernel.GetCurrentThreadId())
    buf = c.create_unicode_buffer(100)
    assert function("GetUserObjectInformationW", w.BOOL, w.HANDLE, c.c_int, c.c_void_p, w.DWORD,
                    c.c_void_p)(current, 2, buf, c.sizeof(buf), None) and buf.value == name


def fixture(name):
    read_only = name == "read-pair"
    visible = read_only or name == "visible-pair"
    if not visible:
        check_desktop(name)
    assert Path(sys.executable).name.lower() == "weixin.exe"
    create = function("CreateWindowExW", w.HWND, w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD,
                      c.c_int, c.c_int, c.c_int, c.c_int, w.HWND, w.HMENU, w.HINSTANCE, c.c_void_p)
    show = function("ShowWindow", w.BOOL, w.HWND, c.c_int)
    iconic = function("IsIconic", w.BOOL, w.HWND)
    fg = function("GetForegroundWindow", w.HWND)
    windows = [create(0, "STATIC", title, 0x00cf0000, 50, 50, 400, 260, None, None, None, None)
               for title in ("微信", "搜索聊天记录", "Fixture")]
    assert all(windows)
    main, search, origin = windows
    for hwnd in windows:
        show(hwnd, (7 if hwnd != origin else 4) if read_only else (6 if hwnd != origin else 5))
    assert iconic(main) and iconic(search)
    state = Path(os.environ["BOB_PILOT_STATE_DIR"])
    assert state == Path.cwd() / "state"
    prefs = state / "hud_prefs.json"

    def mode(value):
        prefs.write_text(json.dumps(dict(control_mode=value, wechat_mode="readonly")), encoding="utf-8")

    mode("observe")
    with sp.Popen([Path.cwd() / "bob-pilot.exe", "mcp"], stdin=sp.PIPE, stdout=sp.PIPE,
                  stderr=sp.DEVNULL, encoding="utf-8", creationflags=sp.CREATE_NO_WINDOW) as proc:
        def call(tool, **args):
            req = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name="pilot_"+tool, arguments=args))
            proc.stdin.write(json.dumps(req)+"\n")
            proc.stdin.flush()
            queue = Queue()
            threading.Thread(target=lambda: queue.put(proc.stdout.readline()), daemon=True).start()
            msg = w.MSG()
            end = time.monotonic()+10
            while queue.empty() and time.monotonic() < end:
                while user.PeekMessageW(c.byref(msg), None, 0, 0, 1):
                    user.TranslateMessage(c.byref(msg))
                    user.DispatchMessageW(c.byref(msg))
                time.sleep(.004)
            items = json.loads(queue.get(timeout=.1))["result"]["content"]
            meta = json.loads(items[0]["text"])
            if tool == "desktop_capture_window" and meta["ok"]:
                assert items[1]["type"] == "image" and items[1]["data"].startswith("iVBORw0KGgo")
            return meta
        try:
            if read_only:
                # Keep both synthetic targets in the background. No requests for desktop pixels.
                for target in (main, search):
                    denied = call("desktop_capture_window", hwnd=target)
                    assert not denied["ok"] and denied["message"] == "window_minimized"
                    mode("copilot")
                    before = fg()
                    visit = call("desktop_focus_window", hwnd=target, temporary=True, read_only_restore=True)
                    assert visit.get("method") == "show_no_activate" and visit.get("window_restored")
                    assert visit["next_action"] == "read_same_window_only" and fg() == before
                    assert not iconic(target) and fg() != target
                    result = call("desktop_capture_window", hwnd=target)
                    assert result["ok"], result.get("message")
                    assert result["capture_source"] == "windows_graphics_capture"
                    assert result["window"]["hwnd"] == target and result["window"]["pid"] == os.getpid()
                    assert result["bytes"] > 100 and fg() != target
                    show(target, 7)
                print("P23 OK | both synthetic background HWNDs returned PNG | no focus")
                return
            if not visible:
                listing = call("desktop_list_windows")
                assert all(str(h) in json.dumps(listing) for h in windows)
            result = call("desktop_focus_window", hwnd=main, taskbar_fallback=True, temporary=True)
            assert result["status"] == "mode_observe_only" and iconic(main)
            assert call("modes",control_mode="copilot")["status"] == "local_mode_change_required"
            assert call("modes",wechat_mode="interactive_confirm")["status"] == "local_mode_change_required"
            mode("copilot")
            assert call("desktop_inspect_html", hwnd=main)["status"] == "uia_forbidden_process"
            print("PASS local grant only, protected client UIA rejected")
            for target, other in [(main, search),(search, main)]:
                show(origin,5)
                if visible:
                    function("SetForegroundWindow",w.BOOL,w.HWND)(origin)
                    assert fg()==origin,"fixture needs foreground"

                result = call("desktop_focus_window", hwnd=target, taskbar_fallback=not visible, temporary=True, read_only_restore=True)
                print("restore", result.get("status"), result.get("method"), "minimized", bool(iconic(target)),
                      "foreground", fg()==target, "other minimized", bool(iconic(other)))
                assert not iconic(target) and iconic(other) and result.get("restore_requested")
                if fg()!=target:
                    assert result["method"]=="show_no_activate"
                    if visible:
                        assert fg()==origin
                    assert not result.get("ok") and result["status"]=="focus_not_confirmed"
                    assert result["window_restored"] and result["next_action"]=="read_same_window_only"
                else:
                    assert result.get("ok") and fg()==target and result.get("execution_status")=="confirmed"
                show(target, 6)
            mode("observe")
            assert call("desktop_focus_window", hwnd=search)["status"]=="mode_observe_only"
            assert iconic(search)
            print("P23 OK | isolated minimized main and search windows | revoked")
        finally:
            proc.stdin.close()


def visible_pair(exe, name):
    # Only synthetic HWNDs are addressed. No taskbar fallback, input, desktop capture or window enumeration.
    import shutil
    import tempfile
    with tempfile.TemporaryDirectory(prefix="bp-p23-") as d:
        root = Path(d)
        state = root / "state"
        state.mkdir()
        shutil.copy2(exe,root / "bob-pilot.exe")
        shutil.copy2(sys.executable,root / "Weixin.exe")
        env = {k:os.environ[k] for k in ("SYSTEMROOT","WINDIR","PATH","TEMP","TMP") if k in os.environ}
        env.update(LOCALAPPDATA=d,APPDATA=d,HOME=d,USERPROFILE=d,BOB_PILOT_STATE_DIR=str(state),
                   PYTHONHOME=sys.base_prefix, PATH=sys.base_prefix + os.pathsep + env["PATH"])
        proc = sp.run([str(root/"Weixin.exe"),"-B","-X","utf8",str(Path(__file__).resolve()),"--fixture",name],
                      cwd=root, env=env, creationflags=sp.CREATE_NO_WINDOW,timeout=35)
        # The bounded WGC worker may outlive its MCP parent briefly on Windows.
        deadline = time.monotonic() + 6
        while True:
            try:
                (root / "bob-pilot.exe").unlink()
                break
            except PermissionError:
                if time.monotonic() >= deadline:
                    raise
                time.sleep(.1)
        log=(root/"fixture.log").read_text(encoding="utf-8")
        print(log)
        assert proc.returncode==0 and "P23 OK" in log


if __name__ == "__main__":
    candidate=Path(__file__).resolve().parents[1]/"dist"/"bob-pilot-p23d-preview.exe"
    if len(sys.argv)==3 and sys.argv[1]=="--fixture":
        sys.stdout=sys.stderr=open("fixture.log","w",encoding="utf-8",buffering=1)
        fixture(sys.argv[2])
    elif sys.argv[1:] in (["--visible-fixture"], ["--read-fixture"]):
        visible_pair(candidate,
                     "read-pair" if sys.argv[1]=="--read-fixture" else "visible-pair")
    else:
        isolation.run(candidate,p23=True)
