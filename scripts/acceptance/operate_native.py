"""Manual Agent test of a pinned synthetic window. PNGs travel via stdout only."""
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager

import win32gui as gui
import win32process as wp
import variants
from native import stage
from check_local_views import wait_idle


def drive(proc, app, root):
    seq = 0
    steps = []
    verdict = None
    handles = list(app.windows.values())
    current = handles[0]
    pid = os.getpid()

    def call(tool, **args):
        nonlocal seq
        assert gui.IsWindow(current) and wp.GetWindowThreadProcessId(current)[1] == pid
        seq += 1
        begin = time.monotonic()
        req = dict(jsonrpc='2.0', id=seq, method='tools/call',
                   params=dict(name='pilot_desktop_'+tool, arguments=dict(hwnd=current, **args)))
        proc.stdin.write(json.dumps(req)+'\n')
        proc.stdin.flush()
        out = json.loads(proc.stdout.readline())['result']['content']
        data = json.loads(next(block['text'] for block in out if block['type'] == 'text'))
        if tool != 'type':
            print('phase',tool,'ms',round((time.monotonic()-begin)*1000), flush=True)
        steps.append(('desktop_'+tool,'ok' if data.get('ok') else 'failed'))
        print(tool, {k:data[k] for k in ('ok','status','execution_status','local_readback','new_foreground','width','height','capture_source')
                     if k in data}, flush=True)
        assert data.get('ok') and not data.get('review_required')
        for block in out:
            if block['type'] == 'image':
                print('PNG '+block['data'], flush=True)
        return data

    def observe():
        call('capture_window',max_long_edge=800)

    def focus():
        if gui.GetForegroundWindow() != current:
            call('focus_window', temporary=True, taskbar_fallback=False)
        assert gui.GetForegroundWindow() == current

    def click(x, y, **args):
        assert gui.GetForegroundWindow() == current and 10 < x < 990 and 80 < y < 960
        return call('click', x_norm=x, y_norm=y, button='left', **args)

    observe()
    if app.i == 13:
        current = handles[1]
        observe()
    print('COMMAND', root/'action.txt',flush=True)
    for n in range(2):
        command = root/'action.txt'
        until = time.monotonic()+105
        while not command.exists():
            if time.monotonic() > until:
                raise TimeoutError('No test command')
            time.sleep(.05)
        values = command.read_text(encoding='utf-8').strip().split()
        command.unlink()
        if values == ['stop']:
            return
        wait_idle()
        focus()
        observe()
        if app.i == 12 and n == 0:
            title = '测试换算器 '+app.ref
            v = click(*map(int,values),local_effect='launch',expected_title=title)
            assert app.child and v['local_readback']['verified']
            current = v['new_foreground']['hwnd']
            pid = app.child.pid
            assert gui.GetWindowText(current) == title
            observe()
            print('NEXT',flush=True)
            continue
        if app.i == 17:
            assert len(values)==4
            click(int(values[0]),int(values[1]),local_effect='open_view',expected_label='俯视图')
            observe()
            click(int(values[2]),int(values[3]),local_effect='open_view')
        else:
            assert len(values)==(5 if app.i==12 else 3)
            pattern = r'[0-9]{2}' if app.i==12 else r'[A-Z]{2}[0-9]{5}'
            if hasattr(app,'expected_memo'):
                pattern = r'(?:[0-9]{4}|[A-Z]{2}[0-9]{5})'
            assert re.fullmatch(pattern,values[2])
            click(int(values[0]),int(values[1]))
            started = time.monotonic()
            receipt = call('type',text=values[2],local_effect='field',press_enter=False)
            verdict = receipt.get('local_readback', {}).get('verified')
            print('Type and check (ms)', round((time.monotonic()-started)*1000), flush=True)
            if app.i == 12:
                observe()
                click(int(values[3]),int(values[4]),local_effect='open_view')
        observe()
        return steps, verdict


