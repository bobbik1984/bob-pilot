"""Interrupted Office work on isolated preview processes only. No external transport."""
import json
import sys
import time
import tempfile
from pathlib import Path
from contextlib import contextmanager
from concurrent.futures import ThreadPoolExecutor

from office_session import session, clean_excel, args, emit
from office_cases import invoice_fixture, budget_fixture, draft_fixture, word_snapshot
from operate_workflows import check_target
from web import stage


def command():
    line=sys.stdin.readline().strip()
    if not line:
        raise SystemExit('operator disconnected')
    return line


def require(expected):
    if command()!=expected:
        raise SystemExit('expected '+expected)


def mode(call,op,**extra):
    reply=call('modes',handoff=op,**extra)
    if not reply.get('ok'):
        raise RuntimeError((op,reply.get('status')))
    return reply.get('continuity') or reply


def mark(call,n,total):
    ack=mode(call,'mark',done=n,total=total)
    assert ack['agent_progress']==dict(done=n,total=total)


@contextmanager
def client(a,root,recover=False):
    with session(a,root) as (call,p):
        if recover:
            # Only a single, newly-created test state root. No id from the lost client.
            saved,=mode(call,'pending')['pending']
            state=mode(call,'recover',continuation_id=saved['continuation_id'])
            assert state['recovered'] and not state['write_permission_restored']
            emit(recovered=True,progress=state['agent_progress'],ranges=len(state['recheck_ranges']),
                 uncertain=state['uncertain'],web=state['recheck_page'])
        else:
            state=mode(call,'track')
        yield call,p,state


def crash(p,a,root):
    # Never look up another process by PID/name. Only the child of this test
    # with its own stdin and temporary state can be terminated.
    assert p.poll() is None and p.stdin and p.args==[str(a.candidate.resolve()),'mcp']
    assert a.candidate.resolve().name.endswith('-preview.exe')
    assert root.name.startswith('bp-resume-') and root.parent==Path(tempfile.gettempdir())
    assert (root/'state'/'continuations-v1').is_dir()
    p.kill()
    assert p.wait(timeout=6)!=0


def finish(call):
    assert mode(call,'finish')['closed']
    assert not mode(call,'pending')['pending']


def read(call,target,area,wrong=False,uncertain=False):
    res=call('sheet_read_tsv',hwnd=target(),range=area)
    if wrong:
        emit(wrong_sheet=res.get('status'))
        assert res['status']=='target_changed' and not res.get('text')
        return
    if not res.get('ok'):
        raise RuntimeError(('sheet',res.get('status')))
    assert res['channel']=='excel_native' and res['readback_verified'] and not res['clipboard_changed']
    assert res['range_proof']['samples']==2 and res['continuity']['uncertain'] is uncertain
    return [row.split('\t') for row in res['text'].splitlines()]


def invoice(a,root):
    with clean_excel() as (app,book,target):
        key,price,rows,work,archive=invoice_fixture(book,root)
        emit(task='合同去重、扣减和留存后应付。terms | read | suspend | check | return | read | answer 合同 重复单号 净分 留存分 应付分')
        require('terms')
        with session(a,root) as (call,_):
            word_snapshot(call,root,key)
        with client(a,root) as (call,p,state):
            require('read')
            emit(before=read(call,target,'A1:F4'))
            mark(call,1,3)
            require('suspend')
            suspended=mode(call,'suspend')
            assert suspended['recheck_ranges'][0]['range']=='A1:F4'
            work.Range('E3').Value2=price
            app.Calculate()
            archive.Activate()
            time.sleep(2)
            require('check')
            read(call,target,'A1:F4',wrong=True)
            require('return')
            work.Activate()
            require('read')
            for item in mode(call,'status')['recheck_ranges']:
                read(call,target,item['range'])
            after=mode(call,'status')
            assert after['changed_ranges']==1 and not after['recheck_ranges']
            emit(changed_ranges=after['changed_ranges'],review_only=after['review_only'],
                 after=read(call,target,'A1:F8'))
            net=(1800+2*price-70+700)*100
            require(f'answer {key} Q31 {net} {net//20} {net-net//20}')
            rows[1]=(key,'Q32','签收',2,price)
            assert work.Range('A2:E8').Value2==tuple(rows) and archive.Range('A1').Value2=='Archive'
            assert all(work.Range('F'+str(i)).Formula==f'=D{i}*E{i}' for i in range(2,9))
            assert p.poll() is None
            finish(call)
            emit(invoice=True,source_intact=True)


