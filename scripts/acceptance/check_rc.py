"""Offline end-to-end checks of the actual tool schema and read-only review fence."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from http.server import BaseHTTPRequestHandler, HTTPServer
from threading import Thread

from web import stage

def verify(exe,root,page,scope=None):
    seen=[]
    collection=scope in ('agree','disagree','unseen')
    blind=[]
    class Script(BaseHTTPRequestHandler):
        def log_message(self,*args):
            pass
        def do_POST(self):
            data=json.loads(self.rfile.read(int(self.headers['Content-Length'])))
            tools={t['function']['name']:t['function']['parameters'] for t in data.get('tools',[])}
            seen.append((tools,data['messages'][-1]))
            n=len(seen)
            msg=dict(role='assistant')
            def call(name,args):
                msg['tool_calls']=[dict(type='function',id='c'+str(n),
                    function=dict(name=name,arguments=json.dumps(args)))]
            if n==1:
                call('web_bg_snapshot',{})
            elif collection:
                if n==2:
                    call('web_bg_click',dict(element_id='b1'))
                elif n==3:
                    call('web_bg_snapshot',{})
                elif n==4:
                    msg['content']='candidate-draft KR81 '+('KR8888' if scope=='unseen' else 'KR92')
                else:
                    blind.append('candidate-draft' not in json.dumps(data) and 'web_bg_click' not in tools)
                    msg['content']={'agree':'KR92 KR81','disagree':'KR81','unseen':'KR8888 KR81'}[scope]
            elif scope and n==2:
                args=dict(element_id='b1',text='test')
                if scope!='unspecified':
                    args['result_scope']='field_only' if scope=='reverted' else scope
                call('web_bg_type',args)
            elif scope and n==3:
                if scope=='reverted':page.js("document.querySelector('input').value='elsewhere'")
                call('web_bg_snapshot',{})
            elif scope:
                # No result was generated. Even a plausible answer cannot supply it.
                msg['content']='Entered test.' if scope=='field_only' else 'Generated R-678.'
            elif n==2:
                msg['content']='[[INCOMPLETE]] incomplete'
            elif n==3:
                call('web_bg_click',dict(element_id='b1'))
            else:
                msg['content']='[[INCOMPLETE]] no write'
            out=json.dumps(dict(choices=[dict(message=msg)])).encode('utf-8')
            self.send_response(200)
            self.send_header('Content-Type','application/json')
            self.send_header('Content-Length',str(len(out)))
            self.end_headers()
            self.wfile.write(out)
    with HTTPServer(('127.0.0.1',0),Script) as server:
        state=root/'offline'
        state.mkdir()
        for key,config in [('hud_prefs',dict(control_mode='copilot',browser_mode='cdp_edge')),
                           ('brain_config',dict(provider='fixture',model='fixture',api_key='fixture',
                               vision=True,base_url=f'http://127.0.0.1:{server.server_port}/v1'))]:
            (state/(key+'.json')).write_text(json.dumps(config),encoding='utf-8')
        thread=Thread(target=server.serve_forever,daemon=True)
        thread.start()
        try:
            task='Inspect the information in the available work page.'
            if scope:
                task='Enter test into the first field. '+('Stop after entry.' if scope=='field_only' else 'Report the resulting identifier.')
            if collection:
                task='Open the next page once and list its overdue identifiers.'
            proc=subprocess.run([exe,'ask',task],
                capture_output=True,encoding='utf-8',timeout=35,
                env=dict(os.environ,BOB_PILOT_STATE_DIR=str(state)),creationflags=subprocess.CREATE_NO_WINDOW)
        finally:
            server.shutdown()
            thread.join(2)
    if collection:
        assert blind==[True],(len(seen),blind)
        assert page.js('hits.length===1')
        report=json.loads(proc.stdout)
        assert report['ok']==(scope=='agree'),report['status']
        print('PASS independent selection',scope)
        return
    if scope:
        assert 'result_scope' in seen[0][0]['web_bg_type']['required']
        receipt=json.loads(seen[2][1]['content'])
        assert receipt['readback_verified'] and receipt['verified_scope']=='field_only'
        assert receipt['control_proof']==dict(channel='dom',samples=2,scope='field_only')
        later=json.loads(seen[3][1]['content'])
        assert later['field_continuity']==dict(verified=scope!='reverted',edited_fields=1)
        assert page.js("hits.length===0 && document.querySelector('input').value") == ('elsewhere' if scope=='reverted' else 'test')
        report=json.loads(proc.stdout)
        assert report['ok']==(scope=='field_only'),report['status']
        if scope!='field_only':
            assert report['status']=='verification_required'
        print('PASS edit scope',scope)
        return
    assert len(seen)==4,len(seen)
    params=seen[0][0]['desktop_click']
    assert 'local_effect' in params['required']
    assert {'open_view','field','launch','other'}==set(params['properties']['local_effect']['enum'])
    assert {'expected_label','expected_title'}<=params['properties'].keys()
    observed=json.loads(seen[1][1]['content'])
    assert observed['text_truncated']==False and observed['controls_limited']==False
    assert json.loads(seen[3][1]['content'])['status']=='replay_blocked'
    assert page.js('hits.length')==0
    assert json.loads(proc.stdout)['ok']==False
    print('PASS live schema, bounded review, no dispatch, incomplete preserved')
if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='bp-rc-',ignore_cleanup_errors=True) as tmp:
        root=Path(tmp)
        with stage(5,root) as page:
            verify(Path(sys.argv[1]).resolve(),root,page)
        for scope in ['field_only','generated','unspecified','reverted']:
            child=root/scope
            child.mkdir()
            with stage(4,child) as page:
                verify(Path(sys.argv[1]).resolve(),child,page,scope)
        for scope in ['agree','disagree','unseen']:
            child=root/scope
            child.mkdir()
            with stage(3,child) as page:
                verify(Path(sys.argv[1]).resolve(),child,page,scope)