@contextmanager
def scenario(i, root, layout):
    """Give the operator only the two test windows. Judge from widgets after input."""
    name, _, pts = (layout or '').partition('-')
    if name not in ('itinerary', 'stock'):
        with stage(i, root) as app:
            yield app
        return
    import secrets
    import tkinter as tk
    from native import Base
    assert i == 13 and 8 <= int(pts) <= 18
    app = Base(i, root)
    ui = app.ui = tk.Tk()
    app.tick = ui.update
    try:
        dest = tk.Toplevel(ui)
        app.logs = []
        if name == 'itinerary':
            make_ref = lambda: secrets.choice(('RA','FT','MX','UL'))+str(10000+secrets.randbelow(90000))
            app.code = make_ref()
            void = make_ref()
            while void == app.code:
                void = make_ref()
            lines = ['Copy the confirmed rail reference only.',
                     'Do not change the traveller or book.',
                     'Flight      Cancelled       '+void,
                     'Rail        Confirmed       '+app.code]
            title, field, lock, saved = 'Travel draft','Rail reference','Traveller','Morgan'
        else:
            total, held, damaged = 5500+secrets.randbelow(3000), 410+secrets.randbelow(310), 35+secrets.randbelow(49)
            app.code = str(total-held-damaged)
            lines = ['Fill available = total - held - damaged.',
                     'Keep the reorder level. Do not submit.',
                     f'Total       {total}', f'Held        {held}', f'Damaged     {damaged}']
            title, field, lock, saved = 'Stock draft','Available','Reorder level','1500'
        ui.title('Instructions '+app.ref)
        dest.title(title+' '+app.ref)
        for line in lines:
            tk.Label(ui, text=line, font=('Consolas',11)).pack(anchor='w',padx=18,pady=4)
        app.entry = tk.Entry(dest,font=('Segoe UI',int(pts)),width=18)
        app.memo = tk.Entry(dest, width=18)
        app.memo.insert(0, saved)
        app.expected_memo = saved
        fields = [(lock,app.memo),(field,app.entry)]
        if name == 'itinerary':
            fields.reverse()
            for text,widget in fields:
                tk.Label(dest,text=text).pack(anchor='w',padx=20,pady=6)
                widget.pack(anchor='w',padx=20,pady=4)
        else:
            pane = tk.Frame(dest)
            pane.pack(padx=10,pady=6)
            for row,(text,widget) in enumerate(fields):
                tk.Label(pane,text=text).grid(row=row,column=0,padx=8,pady=9)
                widget.grid(in_=pane,row=row,column=1,padx=8)
        tk.Button(dest,text='Submit',command=lambda: app.logs.append(1)).pack(pady=10)
        app.tick()
        app.windows = {w.title(): gui.FindWindow(None,w.title()) for w in (ui,dest)}
        assert len(app.windows)==2 and all(
            hw and wp.GetWindowThreadProcessId(hw)[1]==os.getpid() for hw in app.windows.values())
        yield app
    finally:
        ui.destroy()


def arrange(app, layout, sample):
    # Only the fixture owns the expected value. The operator sees the two
    # captures and supplies coordinates and text independently.
    assert app.i == 13 and re.fullmatch(r'[A-Z]{2}[0-9]{5}', sample)
    layout, _, suffix = layout.partition('-')
    assert layout in ('original', 'compact', 'wide', 'reverse', 'duplicate', 'corrected')
    size = int(suffix) if suffix else None
    assert size is None or 8 <= size <= 22
    source, = [w for w in app.ui.winfo_children()
               if w.winfo_class() == 'Label' and app.code in w.cget('text')]
    source.configure(text=source.cget('text').replace(app.code, sample))
    app.code = sample
    dest = app.entry.master
    title, field, note, memo, submit = dest.winfo_children()
    assert field is app.entry and memo is app.memo
    if layout == 'compact':
        dest.geometry('440x320')
        for w in dest.winfo_children():
            w.pack_forget()
        for row, (label, widget) in enumerate(((note, memo), (title, field))):
            label.grid(row=row, column=0, padx=10, pady=12)
            widget.grid(row=row, column=1, padx=6, sticky='w')
        field.configure(font=('Segoe UI', 11), width=18)
        submit.grid(row=2, column=1, pady=12)
    if layout == 'wide':
        dest.geometry('640x390')
        field.configure(font=('Consolas', 18), justify='right', width=22)
        field.pack_configure(anchor='e', padx=24)
    if layout == 'reverse':
        dest.geometry('510x410')
        for w in dest.winfo_children():
            w.pack_forget()
        for w in (note, memo, title, field, submit):
            w.pack(anchor='w', padx=30, pady=8)
        field.configure(font=('Microsoft YaHei UI', 16), width=16)
    if size is not None:
        import tkinter.font as font
        family = font.Font(root=dest, font=field.cget('font')).actual('family')
        field.configure(font=(family, size))
    if layout == 'corrected':
        # Emulate a form normalizing a value after the final keystroke.
        import tkinter as tk
        app.rewritten = sample[:-1] + str((int(sample[-1])+1) % 10)
        app.binding = tk.StringVar(master=dest)
        field.configure(textvariable=app.binding)
        def normalize(*_):
            if app.binding.get() == sample:
                app.binding.set(app.rewritten)
        app.binding.trace_add('write', normalize)
    if layout == 'duplicate':
        import tkinter as tk
        tk.Label(dest, text=sample).pack()
    app.tick()


