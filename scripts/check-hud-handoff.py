"""Opt-in interactive P22b regression. Visible temporary Edge + HUD, loopback only."""
import ctypes
import json
import os
import secrets
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.request import build_opener, ProxyHandler

import websocket
import win32api as api
import win32con as con
import win32gui as gui
import win32process

user = ctypes.windll.user32
user.SetProcessDpiAwarenessContext(-4)
import uiautomation as auto


def until(probe, label, timeout=6):
    end = time.monotonic()+timeout
    while time.monotonic() < end:
        value = probe()
        if value:
            return value
        time.sleep(.08)
    raise AssertionError(label)


def windows(pid):
    found = {}
    def visit(h, _):
        if win32process.GetWindowThreadProcessId(h)[1] == pid:
            found[gui.GetClassName(h)] = h
    gui.EnumWindows(visit, None)
    return found


def click(hwnd, x, y):
    # Never click through to a different window, or continue after user takeover.
    point = (round(x),round(y))
    assert gui.IsWindowVisible(hwnd)
    api.SetCursorPos(point)
    time.sleep(.18)
    assert api.GetCursorPos()==point and gui.GetAncestor(gui.WindowFromPoint(point),2)==hwnd, "target covered or changed"
    assert not any(api.GetAsyncKeyState(k)&0x8000 for k in (1,2,16,17,18,91,92))
    api.mouse_event(con.MOUSEEVENTF_LEFTDOWN,0,0)
    api.mouse_event(con.MOUSEEVENTF_LEFTUP,0,0)
    time.sleep(.43)


def task_button():
    bar = gui.FindWindow("Shell_TrayWnd",None)
    controls = auto.ControlFromHandle(bar)
    buttons=[]
    for c,_ in auto.WalkControl(controls,maxDepth=16):
        if c.ControlTypeName != 'ButtonControl':
            continue
        if 'bobpilot' in c.AutomationId.lower().replace('-','') or c.Name.lower().replace('-','').startswith('bobpilot'):
            buttons.append(c)
    if len(buttons)==1:
        r=buttons[0].BoundingRectangle
        return bar,(r.left+r.right)//2,(r.top+r.bottom)//2
    assert not buttons, "ambiguous taskbar entry"


