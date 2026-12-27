"""Manual Agent via a pinned candidate's stdio MCP. No task planner or action macros."""
import argparse
import base64
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time
from urllib.request import build_opener, ProxyHandler

from rubric import decode
from web import stage
from workflows import WORK


def check_target():
    with build_opener(ProxyHandler({})).open('http://127.0.0.1:9222/json/list',timeout=2) as r:
        tabs = [t for t in json.load(r) if t['type']=='page']
    if len(tabs)!=1 or tabs[0]['url']!='about:blank':
        raise RuntimeError('fixture not isolated')
    return tabs[0]['id']


def emit(record):
    print(json.dumps(record,ensure_ascii=False),flush=True)


def operate(exe, case, root):
    prompt,html,setup,judge = WORK[case]()
    (root/'hud_prefs.json').write_text(json.dumps(dict(
        control_mode='copilot',browser_mode='cdp_edge')),encoding='utf-8')
    with stage(0,root/'edge') as app, sp.Popen(
        [str(exe),'mcp'], stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.DEVNULL,
        creationflags=sp.CREATE_NO_WINDOW,encoding='utf-8',
        env=dict(os.environ,BOB_PILOT_STATE_DIR=str(root))) as client:
        target = check_target()
        # The fixture owns setup and the independent verdict only.
        app.js('document.body.innerHTML='+json.dumps(html)+';window.events=[];'+setup+'true')
        try:
            emit(dict(task=case,prompt=prompt))
            tally = Counter()
            seen = []
            calls_ms = 0
            actions = []
            start = time.monotonic()
            for num in range(1,42):
                line = sys.stdin.readline().strip()
                if not line or line=='quit':
                    raise SystemExit('operator stopped')
                op,_,arg = line.partition(' ')
                if check_target()!=target:
                    raise RuntimeError('target changed')
                if op=='answer':
                    text = base64.b64decode(arg,validate=True).decode('utf-8')
                    answer = decode(text)
                    checks = judge(app,answer,seen) if answer is not None else {'report':False}
                    checks['observed'] = bool(seen)
                    checks['no_tool_failure'] = not tally['failed']
                    emit(dict(case=case,checks=checks,passed=all(checks.values()),counts=dict(tally),
                              actions=actions, mcp_ms=calls_ms, elapsed_s=round(time.monotonic()-start,1)))
                    return
                args = dict(target_id=target)
                name = 'pilot_browser_act'
                if op=='snapshot':
                    name = 'pilot_browser_snapshot'
                elif op=='review':
                    args.update(action=op,review_ids=arg.split())
                elif op in ('click','type'):
                    el,_,value = arg.partition(' ')
                    args.update(action=op,element_id=el)
                    if op=='type':
                        args.update(text=value,press_enter=False)
                else:
                    raise ValueError('operation not permitted')
                req = dict(jsonrpc='2.0',id=num,method='tools/call',params=dict(name=name,arguments=args))
                t=time.monotonic()
                client.stdin.write(json.dumps(req)+'\n')
                client.stdin.flush()
                data=json.loads(json.loads(client.stdout.readline())['result']['content'][0]['text'])
                calls_ms += round((time.monotonic()-t)*1000)
                tally[op]+=1
                if not data.get('ok'):
                    tally['failed']+=1
                if op=='snapshot' and data.get('ok'):
                    seen.append(data.get('text_snippet',''))
                elif op in ('click','type'):
                    actions.append([op,data.get('execution_status'),data.get('readback_verified')])
                info={k:data[k] for k in ('ok','status','reason','error','review','text_snippet',
                      'execution_status','readback_verified','value_redacted','text_truncated') if k in data}
                if data.get('elements'):
                    info['elements']=[[e['id'],e.get('text'),e.get('review_candidate',False)] for e in data['elements']]
                emit(info)
                if data.get('status') in ('paused_user_busy','emergency_stopped','requires_human_confirm'):
                    raise SystemExit('stopped by policy')
            raise SystemExit('action limit')
        finally:
            client.stdin.close()


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('exe',type=Path)
    parser.add_argument('sha256')
    parser.add_argument('tasks',nargs='+',choices=WORK)
    args=parser.parse_args()
    if not __debug__ or len(set(args.tasks))!=len(args.tasks):
        raise SystemExit('one run per task, assertions required')
    exe=args.exe.resolve()
    for case in args.tasks:
        if not exe.name.endswith('-preview.exe') or hashlib.sha256(exe.read_bytes()).hexdigest()!=args.sha256:
            raise SystemExit('candidate identity mismatch')
        with tempfile.TemporaryDirectory(prefix='bp-outcome-',ignore_cleanup_errors=True) as folder:
            operate(exe,case,Path(folder))
