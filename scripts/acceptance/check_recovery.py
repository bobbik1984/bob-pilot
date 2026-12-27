"""Loopback model + isolated tab. Exercise the real standalone recovery path."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from http.server import BaseHTTPRequestHandler, HTTPServer
from threading import Thread

from web import stage


def verify(exe, root, page, switch):
    seen = []

    class Script(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            data = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
            item = data['messages'][-1]
            proof = json.loads(item['content']) if item['role'] == 'tool' else {}
            seen.append(proof)
            step = len(seen)
            if step == 2:
                # Invalidate the exact observed control before BobPilot receives the plan.
                page.js('const old=document.querySelector("button");old.replaceWith(old.cloneNode(true));true')
            if step == 3 and switch:
                page.js("location.hash='unrelated';true")
            msg = dict(role='assistant')
            if step <= 4:
                name = 'web_bg_snapshot' if step % 2 else 'web_bg_click'
                args = {} if step % 2 else dict(element_id='b1', target_id=proof.get('target_id', 'invalid'))
                msg['tool_calls'] = [dict(id='c'+str(step), type='function',
                                          function=dict(name=name, arguments=json.dumps(args)))]
            else:
                msg['content'] = '[[INCOMPLETE]]'
            content = json.dumps(dict(choices=[dict(message=msg)])).encode('utf-8')
            self.send_response(200)
            self.send_header('Content-Type', 'application/json')
            self.send_header('Content-Length', str(len(content)))
            self.end_headers()
            self.wfile.write(content)

    with HTTPServer(('127.0.0.1', 0), Script) as server:
        state = root / 'fixture'
        state.mkdir()
        for key, config in [('hud_prefs', dict(control_mode='copilot', browser_mode='cdp_edge')),
                            ('brain_config', dict(provider='fixture', model='fixture', api_key='fixture',
                                                  base_url=f'http://127.0.0.1:{server.server_port}/v1'))]:
            (state / (key + '.json')).write_text(json.dumps(config), encoding='utf-8')
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            p = subprocess.run([exe, 'ask', 'CDP only. Inspect the current page, select the available detail.'],
                               capture_output=True, encoding='utf-8', timeout=35,
                               env=dict(os.environ, BOB_PILOT_STATE_DIR=str(state)),
                               creationflags=subprocess.CREATE_NO_WINDOW)
        finally:
            server.shutdown()
            thread.join(2)
    status = json.loads(p.stdout).get('status')
    assert len(seen) >= 3, (status, len(seen))
    assert seen[2].get('dispatch_count') == 0 and seen[2].get('stage') == 'before_dispatch', status
    hits = page.js('hits.length')
    if switch:
        assert hits == 0, status
        assert len(seen) < 4 or seen[3].get('ok') is False
    else:
        assert seen[3].get('observation_id') and seen[1]['observation_id'] != seen[3]['observation_id']
        assert seen[3]['target_id'] == seen[1]['target_id']
        assert hits == 1, status
    print('PASS', 'changed URL blocked' if switch else 'fresh binding, one dispatch')


if __name__ == '__main__':
    exe = Path(sys.argv[1]).resolve(strict=True)
    assert exe.stem.endswith('-preview')
    for switch in [False, True]:
        with tempfile.TemporaryDirectory(prefix='of-recovery-', ignore_cleanup_errors=True) as tmp:
            root = Path(tmp)
            with stage(5, root) as page:
                verify(exe, root, page, switch)
