"""Observe activation of disposable windows. No model. Opt in to the verified shell path."""
from pathlib import Path
import json, os, subprocess, sys, tempfile, time
import tkinter as tk
import win32gui as wg
import win32process as wp


def check(exe, root):
    (root/'hud_prefs.json').write_text(json.dumps(dict(control_mode='copilot')),encoding='utf-8')
    ui = tk.Tk()
    try:
        windows = [ui, tk.Toplevel(ui)]
        handles = []
        for i,w in enumerate(windows):
            title = f'Synthetic activation {os.getpid()}-{i}'
            w.title(title)
            w.geometry(f'350x150+{100+400*i}+200')
            tk.Label(w,text=title).pack(pady=35)
            ui.update()
            h = wg.FindWindow(None,title)
            assert h and wp.GetWindowThreadProcessId(h)[1] == os.getpid()
            handles.append(h)
        before = wg.GetForegroundWindow()
        target = next(h for h in handles if h!=before)
        import win32con as wc
        l,t,r,b = wg.GetWindowRect(target)
        height = wg.ClientToScreen(target,(0,0))[1]-t
        pt = (l+(r-l)*2//5,t+height*2//3)
        print(dict(width=r-l,height=height,style=hex(wg.GetWindowLong(target,wc.GWL_STYLE)),
                   extended=hex(wg.GetWindowLong(target,wc.GWL_EXSTYLE)),visible=wg.WindowFromPoint(pt)==target,
                   hit=wg.SendMessage(target,wc.WM_NCHITTEST,0,(pt[0]&65535)|((pt[1]&65535)<<16))),flush=True)
        req = dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(
            name='pilot_desktop_focus_window',arguments=dict(hwnd=target,temporary=True,taskbar_fallback='--shell' in sys.argv)))
        with subprocess.Popen([exe,'mcp'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,encoding='utf-8',creationflags=subprocess.CREATE_NO_WINDOW,
                env=dict(os.environ,BOB_PILOT_STATE_DIR=str(root))) as proc:
            proc.stdin.write(json.dumps(req)+'\n')
            proc.stdin.close()
            start = time.monotonic()
            while proc.poll() is None:
                ui.update()
                time.sleep(.02)
                assert time.monotonic()-start<100
            reply=json.loads(json.loads(proc.stdout.read())['result']['content'][0]['text'])
        actual = wg.GetForegroundWindow()==target
        print(dict(initial_owner='fixture' if before in handles else 'external' if before else 'none',
                   actual=actual, **{k:reply.get(k) for k in ('ok','status','method','set_foreground_returned','shell_result','duration_ms','preflight_ms')}))
        assert reply.get('ok') is True and actual
    finally:
        ui.destroy()


if __name__=='__main__':
    exe = Path(sys.argv[1]).resolve()
    assert exe.name.endswith('-preview.exe')
    with tempfile.TemporaryDirectory() as d:
        check(exe,Path(d))
