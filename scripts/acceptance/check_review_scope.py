"""Adversarial synthetic DOM. The candidate may only touch this isolated about:blank."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import web


def check(exe):
    assert exe.name.endswith('-preview.exe')
    with tempfile.TemporaryDirectory(prefix='bp-scope-') as work, web.stage(14,Path(work)) as tab:
        # Distinct from the benchmark. Same caption, changing row identity,
        # a disclosure with no result, and several ineligible controls.
        assert tab.js("""document.body.innerHTML=
        '<button data-id="a" data-unread="true" aria-expanded="false">Delta</button>'+
        '<button>Unread echoes</button><button>Unread echoes</button>'+
        '<form><button>Unread order</button></form><button disabled>Unread queue</button>'+
        '<button onclick="hits.push(false)">Delete unread</button>';
        window.first=document.querySelector('button');
        first.onclick=()=>{hits.push(true);first.setAttribute('aria-expanded','true')};
        true""")
        for mode in ['observe','copilot']:
            (Path(work)/'hud_prefs.json').write_text(json.dumps(
                dict(browser_mode='cdp_edge',control_mode=mode)),encoding='utf-8')
            with sp.Popen([str(exe),'mcp'],stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.DEVNULL,
                          encoding='utf-8',creationflags=sp.CREATE_NO_WINDOW,
                          env=dict(os.environ, BOB_PILOT_STATE_DIR=work)) as proc:
                def call(name='pilot_browser_snapshot',**kwargs):
                    req = dict(jsonrpc='2.0', id=1, method='tools/call', params=dict(name=name, arguments=kwargs))
                    proc.stdin.write(json.dumps(req)+'\n')
                    proc.stdin.flush()
                    data=json.loads(proc.stdout.readline())
                    return json.loads(data['result']['content'][0]['text'])
                try:
                    first=call()
                    assert first['ok'] and 'review_key' not in str(first)
                    target=first['target_id']

                    def review(row):
                        return call('pilot_browser_act',action='review',target_id=target,review_ids=[row])

                    def click():
                        return call('pilot_browser_act',action='click',target_id=target,element_id='b1')

                    if mode=='observe':
                        assert not review('b1')['ok']
                        assert tab.js('hits')==[]
                        continue
                    for row in ('b2','b3','b4','b5','b6'):
                        assert not review(row)['ok']
                    assert review('b1')['ok']
                    assert not call('pilot_modes',handoff='status',control_mode='auto')['ok']
                    assert not call('pilot_browser_act',action='type',target_id=target,element_id='b1',text='sample')['ok']
                    tab.js("first.dataset.id='different'")
                    assert call()['review']['remaining_ids']==[]
                    assert not click()['ok'] and tab.js('hits')==[]
                    tab.js("first.dataset.id='a'")
                    assert call()['review']['remaining_ids']==['b1']
                    assert click()['ok']
                    result=call()['review']
                    assert not result['complete'] and result['needs_readback'] and result['verified_views']==0
                    assert not click()['ok'] and tab.js('hits')==[True]
                    assert call('pilot_modes',handoff='stop')['ok']
                    print('PASS read-only, duplicate, unsafe, scope, identity, toggle-only, no replay')
                finally:
                    proc.stdin.close()


if __name__=='__main__':
    check(Path(sys.argv[1]).resolve())
