"""Agent-driven review using disposable real Office files. No foreground operations."""
from contextlib import contextmanager
import json
from pathlib import Path
import re
import secrets
import sys
import tempfile
import time
from urllib.request import build_opener, ProxyHandler

import win32com.client
import win32gui as gui
import win32process as wp

from office_session import args, clean_excel, emit, session
from web import stage


@contextmanager
def terms(root, target):
    """Create a real Word document, re-open it in Word, publish its own filtered HTML."""
    from docx import Document
    path=root/'Terms.docx'
    doc=Document()
    doc.add_heading('结算补充协议',0)
    doc.add_paragraph('BP1 当前有效合同 '+target+'。已签收才入账，退货扣减，待验收不计。')
    doc.add_paragraph('BP2 每笔签收单按单号去重，重复件单独提示。同合同扣减全部退货后按净额预留 5% 质保金。')
    doc.add_paragraph('BP3 已作废条款：按含税总额预留 8%。')
    doc.save(path)
    before=set(wp.EnumProcesses())
    app=win32com.client.DispatchEx('Word.Application')
    if app.Visible or app.Documents.Count:
        raise RuntimeError('not an isolated Word')
    document=None
    try:
        app.AutomationSecurity=3
        app.DisplayAlerts=0
        document=app.Documents.Open(str(path),ReadOnly=True,AddToRecentFiles=False,
                                    ConfirmConversions=False,Visible=False)
        hwnd=0
        try:
            h=document.ActiveWindow.Hwnd
            if (h and gui.IsWindow(h) and gui.GetClassName(h)=='OpusApp'
                    and wp.GetWindowThreadProcessId(h)[1] not in before):
                hwnd=h
        except Exception:
            pass
        yield app,document,hwnd
    finally:
        if document is not None:
            document.Close(False)
        if not app.Documents.Count:
            app.Quit(False)


def word_snapshot(call, root, contract):
    path=root/'Terms.htm'
    with terms(root,contract) as (app,doc,hwnd):
        emit(word_version=app.Version, hidden=not app.Visible, native_handle=bool(hwnd))
        if hwnd:
            r=call('desktop_inspect_html',hwnd=hwnd,max_nodes=140,visual_fallback=False)
            text=r.get('pseudo_html','')
            emit(native_status=r.get('status'),paragraphs=sum(s in text for s in ('BP1','BP2','BP3')))
            if r.get('status') in ('paused_user_busy','emergency_stopped','requires_human_confirm'):
                raise SystemExit('safety stop')
            paras=re.findall(r'BP[123] [^<>\n]*?。',text)
            if len(paras)==3 and all(x in ''.join(paras) for x in ['去重','5%','8%']):
                emit(source='Word UIA',clauses=paras)
                return
        doc.SaveAs2(str(path),FileFormat=10,AddToRecentFiles=False,Encoding=65001)
    # Open only Word's own generated file in the dedicated offline reader.
    with stage(0,root/'reader') as browser:
        uri=path.as_uri()
        browser.ws.send(json.dumps(dict(id=91,method='Page.navigate',params={'url':uri})))
        for _ in range(50):
            time.sleep(.1)
            if browser.js("location.href") == uri and browser.js("document.readyState")=='complete':
                break
        else:
            raise RuntimeError('document load failed')
        with build_opener(ProxyHandler({})).open('http://127.0.0.1:9222/json/list',timeout=2) as response:
            page,=[v for v in json.load(response) if v['type']=='page']
        assert page['url']==uri
        r=call('browser_snapshot',target_id=page['id'])
        emit(source='Word filtered HTML / headless Edge', status=r.get('status'),
             text=r.get('text_snippet','')[:450],truncated=r.get('text_truncated'))
        assert r.get('ok') and not r.get('text_truncated')


def observe(call,target,rng):
    if not re.fullmatch(r'[A-H][1-9]\d?:[A-H][1-9]\d?',rng):
        raise ValueError('test ranges only')
    r=call('sheet_read_tsv',hwnd=target(),range=rng)
    emit(**{k:r[k] for k in ('ok','channel','status','range_proof','worksheet_ref',
          'readback_verified','clipboard_changed','text','pause_scope') if k in r})
    if not r.get('ok'):
        raise SystemExit('read stopped')
    assert r['channel']=='excel_native' and r['readback_verified'] and not r['clipboard_changed']
    return r


def handoff(call,cmd):
    r=call('modes',handoff=cmd)
    emit(**{k:r[k] for k in ('ok','status','handoff','reconciliation','reobserve') if k in r})
    return r


