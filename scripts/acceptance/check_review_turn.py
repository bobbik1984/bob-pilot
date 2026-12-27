"""Exercise the test-only transport and consent decisions on a disposable local tab."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
from urllib.request import urlopen

import variants
import web


def check():
    variants.MODE = 'alpha'
    with tempfile.TemporaryDirectory(prefix='bp-turn-') as tmp, web.stage(14, Path(tmp)) as app:
        with urlopen('http://127.0.0.1:9222/json/list', timeout=3) as f:
            tabs = [v for v in json.load(f) if v['type'] == 'page']
        assert len(tabs) == 1 and tabs[0]['url'] == 'about:blank'
        # One disclosure changes both aria-expanded and the body. The toggle
        # alone must not consume the click observer or certify the new body.
        assert app.js("""const row=document.querySelectorAll('button')[1];
            row.setAttribute('aria-expanded','false');
            row.addEventListener('click',()=>row.setAttribute('aria-expanded','true')); true""")
        subprocess.run(['cargo', 'test', '--offline', '--manifest-path', 'rust/Cargo.toml',
                        'rc5_web_review_turn', '--', '--ignored', '--nocapture'],
                       check=True, env=dict(os.environ, BOB_TEST_TAB_ID=tabs[0]['id']))
        assert app.js("document.querySelectorAll('button')[1].getAttribute('aria-expanded')") == 'true'
        assert app.js('hits') == ['会务组 1条未读', '出库组 2条未读']


if __name__ == '__main__':
    check()
