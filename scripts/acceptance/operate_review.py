"""Manual Agent operates a synthetic tab through one candidate MCP. No planner, credential or API."""
import json, os, subprocess as sp, sys, tempfile
from pathlib import Path

import variants
import web
from rubric import instruction


def run(exe, case, mode):
    if case not in (14, 15) or mode not in ('alpha', 'beta'):
        raise ValueError('only synthetic read tasks are available')
    variants.MODE = mode
    with tempfile.TemporaryDirectory(prefix='bp-review-') as folder:
        root = Path(folder)
        (root/'hud_prefs.json').write_text(json.dumps(
            dict(control_mode='copilot', browser_mode='cdp_edge')), encoding='utf-8')
        with web.stage(case, root) as app, sp.Popen(
                [exe, 'mcp'], stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.DEVNULL,
                creationflags=sp.CREATE_NO_WINDOW, encoding='utf-8',
                env=dict(os.environ, BOB_PILOT_STATE_DIR=folder)) as client:
            steps = []
            target = app.js('location.href')
            assert target == 'about:blank'
            from urllib.request import urlopen
            with urlopen('http://127.0.0.1:9222/json/list', timeout=2) as f:
                pages = [v for v in json.load(f) if v['type'] == 'page']
            assert len(pages) == 1 and pages[0]['url'] == 'about:blank'
            target = pages[0]['id']
            print('READY', mode, case, instruction(case), flush=True)
            try:
                for num in range(50):
                    line = sys.stdin.readline().strip()
                    if not line or line == 'quit':
                        return
                    op, _, val = line.partition(' ')
                    name = 'pilot_browser_act'
                    args = dict(action=op, target_id=target)
                    if op == 'answer':
                        score = app.score(val, steps)
                        hits = app.js("hits")
                        print('GRADE', score, 'clicks', len(hits), 'unique', len({str(item) for item in hits}), flush=True)
                        return
                    if op == 'snapshot':
                        name, args = 'pilot_browser_snapshot', dict(target_id=target)
                    elif op == 'review':
                        args['review_ids'] = val.split()
                    elif op == 'click':
                        args['element_id'] = val
                    elif op in ('pause', 'resume', 'status', 'stop'):
                        name, args = 'pilot_modes', dict(handoff=op)
                    else:
                        print('INVALID', flush=True)
                        continue
                    request = dict(jsonrpc='2.0', id=num+1, method='tools/call',
                                   params=dict(name=name, arguments=args))
                    client.stdin.write(json.dumps(request)+'\n')
                    client.stdin.flush()
                    result = json.loads(client.stdout.readline())
                    data = json.loads(result['result']['content'][0]['text'])
                    steps.append((name.removeprefix('pilot_').replace('browser_', 'web_bg_'),
                                  'ok' if data.get('ok') else 'failed'))
                    view = {k: data[k] for k in ['ok', 'status', 'reason', 'error', 'handoff',
                            'text_snippet', 'review', 'execution_status', 'observed_effect'] if k in data}
                    if data.get('elements'):
                        view['ids'] = [(e['id'],e.get('text'),e.get('review_candidate',False))
                                       for e in data['elements']]
                    print(json.dumps(view or data, ensure_ascii=False)[:1100], flush=True)
            finally:
                client.stdin.close()


if __name__ == '__main__':
    run(str(Path(sys.argv[1]).resolve()), int(sys.argv[2]), sys.argv[3])