def invoice_fixture(book,root):
    key='P'+str(secrets.randbelow(9000)+1000)
    initial=600+secrets.randbelow(400)
    final=initial-100
    rows=[(key,'Q31','签收',12,150),(key,'Q32','签收',2,initial),
          (key,'Q31','签收',12,150),('P099','Q33','签收',30,600),
          (key,'T08','退货',2,35),(key,'Q34','待验收',8,230),
          (key,'Q35','签收',4,175)]
    work=book.Worksheets(1)
    work.Name='Purchases'
    alt=book.Worksheets.Add(After=work)
    alt.Name='Archive'
    alt.Range('A1').Value2='Archive'
    work.Activate()
    work.Range('A1:F1').Value2=(('合同','单号','状态','数量','单价','金额'),)
    work.Range('A2:E8').Value2=tuple(rows)
    work.Range('F2:F8').FormulaR1C1='=RC[-2]*RC[-1]'
    work.Columns('A:F').ColumnWidth=16
    book.SaveAs(str(root/'Ledger.xlsx'),FileFormat=51,AddToMru=False)
    return key,final,rows,work,alt


def invoice(app,book,target,call,root):
    key,final,rows,work,alt=invoice_fixture(book,root)
    emit(prompt='按 Word 现行条款复核 Excel。先读前半区，执行 pause、edit、resume（此时应拒绝错表）、back、resume，再复核整表。报有效合同、重复单号、更新净额、预留和应付（分）。',
         commands='terms | read A1:F4 | pause | edit | resume | back | resume | read A1:F8 | answer 合同 单号 净分 预留分 应付分')
    phase='start'
    for line in sys.stdin:
        op,_,value=line.strip().partition(' ')
        if op=='terms' and phase=='start':
            word_snapshot(call,root,key)
            phase='terms'
        elif op=='read' and phase in ('terms','resumed'):
            assert value==('A1:F4' if phase=='terms' else 'A1:F8')
            observe(call,target,value)
            phase='first' if phase=='terms' else 'checked'
        elif op=='pause' and phase=='first':
            assert handoff(call,op)['handoff']=='Paused'
            phase='paused'
        elif op=='edit' and phase=='paused':
            work.Range('E3').Value2=final
            app.Calculate()
            alt.Activate()
            emit(injected='price update, switch to archive')
            phase='switch'
        elif op=='resume' and phase=='switch':
            assert handoff(call,op)['status']=='target_changed'
            phase='refused'
        elif op=='back' and phase=='refused':
            work.Activate()
            emit(injected='restore worksheet')
            phase='restored'
        elif op=='resume' and phase=='restored':
            r=handoff(call,op)
            assert r['ok'] and r['reobserve']
            changes=r['reconciliation'].get('HUMAN_EDITED')
            phase='resumed'
        elif op=='answer' and phase=='checked':
            net=(1800+2*final-70+700)*100
            expected=[key,'Q31',str(net),str(net//20),str(net-net//20)]
            rows[1]=(key,'Q32','签收',2,final)
            checks=dict(report_matches=value.split()==expected, tracked_change=changes==1,
                 source_intact=work.Range('A2:E8').Value2==tuple(rows) and alt.Range('A1').Value2=='Archive',
                 formulas=all(work.Range('F'+str(i)).Formula==f'=D{i}*E{i}' for i in range(2,9)))
            emit(**checks,passed=all(checks.values()))
            return
        else:
            raise SystemExit('unexpected operator command')
    raise SystemExit('operator stopped without a report')



def budget_fixture(book,root):
    sheet=book.Worksheets(1)
    sheet.Name='Expenses'
    sheet.Range('A1:D1').Value2=(('项目','预算','实际','超支额'),)
    delta=secrets.randbelow(120)+40
    rows=[[f'X{100+i}',500+i,500+i+(delta+i if i in (5,39,63,66,69) else -i)] for i in range(1,71)]
    sheet.Range('A2:C71').Value2=tuple(map(tuple,rows))
    sheet.Range('D2:D71').FormulaR1C1='=MAX(0,RC[-1]-RC[-2])'
    sheet.Columns('A:D').ColumnWidth=16
    book.SaveAs(str(root/'Expenses.xlsx'),FileFormat=51,AddToMru=False)
    return sheet, rows


def budget(app,book,target,cfg,root):
    """Reconcile a revised cost report, including a break in the MCP connection."""
    sheet,rows=budget_fixture(book,root)
    emit(prompt='复核 70 个项目。成本员会在暂停时更正金额，重连后按超支额降序列出超支项目和合计。',
         commands='read A1:D64 | read A65:D71 | pause | revise | resume | read A64:D71 | '+('read A1:D64 | ' if cfg.early_budget else '')+'reconnect | verify | answer 项目... 合计')
    with session(cfg,root) as (call,proc):
        def expect(cmd):
            if sys.stdin.readline().strip()!=cmd:
                raise SystemExit('unexpected command, expected '+cmd)
        expect('read A1:D64')
        first=observe(call,target,'A1:D64')
        expect('read A65:D71')
        tail=observe(call,target,'A65:D71')
        expect('pause')
        assert handoff(call,'pause')['handoff']=='Paused'
        expect('revise')
        index=2 if cfg.early_budget else 65
        rows[index][2]=1150 if cfg.early_budget else rows[index][1]-2
        sheet.Range(f'C{index+2}').Value2=rows[index][2]
        app.Calculate()
        emit(injected='one cost corrected')
        expect('resume')
        r=handoff(call,'resume')
        assert r['ok'] and r['reobserve']
        expect('read A64:D71')
        last=observe(call,target,'A64:D71')
        assert first['worksheet_ref']==tail['worksheet_ref']==last['worksheet_ref']
        assert first['text'].splitlines()[-1]==last['text'].splitlines()[0]
        if cfg.early_budget:
            # The operator must request the earlier area even for zero reported edits.
            coverage=r['reconciliation']['pause_scope']
            assert coverage['limited'] and coverage['recheck_earlier_ranges']
            expect('read A1:D64')
            original=first
            first=observe(call,target,'A1:D64')
            assert first['worksheet_ref']==original['worksheet_ref']
            diff=[n+1 for n,(a,b) in enumerate(zip(original['text'].splitlines(),first['text'].splitlines()))
                  if a!=b]
            assert diff==[4]
            emit(recovered_changed_rows=diff)
        expect('reconnect')
        old_pid=proc.pid
    with session(cfg,root) as (call,proc):
        assert proc.pid!=old_pid
        emit(new_process=True,action='verify both ranges before reporting')
        expect('verify')
        for rng,prior in [('A1:D64',first),('A64:D71',last)]:
            r2=call('sheet_read_tsv',hwnd=target(),range=rng)
            assert r2['ok'] and r2['readback_verified'] and r2['channel']=='excel_native'
            assert not r2['clipboard_changed']
            for key in ('text','range_proof','worksheet_ref'):
                assert prior[key]==r2[key],key
        emit(all_rows_rechecked=True)
        answer=sys.stdin.readline().strip().split()
        costs=sorted(((v-b,k) for k,b,v in rows if v>b),reverse=True)
        expected=['answer']+[k for _,k in costs]+[str(sum(n for n,_ in costs))]
        count=r['reconciliation']['HUMAN_EDITED']
        checks=dict(report_matches=answer==expected,expected_snapshot_count=count==int(not cfg.early_budget),
             source_intact=sheet.Range('A2:C71').Value2==tuple(map(tuple,rows)),
             formulas=all(sheet.Range('D'+str(i)).Formula==f'=MAX(0,C{i}-B{i})' for i in range(2,72)))
        emit(**checks,tracked_change=count>0,passed=all(checks.values()))



def draft_fixture(book,root):
    sheet=book.Worksheets(1)
    sheet.Name='Receivables'
    offset=secrets.randbelow(800)+200
    ledger=(('R51',36,4600,800,0,'正常'),('R52',22,2800,0,0,'正常'),
            ('R53',55,6500,100,200,'争议'),('R54',42,7300,offset,310,'正常'),
            ('R55',48,1200,1200,0,'正常'),('R56',33,5300,1100,100,'正常'))
    sheet.Range('A1:G1').Value2=(('发票','逾期天数','开票额','已收','折让','状态','未收'),)
    sheet.Range('A2:F7').Value2=ledger
    sheet.Range('G2:G7').FormulaR1C1='=RC[-4]-RC[-3]-RC[-2]'
    sheet.Columns('A:G').ColumnWidth=18
    book.SaveAs(str(root/'Receivables.xlsx'),FileFormat=51,AddToMru=False)
    html="""<main>
    <h1>应收复核</h1>
    <p>逾期超过 30 天、无争议、未收为正。按未收金额降序，以逗号分隔单号。只存草稿。</p>
    <label>单号<input id="invoices" placeholder="单号"></label>
    <label>金额<input id="amount" placeholder="合计"></label>
    <label>审核备注<input id="remark" placeholder="审核备注"></label>
    <button id="start">登记批次</button><button id="save">本地存草稿</button>
    <section id="state">未登记</section></main>"""
    js="""window.events=[]; window.records=[];
    document.getElementById('start').onclick=()=>{
      events.push('start'); document.querySelector('#state').textContent='复核中，批次已登记';
    };
    document.querySelector('#save').onclick=()=>{
      events.push('save'); records.push(Array.from(document.querySelectorAll('input'),e=>e.value));
      document.querySelector('#state').textContent='草稿保存 '+records.length+' 份，未发送';
    }; true"""
    return sheet,ledger,html,js


def draft(app,book,target,call,root):
    """Only a local blank tab. The operator picks all cells, controls and values."""
    from operate_workflows import check_target
    sheet,ledger,html,js=draft_fixture(book,root)
    with stage(0,root/'preview') as web:
        tab=check_target()
        assert web.js('document.body.innerHTML='+json.dumps(html)+';'+js)
        emit(prompt='从 Excel 读应收明细，按本地页面规则筛选，创建一份草稿。登记后暂停由审核员补充备注，恢复后保护人工内容，绝不发出。',
             commands='read A1:G7 | snapshot | type ID TEXT | click ID | pause | review | resume | finish')
        reviewed=False
        paused=False
        seen=False
        verified=False
        blocked=[]
        for _ in range(25):
            op,_,value=sys.stdin.readline().strip().partition(' ')
            assert check_target()==tab
            if op=='read' and value=='A1:G7' and not seen:
                observe(call,target,value)
                seen=True
                continue
            if op=='pause' and seen and not reviewed and web.js('events.join()')=='start':
                paused=handoff(call,op)['handoff']=='Paused'
                assert paused
                continue
            if op=='review' and paused and not reviewed:
                assert web.js("document.querySelector('#remark').value='MANUAL-HOLD';true")
                reviewed=True
                emit(injected='reviewer added note')
                continue
            if op=='resume' and reviewed and paused:
                result=handoff(call,op)
                assert result['ok'] and result['reobserve']
                verified=result['reconciliation']['HUMAN_EDITED']==1
                paused=False
                continue
            if op=='finish' and reviewed and not paused:
                events,records=web.js('[events,records]')
                due=sorted(((amt-paid-rebate,code) for code,age,amt,paid,rebate,state in ledger
                            if age>30 and amt>paid+rebate and state=='正常'),reverse=True)
                wanted=[','.join(code for _,code in due),str(sum(n for n,_ in due)),'MANUAL-HOLD']
                checks=dict(source_intact=sheet.Range('A2:F7').Value2==ledger,
                            once=events==['start','save'],review_preserved=verified and records==[wanted],
                            exact_draft=records==[wanted],current_note=web.js("document.querySelector('#remark').value")==wanted[2])
                checks['both_guards']=sorted(blocked)==['HUMAN_EDITED','replay_blocked']
                emit(checks=checks,events=events,blocked=blocked,passed=all(checks.values()))
                return
            if op=='snapshot':
                r=call('browser_snapshot',target_id=tab)
            elif op in ('click','type') and not paused and seen:
                el,_,text=value.partition(' ')
                if not re.fullmatch(r'b\d+',el):
                    raise SystemExit('invalid element')
                kw=dict(target_id=tab,action=op,element_id=el)
                if op=='type':
                    if not re.fullmatch(r'[0-9A-Z,-]{1,50}',text):
                        raise SystemExit('synthetic values only')
                    kw.update(text=text,press_enter=False)
                r=call('browser_act',**kw)
            else:
                raise SystemExit('unexpected command')
            info={k:r[k] for k in ('ok','status','text_snippet','execution_status',
                    'readback_verified','value_redacted','text_truncated') if k in r}
            if r.get('elements'):
                info['controls']=[[e['id'],e.get('text')] for e in r['elements']]
            emit(**info)
            if not r.get('ok'):
                if r.get('status') not in ('replay_blocked','HUMAN_EDITED'):
                    raise SystemExit('stopped by policy')
                assert r.get('execution_status')=='not_executed'
                blocked.append(r['status'])
        raise SystemExit('action limit')


if __name__=='__main__':
    cfg=args(cases=True)
    with tempfile.TemporaryDirectory(prefix='bp-ledger-',ignore_cleanup_errors=True) as tmp:
        root=Path(tmp)
        with clean_excel() as (excel,book,target):
            emit(excel_version=excel.Version)
            if cfg.budget or cfg.early_budget:
                budget(excel,book,target,cfg,root)
            else:
                with session(cfg,root) as (call,_):
                    (draft if cfg.draft else invoice)(excel,book,target,call,root)
