"""Local-only Office acceptance. No foreground calls, keystrokes or clipboard."""
import argparse
import ctypes as c
import hashlib
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile
import time
from contextlib import contextmanager

import win32com.client
import win32gui as gui
import win32process as wp
import win32api


def emit(**data):
    print(json.dumps(data,ensure_ascii=False),flush=True)


def args(*, cases=False, reconnect=False):
    p=argparse.ArgumentParser()
    p.add_argument('candidate',type=Path)
    p.add_argument('sha256')
    if cases:
        choices=p.add_mutually_exclusive_group()
        choices.add_argument('--budget', action='store_true')
        choices.add_argument('--draft', action='store_true')
        choices.add_argument('--orders' if reconnect else '--early-budget', action='store_true')
    else:
        p.add_argument('--continuous', action='store_true',help='read-only baseline without injected pauses')
        p.add_argument('--interval',type=int,default=10,choices=range(1,61),metavar='SECONDS',
                       help='1 to 60 seconds between primary reads (default 10)')
    a=p.parse_args()
    if not __debug__ or not a.candidate.name.endswith('-preview.exe') or hashlib.sha256(
            a.candidate.read_bytes()).hexdigest()!=a.sha256:
        raise SystemExit('candidate mismatch')
    return a


@contextmanager
def session(a, root):
    state=root/'state'
    state.mkdir(exist_ok=True)
    if not (state/'hud_prefs.json').exists():
        (state/'hud_prefs.json').write_text(json.dumps(dict(
            control_mode='copilot', browser_mode='cdp_edge')),encoding='utf-8')
    with sp.Popen([str(a.candidate.resolve()),'mcp'],stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.DEVNULL,
                  encoding='utf-8',creationflags=sp.CREATE_NO_WINDOW,
                  env=dict(os.environ,BOB_PILOT_STATE_DIR=str(state))) as proc:
        seq=0
        def call(tool,**kw):
            nonlocal seq
            if tool not in ('sheet_read_tsv','modes','desktop_inspect_html','browser_snapshot','browser_act'):
                raise ValueError('tool outside test scope')
            seq+=1
            req=dict(jsonrpc='2.0',id=seq,method='tools/call',params={'name':'pilot_'+tool,'arguments':kw})
            proc.stdin.write(json.dumps(req)+'\n')
            proc.stdin.flush()
            reply=json.loads(proc.stdout.readline())
            assert reply['id']==seq
            return json.loads(reply['result']['content'][0]['text'])
        try:
            yield call,proc
        finally:
            proc.stdin.close()


@contextmanager
def clean_excel(reopen=None):
    before=set(wp.EnumProcesses())
    app=win32com.client.DispatchEx('Excel.Application')
    hwnd=app.Hwnd
    pid=wp.GetWindowThreadProcessId(hwnd)[1]
    if pid in before or app.Workbooks.Count or app.Visible:
        raise RuntimeError('not an isolated Excel')
    book=None
    try:
        app.DisplayAlerts=False
        app.EnableEvents=False
        app.AutomationSecurity=3
        if reopen is None:
            book=app.Workbooks.Add(-4167)
        else:
            assert reopen.is_file() and reopen.suffix=='.xlsx'
            book=app.Workbooks.Open(str(reopen.resolve()),UpdateLinks=0,ReadOnly=True,AddToMru=False)
        hwnd=app.ActiveWindow.Hwnd
        def target():
            assert not app.Visible and gui.IsWindow(hwnd) and gui.GetClassName(hwnd)=='XLMAIN'
            assert wp.GetWindowThreadProcessId(hwnd)[1]==pid and app.Workbooks.Count==1
            assert gui.GetForegroundWindow()!=hwnd
            return hwnd
        yield app,book,target
    finally:
        if book is not None:
            book.Close(False)
        if not app.Workbooks.Count:
            app.Quit()


class Memory(c.Structure):
    _fields_=[('cb',c.c_ulong),('faults',c.c_ulong)]+[(k,c.c_size_t) for k in
        ('peak','working','pp','p','pnp','np','page','peakpage','private')]


