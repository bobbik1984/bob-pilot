"""Local-only CDP contract. Test the actual candidate through stdio, no model."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile

from web import stage


def check(exe, root, fx):
    state = root / 'state'
    state.mkdir()
    (state / 'hud_prefs.json').write_text(json.dumps(
        dict(control_mode='copilot', browser_mode='cdp_edge')), encoding='utf-8')
    p = sp.Popen([exe, 'mcp'], stdin=sp.PIPE, stdout=sp.PIPE,
                 encoding='utf-8', creationflags=sp.CREATE_NO_WINDOW,
                 env=dict(os.environ, BOB_PILOT_STATE_DIR=str(state)))

    def call(name, **args):
        req = dict(jsonrpc='2.0', id=1, method='tools/call',
                   params=dict(name='pilot_browser_'+name, arguments=args))
        p.stdin.write(json.dumps(req)+'\n')
        p.stdin.flush()
        result = json.loads(p.stdout.readline())['result']
        return json.loads(result['content'][0]['text'])

    try:
        def act(i, **args):
            return call('act', action='type' if args else 'click', element_id='b'+str(i),
                        target_id=view['target_id'], **args)
        view = call('snapshot')
        assert view['ok'] and 'observation_id' in view
        scroll=call("act",action="scroll_list",target_id=view["target_id"])
        assert scroll.get("dispatch_count")==0 and scroll.get("stage")=="before_dispatch",scroll.get("status")
        assert fx.js("const b=document.querySelector('button');b.replaceWith(b.cloneNode(true));true")
        stale=act(4)
        assert stale['status']=='target_changed' and stale['dispatch_count']==0
        assert stale['stage']=='before_dispatch' and fx.js("hits.length===0")
        view=call('snapshot')
        assert view['target_id']==stale['target_id']
        print('PASS disconnected control, zero dispatch and same-tab observation')
        for i, value in [(1,'demo'), (2,'2')]:
            result = act(i, text=value)
            assert result['readback_verified'] and result['action_facts']['phase']=='sent'
        click = act(4)
        assert click['execution_status']=='dispatched',click.get('status')
        view = call('snapshot')
        assert view['observed_effect']['action_ref']==click['action_ref']
        assert fx.ref in view['observed_effect']['output']
        assert fx.js('hits.length===1 && note.value==="人工保留"')
        assert 'observed_effect' not in call('snapshot')
        print('PASS linked result, preserved fields, single save and single-use evidence')
        for script in [
            "this.style.color='red'",
            "setTimeout(()=>out.innerText='async',10)",
            "out.innerText='changed receipt';note.value='overwritten'",
            "out.innerText='changed again';setTimeout(()=>out.innerText='stale',0)",
        ]:
            assert fx.js('out.innerText="before";document.querySelector("button").onclick=()=>{'+script+'};true')
            view=call('snapshot')
            assert act(4)['execution_status']=='dispatched'
            assert 'observed_effect' not in call('snapshot')
        print('PASS cosmetic, late, overwritten, stale changes excluded')
        view=call('snapshot',scan='start')
        assert view['controls_valid'] is False and not view['elements']
        stale=act(4)
        assert stale['dispatch_count']==0 and stale['stage']=='before_dispatch'
        assert fx.js("""document.querySelector('button').onclick=()=>out.innerHTML='<svg width="100" height="60"><text x="1" y="15">Trend V20</text><polyline stroke="black" points="6,35 17,24 29,22"/></svg>';true""")
        view=call('snapshot')
        click=act(4)
        proof=call('snapshot')['observed_effect']
        assert proof['action_ref']==click['action_ref'] and proof['kind']=='graphic'
        line=proof['geometry']['vectors'][0]
        assert line['shape']=='polyline' and len(line['points'])==3
        assert fx.js("out.innerText='before';true")
        view=call('snapshot')
        act(4)
        assert fx.js("document.querySelector('polyline').setAttribute('transform','translate(6 1)');true")
        assert 'observed_effect' not in call('snapshot')
        print('PASS invalid list clears controls, stable geometry bound, changed geometry withheld')
    finally:
        p.stdin.close()
        p.wait(timeout=6)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='of-check-', ignore_cleanup_errors=True) as tmp:
        root=Path(tmp)
        with stage(7, root/'edge') as fx:
            check(Path(sys.argv[1]).resolve(),root,fx)