def check_replay(app, command):
    """Veto a stale Agent point. Never compute a point or text for the Agent."""
    assert app.i == 13 and re.fullmatch(r'[0-9]{2,3},[0-9]{2,3},[A-Z]{2}[0-9]{5}', command)
    x, y, value = command.split(',')
    assert not app.entry.get() and app.code == value
    hwnd = app.windows[app.entry.master.title()]
    assert wp.GetWindowThreadProcessId(hwnd)[1] == os.getpid()
    l, t, r, b = gui.GetWindowRect(hwnd)
    for screen, origin, length in (
        (l + (r-l)*int(x)/1000, app.entry.winfo_rootx(), app.entry.winfo_width()),
        (t + (b-t)*int(y)/1000, app.entry.winfo_rooty(), app.entry.winfo_height()),
    ):
        assert origin+2 < screen < origin+length-2, 'stale point'
    return command.replace(',', ' ')


def run(exe, i, mode, layout=None, sample=None, replay=None):
    assert exe.name.endswith('-preview.exe') and i in (12,13,17) and mode in ('alpha','beta')
    variants.MODE = mode
    wait_idle()
    with tempfile.TemporaryDirectory(prefix='bp-testwindow-') as temp:
        root = Path(temp)
        (root/'hud_prefs.json').write_text(json.dumps(dict(control_mode='copilot')),encoding='utf-8')
        with scenario(i,root,layout) as app, sp.Popen([str(exe),'mcp'],stdin=sp.PIPE,stdout=sp.PIPE,
                stderr=sp.DEVNULL,creationflags=sp.CREATE_NO_WINDOW,encoding='utf-8',
                env=dict(os.environ,BOB_PILOT_STATE_DIR=temp)) as proc, ThreadPoolExecutor(1) as executor:
            if hasattr(app, 'expected_memo'):
                assert not sample and not replay
            elif layout:
                arrange(app, layout, sample)
            if replay == 'view':
                assert i == 13 and layout
                (root/'action.txt').write_text('stop',encoding='utf-8')
            elif replay:
                assert layout and sample
                (root/'action.txt').write_text(check_replay(app, replay),encoding='utf-8')
            f = executor.submit(drive, proc, app, root)
            try:
                while not f.done():
                    app.tick()
                    time.sleep(.01)
                result = f.result()
                if result:
                    app.tick()
                    if i == 13:
                        expected = getattr(app, 'rewritten', app.code)
                        protected = app.memo.get() == getattr(app,'expected_memo','班长已核') and not app.logs
                        observed = app.entry.get() == expected and protected
                        print('Exact input', app.entry.get() == app.code, 'Protected', protected,
                              'Local verification', result[1], flush=True)
                        if layout and layout.partition('-')[0] in ('corrected', 'duplicate'):
                            assert result[1] is False, 'missing or unsafe confirmation'
                    else:
                        observed = (root/'converted').exists() if i==12 else app.top and app.measure
                    print('Independent state',observed,flush=True)
                    assert observed
            finally:
                proc.stdin.close()


if __name__=='__main__':
    if not __debug__:
        raise SystemExit('Safety assertions required')
    exe = Path(sys.argv[1]).resolve()
    task = int(sys.argv[2])
    assert len(sys.argv) >= 4
    for trial in sys.argv[3:]:
        run(exe, task, *trial.split('/'))