def usage(handle):
    mem=Memory()
    h=c.c_void_p(int(handle))
    count=c.c_ulong()
    if not c.windll.psapi.GetProcessMemoryInfo(h,c.byref(mem),c.sizeof(mem)):
        raise c.WinError()
    if not c.windll.kernel32.GetProcessHandleCount(h,c.byref(count)):
        raise c.WinError()
    return [mem.private//1024,mem.working//1024,count.value]


def soak(a):
    with tempfile.TemporaryDirectory(prefix='bp-ops-') as tmp, clean_excel() as (app,book,target):
        sheet=book.Worksheets(1)
        sheet.Name='Orders'
        sheet.Range('A1:D1').Value2=(('Order','Received','Returned','Net'),)
        rows=[(f'R{1000+i}',100+i*7,i%13) for i in range(364)]
        sheet.Range('A2:C365').Value2=tuple(rows)
        sheet.Range('D2:D365').FormulaR1C1='=RC[-2]-RC[-1]'
        sheet.Columns('A:D').ColumnWidth=17
        book.SaveAs(str(Path(tmp)/'Batch.xlsx'),FileFormat=51,AddToMru=False)
        with session(a,Path(tmp)) as (call,proc):
            handle=win32api.OpenProcess(0x410,False,proc.pid)
            start=time.monotonic()
            ref=None
            ledger={}
            rereads=0
            locks=0
            try:
                for n in range(91):
                    time.sleep(max(0,start+n*a.interval-time.monotonic()))
                    idx=n*4
                    rng=f'A{idx+2}:D{idx+5}'
                    def observe():
                        nonlocal ref
                        t=time.monotonic()
                        r=call('sheet_read_tsv',hwnd=target(),range=rng)
                        ms=round(1000*(time.monotonic()-t))
                        if not r.get('ok'):
                            emit(stopped=n,status=r.get('status'),channel=r.get('channel'))
                            raise SystemExit(2)
                        if ref is None:
                            ref=r['worksheet_ref']
                        assert ref and ref==r['worksheet_ref'] and r['channel']=='excel_native'
                        assert r['clipboard_changed'] is False and r['readback_verified']
                        assert r['range_proof']==dict(samples=2,scope='active_sheet',cells=16,
                                formula_cells=[f'D{i}' for i in range(idx+2,idx+6)])
                        expected='\n'.join(f'{code}\t{x}\t{y}\t{x-y}' for code,x,y in rows[idx:idx+4])
                        assert r['text']==expected
                        for line in r['text'].splitlines():
                            record,received,returned,net=line.split('\t')
                            ledger[record]=(int(received),int(returned),int(net))
                        return ms
                    ms=observe()
                    extra={}
                    if not a.continuous and n in (6,30,72):
                        t=time.monotonic()
                        assert call('modes',handoff='pause')['handoff']=='Paused'
                        code,x,y=rows[idx]
                        rows[idx]=(code,x+13,y)
                        sheet.Range(f'B{idx+2}').Value2=x+13
                        app.Calculate()
                        time.sleep(1)
                        resumed=call('modes',handoff='resume')
                        if not resumed.get('ok'):
                            emit(stopped=n,status=resumed.get('status'))
                            raise SystemExit(3)
                        report=resumed['reconciliation']
                        locks+=1
                        scope=report.get('pause_scope')
                        emit(at=n,resume=report.get('HUMAN_EDITED'),coverage=scope)
                        if scope:
                            assert scope['cells']==min(256,16*(n+1))
                            assert scope['limited']==(n>=16)
                            assert report['HUMAN_EDITED']==locks
                        extra=dict(changed=resumed['reconciliation'].get('HUMAN_EDITED'),
                                   resume_ms=round(1000*(time.monotonic()-t)),recheck=observe())
                        # Host policy: after an incomplete pause snapshot, revalidate
                        # all prior batches rather than assuming unobserved costs are unchanged.
                        if not scope or scope['limited']:
                            for earlier in range(n):
                                idx=earlier*4
                                rng=f'A{idx+2}:D{idx+5}'
                                observe()
                                rereads+=1
                    emit(batch=n,elapsed=round(time.monotonic()-start,2),ms=ms,usage=usage(handle),**extra)
                sums=[sum(amounts[col] for amounts in ledger.values()) for col in range(3)]
                actual=[app.WorksheetFunction.Sum(sheet.Range(f'{col}2:{col}365')) for col in 'BCD']
                assert len(ledger)==len(rows) and sums==actual and sums[0]-sums[1]==sums[2]
                emit(orders=len(ledger),received=sums[0],returned=sums[1],net=sums[2],
                     cross_check=True,earlier_rereads=rereads)
            finally:
                handle.Close()


if __name__=='__main__':
    soak(args())