def budget(a,root):
    emit(task='70 项费用超支，按金额降序。read | restart | recover | answer 项目... 合计')
    with clean_excel() as (app,book,target), client(a,root) as (call,p,_):
        sheet,rows=budget_fixture(book,root)
        require('read')
        for name in ('A1:D64','A65:D71'):
            read(call,target,name)
        mark(call,2,3)
        old_hwnd=target()
        old_pid=p.pid
        require('restart')
        # One change outside the 256-cell pause window, one near the end.
        rows[2][2]=1150
        rows[65][2]=rows[65][1]-2
        sheet.Range('C4').Value2=rows[2][2]
        sheet.Range('C67').Value2=rows[65][2]
        app.Calculate()
        book.Save()
    # A new Office instance, new process, same workbook reopened read-only.
    require('recover')
    with clean_excel(root/'Expenses.xlsx') as (app,book,target),client(a,root,True) as (call,p,state):
        assert p.pid!=old_pid and state['agent_progress']==dict(done=2,total=3)
        assert len(state['recheck_ranges'])==2
        projects=[]
        for item in state['recheck_ranges']:
            projects.extend(read(call,target,item['range']))
        status=mode(call,'status')
        assert not status['recheck_ranges'] and status['changed_ranges']==2
        projects=projects[1:]
        assert len(set(row[0] for row in projects))==70 and len(projects)==70
        assert all(max(0,int(v)-int(b))==int(over) for _,b,v,over in projects)
        emit(window_changed=old_hwnd!=target(),changed_ranges=status['changed_ranges'],
             over_budget=[[k,v] for k,_,_,v in projects if int(v)>0])
        costs=sorted(((v-b,k) for k,b,v in rows if v>b), reverse=True)
        require('answer '+' '.join([k for _,k in costs]+[str(sum(n for n,_ in costs))]))
        ws=book.Worksheets(1)
        assert ws.Range('A2:C71').Value2==tuple(map(tuple,rows))
        assert all(ws.Range('D'+str(i)).Formula==f'=MAX(0,C{i}-B{i})' for i in range(2,72))
        finish(call)
        emit(budget=True,source_intact=True)

def view(call,tab):
    assert check_target()==tab
    r=call('browser_snapshot',target_id=tab)
    if not r.get('ok'):
        raise RuntimeError(('snapshot',r.get('status')))
    emit(page=r['text_snippet'],controls=[[e['id'],e['text']] for e in r['elements']],
         protected=r['continuity']['protected_fields'])
    return r


def act(call,tab,line,expected=None):
    assert check_target()==tab
    op,button,*v=line.split()
    assert op in ('type','click') and button.startswith('b')
    kw=dict(action=op,target_id=tab,element_id=button)
    if op=='type':
        arg,=v
        assert len(arg)<60 and arg.isascii()
        kw.update(text=arg,press_enter=False)
    r=call('browser_act',**kw)
    emit(action=op,status=r.get('status'),receipt=r.get('execution_status'))
    if expected:
        assert not r['ok'] and r['status']==expected and r['execution_status']=='not_executed'
    else:
        assert r['ok']
        if op=='type':
            assert r['readback_verified']


def suspend_save(web,p,a,root,call,tab,line):
    # The fixture pauses only its own renderer immediately after storing the draft.
    web.ws.send(json.dumps(dict(id=82,method='Debugger.enable')))
    while json.loads(web.ws.recv()).get('id')!=82:
        pass
    assert web.js("window.previous=document.getElementById('save').onclick;"
                  "document.getElementById('save').onclick=()=>{window.previous();debugger;};true")
    assert not web.js("records.length")
    with ThreadPoolExecutor(max_workers=1) as pool:
        fut=pool.submit(act,call,tab,line)
        try:
            while json.loads(web.ws.recv()).get('method')!='Debugger.paused':
                pass
            assert not fut.done()
            crash(p,a,root)
        finally:
            web.ws.send(json.dumps(dict(id=83,method='Debugger.resume')))
        try:
            fut.result()
        except (json.JSONDecodeError,BrokenPipeError,EOFError):
            pass
        else:
            raise RuntimeError('did not lose acknowledgment')
    assert web.js('records.length')==1
    emit(saved_before_receipt_loss=True)


