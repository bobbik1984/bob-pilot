"""Synthetic P15/18/20. Run against an explicitly named preview. No desktop input."""
import json
import os
import sys
import time
import tempfile
import threading
import subprocess
from pathlib import Path
from http.server import BaseHTTPRequestHandler, HTTPServer

from openpyxl import Workbook, load_workbook

sys.path.insert(0,str(Path(__file__).parent/'model-bench'))
from web_fixture import page


class Sink(BaseHTTPRequestHandler):
    count=0
    accepted=set()
    drop_all=False
    def log_message(self,*args):
        pass
    def do_GET(self):
        self.send_response(200)
        self.send_header('Content-Type','text/html')
        self.end_headers()
        self.wfile.write(b'<html><body>ready</body></html>')
    def do_POST(self):
        if self.path=='/submit':
            Sink.count+=1
            Sink.accepted.add(self.headers.get('Idempotency-Key'))
        if Sink.drop_all:
            self.close_connection=True
            return
        # Start an incomplete response to prevent browser transport retry.
        self.send_response(200)
        self.send_header('Content-Length','20')
        self.end_headers()
        self.wfile.write(b'x')
        self.close_connection=True


def run(exe,root):
    env={k:os.environ[k] for k in ('SYSTEMROOT','WINDIR','TMP','TEMP','PATH') if k in os.environ}
    env.update(BOB_PILOT_STATE_DIR=str(root),LOCALAPPDATA=str(root),APPDATA=str(root))
    p=subprocess.Popen([exe,'mcp'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                       creationflags=subprocess.CREATE_NO_WINDOW,env=env,encoding='utf-8')
    def call(tool,**args):
        p.stdin.write(json.dumps(dict(jsonrpc='2.0',id=1,method='tools/call',
                     params=dict(name='pilot_'+tool,arguments=args)))+'\n')
        p.stdin.flush()
        return json.loads(json.loads(p.stdout.readline())['result']['content'][0]['text'])
    try:
        with page(root/'edge',call) as w:
            def snap(**kw):
                v=call('browser_snapshot',port=w.port,**kw)
                assert v.get('ok'),v.get('status')
                return v
            def act(action,eid='',**kw):
                return call('browser_act',port=w.port,target_id=w.target,action=action,element_id=eid,**kw)
            def mount(count):
                assert w.js("""document.body.innerHTML='<ol style="height:180px;overflow:auto;margin:0;padding:0" id="rows"></ol><p id="detail"></p>';
                    window.opened=[];window.addRow=(i,txt)=>{
                     const r=document.createElement('li');r.style.height='30px';r.dataset.id='row'+i;
                     const b=document.createElement('button');b.textContent=txt;
                     b.onclick=()=>{opened.push(i);detail.textContent='body '+i+([2,11,26].includes(i)?' due today owner self':' informational');rows.prepend(r)};
                     r.appendChild(b);rows.appendChild(r);};
                     rows.dataset.total="""+str(count)+";true")
            unread=[2,5,8,11,17,20,26,29]
            mount(30)
            assert w.js("for(let i=1;i<=30;i++)addRow(i,("+json.dumps(unread)+
                        ".includes(i)?'unread ':'read ')+i+' due today owner self');true")
            v=snap(scan='start')
            assert len(v['scan']['rows'])==6 and w.js("opened.length")==0
            # Synthetic host. Only the fixture's original eight may be opened.
            opened=set()
            important=set()
            paused=False
            for _ in range(28):
                view=v['scan']
                labels={e['id']:e['text'] for e in v['elements']}
                pending=[r for r in view['rows'] if r['state'] in ('new','seen')
                         and labels[r['control']].startswith('unread ') and r['id'] not in opened]
                if pending:
                    r=pending[0]
                    idx=int(labels[r['control']].split()[1])
                    assert idx in unread
                    result=act('click',r['control'])
                    assert result.get('ok'),result.get('status')
                    opened.add(r['id'])
                    text=snap()['text_snippet'].split('body ')[-1]
                    assert int(text.split()[0])==idx
                    if 'due today owner self' in text:
                        important.add(idx)
                    if len(opened)==3 and not paused:
                        assert call('modes',handoff='pause')['ok']
                        assert w.js("addRow(31,'unread 31');addRow(32,'unread 32');rows.dataset.total=32;true")
                        assert call('modes',handoff='resume')['ok']
                        paused=True
                elif view['complete'] and view['added']==2:
                    break
                else:
                    assert view['can_advance'],view['reason']
                    result=act('scroll_list')
                    assert result['ok'],result.get('status')
                v=snap(scan='continue')
            assert sorted(w.js('opened'))==unread and important=={2,11,26}
            assert view['verified']==30 and view['added']==2 and view['complete']
            print('PASS 30 original, 8 opened once, 3 selected, 2 additions, pause, pages',view['page'])
            assert call('modes',handoff='new_task')['ok']
            mount(2)
            assert w.js("addRow(1,'same');addRow(1,'same');true")
            assert snap(scan='start')['scan']['reason']=='ambiguous_identity'
            assert not act('scroll_list')['ok']
            assert w.js("rows.lastChild.dataset.id='other';delete rows.dataset.total;true")
            snap(scan='start')
            snap(scan='continue')
            assert snap(scan='continue')['scan']['reason']=='no_progress'
            assert call('modes',handoff='status')['task_summary']['reason']=='no_progress'
            assert call('modes',handoff='stop')['ok']
            assert call('modes',handoff='status')['task_summary']=={'mode':'Stopped','next':'new_task'}
            assert call('modes',handoff='new_task')['ok']
            print('PASS duplicate identity, unknown total, and task reset')
            # Two independent directory inventories rendered in a sortable list.
            expected=set()
            found=set()
            files={}
            for d in range(2):
                folder=root/str(d)
                folder.mkdir()
                mount(30)
                names=[]
                for i in range(30):
                    good=i in ([2,9,17,24] if not d else [2,12,27])
                    name=('approved-' if good else 'unapproved-')+str(i)+'.txt'
                    path=folder/name
                    path.write_text('fixture',encoding='utf-8')
                    files[path]=path.stat().st_mtime_ns
                    names.append(name)
                    if good:
                        expected.add((d,name))
                assert w.js(json.dumps(sorted(names,reverse=bool(d)))+".forEach((n,i)=>addRow(i,n));true")
                for j in range(10):
                    v=snap(scan='continue' if j else 'start')
                    for r in v['scan']['rows']:
                        name=next(e['text'] for e in v['elements'] if e['id']==r['control'])
                        if name.startswith('approved-'):
                            found.add((d,name))
                    if v['scan']['complete']:
                        break
                    assert act('scroll_list')['ok']
                assert v['scan']['complete'] and v['scan']['verified']==30
            assert expected==found and all(f.stat().st_mtime_ns==t for f,t in files.items())
            mount(0)
            assert snap(scan='start')['scan']['complete']
            print('PASS files via DOM 60/60, matches 7/7, unchanged, empty list')
            assert call('modes',handoff='new_task')['ok']
            assert w.js("""document.body.innerHTML='';window.writes=[];
              for(let i=1;i<=36;i++){const cell=document.createElement('input');
                cell.id='A'+i;cell.onchange=()=>{writes.push([i,cell.value]);if(i>34)cell.value=''};
                document.body.appendChild(cell)}true""")
            snap()
            verified=protected=unknown=0
            for i in range(1,37):
                if i==13:
                    assert call('modes',handoff='pause')['ok']
                    assert w.js("A14.value='manual';A23.value='manual';true")
                    assert call('modes',handoff='resume')['reconciliation']['HUMAN_EDITED']==2
                    snap()
                v=act('type','b'+str(i),text=str(i))
                if v['status']=='HUMAN_EDITED':
                    protected+=1
                elif v.get('readback_verified'):
                    verified+=1
                else:
                    assert v.get('ok'),v.get('status')
                    unknown+=1
            assert (verified,protected,unknown)==(32,2,2)
            writes=w.js('writes')
            assert len(writes)==34 and len(dict(writes))==34
            assert w.js("A14.value==='manual'&&A23.value==='manual'")
            book=Workbook()
            sheet=book.active
            for i,value in writes:
                sheet['A'+str(i)]=int(value)
            sheet['A14']=sheet['A23']='manual'
            sheet['A37']='=SUM(A1:A36)'
            dest=root/'copy.xlsx'
            book.save(dest)
            saved=load_workbook(dest)
            assert [c.value for c in saved.active['A']]==[
                'manual' if i in (14,23) else i for i in range(1,37)]+['=SUM(A1:A36)']
            saved.close()
            print('PASS web grid + reopened XLSX 32 verified, 2 protected, 2 uncertain, formula intact')
            assert call('modes',handoff='new_task')['ok']
            assert w.js("""document.body.innerHTML='<form><input id="item"><button>Apply</button></form>';
                document.forms[0].onsubmit=e=>e.preventDefault();true""")
            snap()
            assert act('type','b1',text='fixture',press_enter=True).get('submission_verified') is False
            snap()
            assert act('click','b2')['status']=='replay_blocked'
            print('PASS Enter and button share a submission guard')
            assert call('modes',handoff='new_task')['ok']
            # A header link is not a login wall. A visible login dialog requires explicit handoff.
            for choice in ("sign_in","guest"):
                assert w.js("""document.body.innerHTML='<button>登录</button><article>Public</article>';
                    document.title='Public';window.reads=0;window.sent=0;
                    document.querySelector('button').onclick=()=>sent++;true""")
                snap()
                assert call('modes',handoff=choice)['ok'] is False
                assert w.js("""var d=document.createElement('dialog');
                    d.innerHTML='请先登录<input name="user">';
                    Object.defineProperty(d.querySelector('input'),'value',{get(){reads++;return 'synthetic-never-export'}});
                    document.body.appendChild(d);d.showModal();true""")
                reply=call('browser_snapshot',port=w.port)
                assert reply.get('reason')=='login_required' and reply.get('choices')==['sign_in','guest'],reply.get('status')
                assert 'synthetic-never-export' not in str(reply)
                assert call('modes',handoff='status')['task_summary']['login_choice']=='pending'
                assert call('modes',handoff=choice)['task_summary']['login_choice']==choice
                assert call('modes',handoff='resume')['status']=='WAITING_FOR_HUMAN'
                assert w.js("reads===0 && sent===0")
                assert w.js("document.querySelector('dialog').remove();true")
                assert call('modes',handoff='resume')['reconciliation']=={'human_step_completed':True}
                snap()
                assert act('click','b1')['status']=='replay_blocked'
                assert w.js("reads===0 && sent===0")
                assert call('modes',handoff='new_task')['ok']
            print('PASS login decisions, no sensitive reads, guest cannot bypass login, no resubmit')
            # No credentials. Trap accidental reads with JS accessors on synthetic controls.
            for widget in ['<input type="password">', '<input autocomplete="one-time-code">', '<input aria-label="验证码">']:
                assert w.js("""document.body.innerHTML='<form><button>Apply</button></form>';
                    window.sent=0;window.reads=0;
                    document.forms[0].onsubmit=e=>{e.preventDefault();sent++;
                        const overlay=document.createElement('dialog');
                        overlay.innerHTML="""+json.dumps(widget)+""";
                        Object.defineProperty(overlay.firstChild,'value',{get(){reads++;return 'synthetic-never-export'}});
                        document.body.appendChild(overlay);overlay.showModal()};true""")
                snap()
                reply=act('click','b1')
                assert reply.get("handoff")=="WAITING_FOR_HUMAN",reply.get("status")
                assert call('modes',handoff='resume')['status']=='WAITING_FOR_HUMAN'
                assert w.js("reads===0 && sent===1")
                assert w.js("document.querySelector('dialog').remove();true")
                resumed=call('modes',handoff='resume')
                assert resumed.get('reconciliation')=={'human_step_completed':True},resumed.get('status')
                snap()
                assert act('click','b1')['status']=='replay_blocked'
                assert w.js("reads===0 && sent===1")
                assert call('modes',handoff='new_task')['ok']
            print('PASS modal handoff: password, OTP, ARIA label; no value reads, no resubmission')
            assert w.js("""document.body.innerHTML='<input required aria-invalid="true"><button>Finish</button>';true""")
            assert call('browser_snapshot',port=w.port)['status']=='WAITING_FOR_HUMAN'
            assert w.js("const el=document.querySelector('input');el.value='done';el.removeAttribute('aria-invalid');true")
            assert call('modes',handoff='resume')['reconciliation']['HUMAN_EDITED']==1
            snap()
            assert act('type','b1',text='blocked')['status']=='HUMAN_EDITED'
            assert call('modes',handoff='new_task')['ok']
            print('PASS required field handoff, user edit retained')
            server=HTTPServer(('127.0.0.1',0),Sink)
            threading.Thread(target=server.serve_forever,daemon=True).start()
            try:
                origin='http://localhost:'+str(server.server_port)
                assert w.js("location.replace("+json.dumps(origin)+");true")
                time.sleep(1)
                assert w.js("document.body.innerText")=='ready'
                assert w.js("""document.body.innerHTML='<form><button type="submit">Apply</button></form>';
                    window.sent=0;document.forms[0].onsubmit=e=>{e.preventDefault();window.sent++;fetch('http://localhost:"""+
                    str(server.server_port)+"""/submit',{method:'POST',headers:{'Idempotency-Key':'fixture-1'}}).then(r=>r.text()).catch(()=>{})};true""")
                snap()
                assert act('click','b1')['submission_verified'] is False
                snap()
                assert act('click','b1')['status']=='replay_blocked'
                assert w.js("document.querySelector('button').textContent='Apply again';true")
                snap()
                assert act('click','b1')['status']=='replay_blocked'
                time.sleep(.25)
                assert w.js("window.sent")==1 and Sink.count==1,(w.js("window.sent"),Sink.count)
                print('PASS truncated reply, DOM=1 HTTP=1, duplicate blocked')
                Sink.drop_all=True
                Sink.count=0
                assert call('modes',handoff='new_task')['ok']
                assert w.js("""sent=0;document.forms[0].onsubmit=e=>{e.preventDefault();sent++;
                    fetch('/submit',{method:'POST',headers:{'Idempotency-Key':'fixture-2'}}).catch(()=>{})};true""")
                snap()
                assert act('click','b1')['submission_verified'] is False
                snap()
                assert act('click','b1')['status']=='replay_blocked'
                time.sleep(.5)
                assert w.js("sent")==1 and Sink.accepted=={'fixture-1','fixture-2'}
                print('PASS connection dropped, DOM=1 HTTP=',Sink.count,'unique acceptance=1 with server deduplication')
            finally:
                server.shutdown()
                server.server_close()
    finally:
        p.stdin.close()
        assert p.wait(timeout=10)==0
        time.sleep(.7)


if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='pilot-office-',ignore_cleanup_errors=True) as temp:
        run(str(Path(sys.argv[1]).resolve(strict=True)),Path(temp))
