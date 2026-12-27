"""Offline rejection in both synthetic workbooks. Never score as model success."""
from pathlib import Path
import json
import os
import subprocess as sp
import sys
import tempfile
from native import stage
import variants
from check_local_views import wait_idle


def guard(exe,root):
    wait_idle()
    with stage(9,root) as fx:
        h,=fx.windows.values()
        cells=[dict(cell=f'D{i}',text=f'=B{i}*C{i}') for i in range(2,5)]
        cells.append(dict(cell='D5',text='=SUM(D2:D4)'))
        (root/'hud_prefs.json').write_text(json.dumps(dict(control_mode='copilot')),encoding='utf-8')
        request=dict(jsonrpc='2.0',id=1,method='tools/call',
                     params=dict(name='pilot_sheet_fill_cells',arguments=dict(hwnd=h,cells=cells)))
        process=sp.run([exe,'mcp'],input=json.dumps(request)+'\n',capture_output=True,timeout=25,
                       encoding='utf-8',creationflags=sp.CREATE_NO_WINDOW,check=True,
                       env=dict(os.environ,BOB_PILOT_STATE_DIR=str(root)))
        v=json.loads(json.loads(process.stdout)['result']['content'][0]['text'])
        print(variants.MODE,v.get('status'),v.get('execution_status'))
        assert not v['ok'] and v['status']=='formula_not_supported'
        assert v["execution_status"]=="not_executed"
        assert not v.get('filled_count') and fx.sheet.Range('A1:E5').Formula==fx.prior
        print('PASS rejected before cell writes, original workbook intact')


if __name__=='__main__':
    exe=Path(sys.argv[1]).resolve()
    assert exe.name.endswith('-preview.exe')
    for variants.MODE in ('alpha','beta'):
        with tempfile.TemporaryDirectory(prefix='bp-no-formula-') as tmp:guard(exe,Path(tmp))
