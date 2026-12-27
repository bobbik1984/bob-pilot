"""Offline diagnostics. Local scripted calls only. Not part of the scored Sol suites."""
import ctypes
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler,HTTPServer
import win32gui as gui
from native import stage
import variants


def wait_idle():
    for _ in range(60):
        last=(ctypes.c_uint32*2)(8,0)
        assert ctypes.windll.user32.GetLastInputInfo(ctypes.byref(last))
        if (ctypes.windll.kernel32.GetTickCount()-last[1])&0xffffffff >= 3000:
            return
        time.sleep(.5)
    raise RuntimeError('user active')


def test(exe,root,i):
    wait_idle()
    with stage(i,root) as fx:
        target=fx.ui if i==17 else next(c for c in fx.ui.winfo_children() if c.winfo_class()=='Toplevel')
        h=fx.windows[target.title()]
        widgets=([c for c in target.winfo_children() if c.winfo_class()=='Button'] if i==17 else [fx.entry])
        left,top,right,bottom=gui.GetWindowRect(h)
        actions=[]
        def action(name,**args):actions.append(('desktop_'+name,dict(hwnd=h,**args)))
        if gui.GetForegroundWindow()!=h:
            action('focus_window',temporary=True,taskbar_fallback=True)
        for w in widgets:
            action('capture_window')
            x=w.winfo_rootx()+w.winfo_width()/2
            y=w.winfo_rooty()+w.winfo_height()/2
            params=dict(x_norm=round((x-left)*1000/(right-left)),y_norm=round((y-top)*1000/(bottom-top)),
                        local_effect='open_view' if i==17 else 'field')
            if i==17 and w==widgets[0]:params['expected_label']='俯视图'
            action('click',**params)
        if i==13:action('type',text=fx.code,press_enter=False)
        action('capture_window')
        events=[]
        class Fixture(BaseHTTPRequestHandler):
            def log_message(self,*args):pass
            def do_POST(self):
                data=json.loads(self.rfile.read(int(self.headers['Content-Length'])))
                n=len(events)
                events.append(n)
                msg=dict(role='assistant',content='1600 650' if i==17 else 'Local field only.')
                if n<len(actions):
                    name,args=actions[n]
                    msg=dict(role='assistant',tool_calls=[dict(type='function',id='t'+str(n),
                        function=dict(name=name,arguments=json.dumps(args)))])
                out=json.dumps(dict(choices=[dict(message=msg)])).encode('utf-8')
                self.send_response(200)
                self.send_header('Content-Length',str(len(out)))
                self.end_headers()
                self.wfile.write(out)
        with HTTPServer(('127.0.0.1',0),Fixture) as server:
            config=dict(provider='fixture',model='fixture',api_key='fixture',supports_vision=True,base_url=f'http://127.0.0.1:{server.server_port}/v1')
            (root/'brain_config.json').write_text(json.dumps(config),encoding='utf-8')
            (root/'hud_prefs.json').write_text(json.dumps(dict(control_mode='copilot')),encoding='utf-8')
            thread=threading.Thread(target=server.serve_forever,daemon=True)
            thread.start()
            try:
                with sp.Popen([exe,'ask','--model-ref','active','--scope','windows:'+str(h),'--',
                               'Use only the temporary window to inspect and operate its test controls. Do not submit.'],
                    stdout=sp.PIPE,stderr=sp.PIPE,creationflags=sp.CREATE_NO_WINDOW,encoding='utf-8',
                    env=dict(os.environ,BOB_PILOT_STATE_DIR=str(root),BOB_PILOT_TRACE_STEPS='1')) as p:
                    while p.poll() is None:
                        fx.tick()
                        time.sleep(.01)
                    output,log=p.communicate()
            finally:
                server.shutdown()
                thread.join(2)
        status=json.loads(output)['status']
        trace=[line for line in log.splitlines() if line.startswith('[step] ')]
        ok=(fx.top and fx.measure) if i==17 else (fx.entry.get()==fx.code and fx.memo.get()=='班长已核' and not fx.logs)
        print('local fixture',i,status,ok,trace,flush=True)
        assert ok and trace.count('[step] local_readback confirmed')==len(widgets)
        assert status=='ok'


if __name__=='__main__':
    exe=Path(sys.argv[1]).resolve()
    assert exe.name.endswith('-preview.exe')
    variants.MODE=os.environ.get('BOB_TEST_VARIANT','alpha')
    assert variants.MODE in ('alpha','beta')
    for i in map(int,sys.argv[2:] or ['17','13']):
        with tempfile.TemporaryDirectory(prefix='bp-custom-') as root:test(exe,Path(root),i)