def draft(a,root):
    emit(task='Excel 欠款草稿。read | type ID 单号 | click ID | crash | recover | 反测重登和覆盖 | type ID 合计 | click ID | recover | 反测重复保存 | finish')
    with clean_excel() as (_,book,target),stage(0,root/'browser') as web:
        sheet,ledger,html,js=draft_fixture(book,root)
        tab=check_target()
        assert web.js('document.body.innerHTML='+json.dumps(html)+';'+js)
        with client(a,root) as (call,p,_):
            require('read')
            emit(source=read(call,target,'A1:G7'))
            view(call,tab)
            act(call,tab,command())
            act(call,tab,command())
            view(call,tab)
            assert web.js('events.join()')=='start'
            mark(call,1,3)
            require('crash')
            crash(p,a,root)
        assert web.js("document.querySelector('#remark').value='HUMAN-NOTE';true")
        require('recover')
        with client(a,root,True) as (call,p,record):
            assert not record['uncertain']
            for item in record['recheck_ranges']:
                emit(rechecked=read(call,target,item['range']))
            view(call,tab)
            assert mode(call,'status')['protected_fields']==1
            act(call,tab,command(),'replay_blocked')
            act(call,tab,command(),'HUMAN_EDITED')
            act(call,tab,command())
            mark(call,2,3)
            suspend_save(web,p,a,root,call,tab,command())
        require('recover')
        with client(a,root,True) as (call,p,record):
            assert record['uncertain'] and record['review_only']
            for item in record['recheck_ranges']:
                read(call,target,item['range'],uncertain=True)
            view(call,tab)
            act(call,tab,command(),'continuation_review_only')
            require('finish')
            events,records=web.js('[events,records]')
            due=sorted(((amt-paid-rebate,k) for k,age,amt,paid,rebate,status in ledger
                     if age>30 and status=='正常' and amt>paid+rebate),reverse=True)
            wanted=[','.join(k for _,k in due),str(sum(x for x,_ in due)),'HUMAN-NOTE']
            assert events==['start','save'] and records==[wanted]
            assert sheet.Range('A2:F7').Value2==ledger
            finish(call)
            emit(draft=True,events=events,exact=True,human_protected=True)


def batches(a,root):
    """Interrupt a real workbook after 31/91 batches. Discard accumulated values."""
    with clean_excel() as (app,book,target):
        sheet=book.Worksheets(1)
        sheet.Name='Orders'
        rows=[(f'R{1000+i}',100+i*7,i%13) for i in range(364)]
        sheet.Range('A2:C365').Value2=tuple(rows)
        sheet.Range('D2:D365').FormulaR1C1='=RC[-2]-RC[-1]'
        sheet.Columns('A:D').ColumnWidth=17
        book.SaveAs(str(root/'Orders.xlsx'),FileFormat=51,AddToMru=False)
        def area(n):
            return f'A{n*4+2}:D{n*4+5}'
        start=time.monotonic()
        with client(a,root) as (call,p,_):
            for n in range(31):
                assert len(read(call,target,area(n)))==4
            mark(call,31,91)
            crash(p,a,root)
        sheet.Range('B2').Value2=113
        app.Calculate()
        with client(a,root,True) as (call,p,state):
            assert len(state['recheck_ranges'])==31
            ledger=[]
            for block in state['recheck_ranges']:
                ledger.extend(read(call,target,block['range']))
            now=mode(call,'status')
            assert now['changed_ranges']==1 and not now['recheck_ranges']
            for n in range(state['agent_progress']['done'],state['agent_progress']['total']):
                ledger.extend(read(call,target,area(n)))
            ids=[x[0] for x in ledger]
            assert ids==[row[0] for row in rows]
            assert all(int(x)-int(y)==int(z) for _,x,y,z in ledger)
            totals=[sum(int(row[c]) for row in ledger) for c in (1,2,3)]
            assert totals==[app.WorksheetFunction.Sum(sheet.Range(f'{k}2:{k}365')) for k in 'BCD']
            finish(call)
            emit(orders=len(ids),totals=totals,rechecked_batches=31,remaining_batches=60,
                 elapsed=round(time.monotonic()-start,2),changed_ranges=now['changed_ranges'])


if __name__=='__main__':
    cfg=args(cases=True,reconnect=True)
    case=budget if cfg.budget else draft if cfg.draft else batches if cfg.orders else invoice
    with tempfile.TemporaryDirectory(prefix='bp-resume-',ignore_cleanup_errors=True) as tmp:
        case(cfg,Path(tmp))
