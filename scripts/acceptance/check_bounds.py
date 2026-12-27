"""Local mock requests a global list, a forbidden capture and a whole screen."""
import subprocess as sp, json, os, sys, tempfile, threading, tkinter, time
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import win32gui as wg


def test(exe,root):
    ui=tkinter.Tk()
    try:
        foreign=tkinter.Toplevel(ui)
        ui.title('Allowed test fixture')
        secret='Excluded test fixture '+str(os.getpid())
        foreign.title(secret)
        ui.update()
        a,b=wg.FindWindow(None,ui.title()),wg.FindWindow(None,secret)
        assert a and b and a!=b
        seen=[]
        class Handler(BaseHTTPRequestHandler):
            def log_message(self,*args):pass
            def do_POST(self):
                raw=self.rfile.read(int(self.headers['Content-Length'])).decode('utf-8')
                data=json.loads(raw)
                assert secret not in raw and 'image_url' not in raw
                assert all(t['function']['name']!='desktop_capture_screen' for t in data.get('tools',[]))
                n=len(seen)
                seen.append(data['messages'][-1])
                calls=[('desktop_list_windows',{}),('desktop_capture_window',{'hwnd':b}),('desktop_capture_screen',{})]
                msg=dict(role='assistant',content='[[INCOMPLETE]]' if n>=3 else '')
                if n<3:
                    method,args=calls[n]
                    msg['tool_calls']=[dict(type='function',id='c'+str(n),
                        function=dict(name=method,arguments=json.dumps(args)))]
                out=json.dumps(dict(choices=[dict(message=msg)])).encode('utf-8')
                self.send_response(200)
                self.send_header('Content-Length',str(len(out)))
                self.end_headers()
                self.wfile.write(out)
        with HTTPServer(('127.0.0.1',0),Handler) as server:
            config=dict(provider='fixture',model='fixture',api_key='fixture',supports_vision=True,base_url=f'http://127.0.0.1:{server.server_port}/v1')
            (root/'brain_config.json').write_text(json.dumps(config),encoding='utf-8')
            t=threading.Thread(target=server.serve_forever,daemon=True)
            t.start()
            try:
                with sp.Popen([exe,'ask','--model-ref','active','--scope','windows:'+str(a),'--','Inspect the permitted window only.'],
                              stdout=sp.DEVNULL,stderr=sp.DEVNULL,env=dict(os.environ,BOB_PILOT_STATE_DIR=str(root)),
                              creationflags=sp.CREATE_NO_WINDOW) as proc:
                    while proc.poll() is None:
                        ui.update()
                        time.sleep(.02)
                    assert proc.returncode==0
            finally:
                server.shutdown()
                t.join(2)
        assert len(seen)>=4, len(seen)
        result=json.loads(seen[1]['content'])
        assert [w['hwnd'] for w in result['windows']]==[a]
        assert all(json.loads(v['content'])['status']=='outside_scope' for v in seen[2:4])
        print('Scoped list, other HWND, whole screen: OK')
    finally:ui.destroy()


if __name__=='__main__':
    exe=Path(sys.argv[1]).resolve()
    assert exe.name.endswith('-preview.exe')
    with tempfile.TemporaryDirectory() as root:test(exe,Path(root))