def run(exe, root):
    edge = Path(os.environ["ProgramFiles(x86)"])/"Microsoft/Edge/Application/msedge.exe"
    profile=root/"profile"
    marker="Fixture-"+secrets.token_hex(5)
    browser=subprocess.Popen([edge,'--disable-background-networking','--disable-component-update',
        '--disable-sync','--disable-extensions','--no-first-run','--no-default-browser-check',
        '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost','--proxy-server=http://127.0.0.1:1',
        '--user-data-dir='+str(profile),'--remote-debugging-address=127.0.0.1',
        '--remote-debugging-port=0','--window-size=690,560','--window-position=36,90',
        '--new-window','about:blank'],creationflags=subprocess.CREATE_NO_WINDOW,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    hud=ws=bws=server=port=None
    try:
        path=profile/"DevToolsActivePort"
        until(path.exists,"isolated edge",12)
        port=int(path.read_text(encoding='utf-8').splitlines()[0])
        with build_opener(ProxyHandler({})).open(f'http://127.0.0.1:{port}/json/version',timeout=3) as r:
            browser_url=json.load(r)['webSocketDebuggerUrl']
        assert browser_url.startswith(f'ws://127.0.0.1:{port}/devtools/browser/')
        bws=websocket.create_connection(browser_url,suppress_origin=True,timeout=4,http_no_proxy=['127.0.0.1'])
        bws.send(json.dumps(dict(id=8,method="SystemInfo.getProcessInfo")))
        pid,=[p['id'] for p in json.loads(bws.recv())['result']['processInfo'] if p['type']=='browser']
        def page():
            with build_opener(ProxyHandler({})).open(f'http://127.0.0.1:{port}/json/list',timeout=4) as r:
                return next((p for p in json.load(r) if p['type']=='page' and p['url']=='about:blank'),None)
        target=until(page,"blank page")
        url=target['webSocketDebuggerUrl']
        assert url.startswith(f'ws://127.0.0.1:{port}/devtools/page/')
        ws=websocket.create_connection(url,suppress_origin=True,timeout=4,http_no_proxy=['127.0.0.1'])
        def js(expr):
            ws.send(json.dumps(dict(id=1,method='Runtime.evaluate',params=dict(expression=expr,returnByValue=True))))
            while True:
                reply=json.loads(ws.recv())
                if reply.get('id')==1:
                    return reply['result']['result']['value']
        ws.send(json.dumps(dict(id=3,method='Page.navigate',params=dict(url="data:text/html,<title>"+marker+"</title><body></body>"))))
        until(lambda:js("document.title")==marker,"isolated synthetic page")
        ws.send(json.dumps(dict(id=4,method='Page.bringToFront')))
        def mount(title):
            assert js("document.title="+json.dumps(title)+";"+"""document.body.innerHTML='<h2>请先登录</h2><button style="font-size:20px;padding:24px">Complete fixture</button>';
                window.count=0;document.querySelector('button').onclick=()=>{window.count++;document.title='Public';document.body.innerHTML='<h2>Public</h2>'};true""")
        mount('登录 - '+marker)
        def bound():
            matches=[]
            def find(h,_):
                if gui.IsWindowVisible(h) and gui.GetClassName(h)=='Chrome_WidgetWin_1' and win32process.GetWindowThreadProcessId(h)[1]==pid and marker in gui.GetWindowText(h):
                    matches.append(h)
            gui.EnumWindows(find,None)
            return matches[0] if len(matches)==1 else None

        site=until(bound,"visible Edge app")
        gui.SetWindowPos(site,con.HWND_TOP,32,68,680,570,con.SWP_NOACTIVATE)
        history=[]
        inherited=[]
        class Mock(BaseHTTPRequestHandler):
            def log_message(self,*a):
                pass
            def do_POST(self):
                data=json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                prompts=[m['content'] for m in data['messages'] if m.get('role')=='user' and isinstance(m.get('content'),str)]
                request=prompts[-1]
                inherited.append(any("Local reconciliation:" in text or "User chose guest access" in text
                                     for text in prompts[:-1]))
                if len(history)>5: self.send_error(400); return
                done='human_step_completed' in request
                history.append((done,'User chose guest access' in request))
                message=dict(role='assistant',content='Fixture complete')
                if not done and request!='Check history' and not any(m.get('role')=='tool' for m in data['messages']):
                    message=dict(role='assistant',tool_calls=[dict(id='t1',type='function',
                        function=dict(name='desktop_inspect_html',arguments=json.dumps(dict(hwnd=site))))])
                raw=json.dumps(dict(choices=[dict(message=message,finish_reason='stop' if done else 'tool_calls')])).encode()
                self.send_response(200)
                self.send_header("Content-Type","application/json")
                self.send_header("Content-Length",str(len(raw)))
                self.end_headers()
                self.wfile.write(raw)
        server=ThreadingHTTPServer(('127.0.0.1',0),Mock)
        threading.Thread(target=server.serve_forever,daemon=True).start()
        state=root/"hud"
        state.mkdir()
        env={k:os.environ[k] for k in ('SYSTEMROOT','WINDIR','TMP','TEMP','PATH') if k in os.environ}
        env.update(BOB_PILOT_STATE_DIR=str(state),LOCALAPPDATA=str(state),APPDATA=str(state))
        config=dict(provider="fixture",model="fixture",base_url=f"http://127.0.0.1:{server.server_port}/v1",
                    api_key=secrets.token_hex(),vision=False,allow_fallback=False,max_steps=3)
        (state/'brain_config.json').write_text(json.dumps(config),encoding='utf-8')
        prefs=dict(pin_input=True,mouse_only=True,auto_resume=True,x=900,y=140,lang="zh")
        (state/'hud_prefs.json').write_text(json.dumps(prefs),encoding='utf-8')
        hud=subprocess.Popen([exe,'hud','--smoke-exit-ms','80000'],env=env,creationflags=subprocess.CREATE_NO_WINDOW,
                             stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        def ctrl(name):
            return until(lambda:windows(hud.pid).get('BobPilot'+name+'Rs'),name)
        orb=ctrl('OrbHud')
        pill=ctrl('InputPill')
        card=ctrl('ReplyCard')
        edit=until(lambda:gui.GetDlgItem(windows(hud.pid)['BobPilotEditHostRs'],1001),'edit')
        until(lambda:gui.IsWindowVisible(pill),'pill visible')
        scale=user.GetDpiForWindow(orb)/96
        def send(text):
            gui.SendMessage(edit, con.WM_SETTEXT,0,text)
            l,t,r,b=gui.GetWindowRect(pill)
            click(pill,r-(b-t)/2,(t+b)/2)
        def button(side):
            l,t,r,b=gui.GetWindowRect(card)
            click(card,l+(r-l)*(.25 if side==0 else .75),b-28*scale)
        def minimize():
            assert not task_button(), "existing BobPilot taskbar group"
            l,t,r,b=gui.GetWindowRect(orb)
            cx,cy=(l+r)/2,b-42*scale
            api.SetCursorPos((round(cx),round(cy)))
            time.sleep(.45)
            click(orb,cx-33.2*scale,cy-26.2*scale)
            until(lambda:gui.IsIconic(orb),'orb minimized')
            time.sleep(.7)
            assert not any(gui.IsWindowVisible(h) for h in (pill,edit,card))
            target=until(task_button,'new BobPilot taskbar button')
            assert target==task_button() and gui.IsIconic(orb)
            click(*target)
            until(lambda:not gui.IsIconic(orb) and gui.IsWindowVisible(edit),'taskbar restore')
            assert gui.GetWindowRect(orb)==(l,t,r,b)
            until(lambda:not task_button(),'taskbar entry removed')
            print('PASS mouse minimize, taskbar click, restore geometry')
        def complete():
            assert marker in gui.GetWindowText(site)
            x,y=js("""(()=>{let b=document.querySelector('button').getBoundingClientRect();return [(screenX+outerWidth/2-innerWidth/2+b.left+b.width/2)*devicePixelRatio,(screenY+outerHeight-innerHeight+b.top+b.height/2)*devicePixelRatio]})()""")
            click(site,x,y)
            assert js("window.count")==1
        gui.SendMessage(edit,con.WM_SETTEXT,0,'Test draft')
        minimize()
        assert gui.SendMessage(edit,con.WM_GETTEXTLENGTH)==10
        print('PASS unsent draft retained')
        for i,guest in enumerate([False,True]):
            if i:
                mount(marker)
                until(bound,'same Edge app')
                time.sleep(.7)
            send("Demo "+str(i))
            until(lambda:len(history)>2*i,'local planning request')
            until(lambda:gui.IsWindowVisible(card),'paused card')
            time.sleep(.7)
            print('pause',i,'requests',len(history),'card height',gui.GetWindowRect(card)[3]-gui.GetWindowRect(card)[1])
            assert len(history)==2*i+1 and not history[-1][0]
            button(int(guest))
            time.sleep(.9)
            assert gui.IsWindowVisible(card) and js('window.count')==0 and len(history)==2*i+1
            if not guest:
                minimize()
                assert gui.IsWindowVisible(card)
            button(0)
            time.sleep(.9)
            assert gui.IsWindowVisible(card) and len(history)==2*i+1
            complete()
            time.sleep(4.6)
            assert len(history)==2*i+1, "unexpected automatic resume"
            button(0)
            until(lambda:len(history)==2*i+2,'manual resume')
            assert history[-1]==(True,guest) and js('window.count')==1
            print('PASS', 'guest' if guest else 'sign-in','recheck, no auto-resume, no replay')
            time.sleep(.8)
        send("Check history")
        until(lambda:len(history)>=5,'independent follow-up request')
        assert history[-1]==(False,False) and not any(inherited), "previous handoff leaked into a later turn"
        print('PASS follow-up isolated from earlier login and guest decisions')
    finally:
        if hud:
            h=windows(hud.pid).get('BobPilotOrbHudRs')
            if h: gui.PostMessage(h,con.WM_CLOSE,0,0)
        if bws:
            bws.send(json.dumps(dict(id=2,method='Browser.close')))
            bws.close()
        elif not ws and port:
            with build_opener(ProxyHandler({})).open(f'http://127.0.0.1:{port}/json/version',timeout=3) as r:
                close_url=json.load(r)['webSocketDebuggerUrl']
            assert close_url.startswith(f'ws://127.0.0.1:{port}/devtools/browser/')
            ws=websocket.create_connection(close_url,suppress_origin=True,timeout=4,http_no_proxy=['127.0.0.1'])
        if ws:
            if not bws: ws.send(json.dumps(dict(id=2,method='Browser.close')))
            ws.close()
        if server: server.shutdown()
        if hud: hud.wait(timeout=6)
        browser.wait(timeout=10)


if __name__=="__main__":
    candidate=Path(sys.argv[1]).resolve(strict=True)
    assert candidate.name.endswith("-preview.exe") and sys.argv[2:]==['--mouse']
    with tempfile.TemporaryDirectory(prefix='bp-login-',ignore_cleanup_errors=True) as tmp:
        run(str(candidate),Path(tmp))
