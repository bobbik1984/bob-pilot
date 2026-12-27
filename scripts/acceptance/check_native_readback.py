"""Exercise only this process's temporary Win32 EDIT through a candidate MCP."""
import ctypes
import threading
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time

import win32con as wc
import win32gui as gui


def run(exe, root):
    assert exe.name.endswith('-preview.exe')
    (root/'hud_prefs.json').write_text(json.dumps(dict(control_mode='copilot')), encoding='utf-8')
    last=(ctypes.c_uint32*2)(8,0)
    assert ctypes.windll.user32.GetLastInputInfo(ctypes.byref(last))
    assert ((ctypes.windll.kernel32.GetTickCount()-last[1]) & 0xffffffff)>3000, 'user active'
    cls=gui.WNDCLASS()
    cls.hInstance=gui.GetModuleHandle(None)
    cls.lpszClassName='TemporaryProofWindow'
    cls.lpfnWndProc=gui.DefWindowProc
    gui.RegisterClass(cls)
    h=gui.CreateWindowEx(wc.WS_EX_APPWINDOW,cls.lpszClassName,'Temporary field proof',wc.WS_OVERLAPPEDWINDOW,
                       80,80,460,160,0,0,cls.hInstance,None)
    try:
        e=gui.CreateWindow('EDIT','A00B',wc.WS_VISIBLE|wc.WS_CHILD|wc.WS_BORDER,
                           16,20,360,35,h,0,0,None)
        gui.ShowWindow(h,wc.SW_SHOW)
        gui.UpdateWindow(h)
        gui.PumpWaitingMessages()
        with sp.Popen([str(exe),'mcp'],env=dict(os.environ,BOB_PILOT_STATE_DIR=str(root)),
                      stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.DEVNULL,encoding='utf-8',
                      creationflags=sp.CREATE_NO_WINDOW) as p:
            def request(i,tool,**args):
                body=dict(jsonrpc='2.0',id=i,method='tools/call',params=dict(
                    name='pilot_'+tool,arguments=dict(hwnd=h,**args)))
                p.stdin.write(json.dumps(body)+'\n')
                p.stdin.flush()
                replies=[]
                t=threading.Thread(target=lambda:replies.append(p.stdout.readline()),daemon=True)
                t.start()
                deadline=time.monotonic()+30
                while t.is_alive():
                    gui.PumpWaitingMessages()
                    assert time.monotonic()<deadline,'fixture timeout'
                    t.join(.005)
                return json.loads(replies[0])['result']['content'][0]['text']
            try:
                if sys.argv[2:]==['--expect-locked']:
                    # Never generate input or unlock the session. Invoke only for an already locked session.
                    assert gui.GetForegroundWindow()!=h
                    status=json.loads(request(1,'desktop_focus_window',taskbar_fallback=True))
                    print('locked preflight',status.get('status'),status.get('execution_status'))
                    assert status['status']=='session_locked' and status['execution_status']=='not_executed'
                    assert gui.GetWindowText(e)=='A00B' and gui.GetForegroundWindow()!=h
                    print('PASS lock distinct from user takeover, no input')
                    return
                if gui.GetForegroundWindow()!=h:
                    status=json.loads(request(1,'desktop_focus_window',taskbar_fallback=True))
                    print('focus',status.get('status'))
                    assert status['ok']
                gui.SetFocus(e)
                gui.SendMessage(e,wc.EM_SETSEL,1,3)
                gui.PumpWaitingMessages()
                assert gui.GetForegroundWindow()==h and gui.GetFocus()==e,'fixture not foreground'
                response=request(2,'desktop_type',text='Q78',press_enter=False)
            finally:
                p.stdin.close()
        result=json.loads(response)
        print(result.get('status'),result.get('execution_status'),result.get('field_proof',{}).get('channel'))
        assert gui.GetWindowText(e)=='AQ78B'
        assert result['execution_status']=='confirmed' and result['field_proof']['samples']==2
        assert result['value_redacted'] and 'Q78' not in response
        print('PASS native selection replacement, exact readback, masked receipt')
    finally:
        gui.DestroyWindow(h)


if __name__=='__main__':
    with tempfile.TemporaryDirectory() as root:
        run(Path(sys.argv[1]).resolve(),Path(root))
