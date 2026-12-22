"""WPF file listing oracle. Disposable desktop windows, no foreground input."""
import json,os,re,subprocess,sys,tempfile,time,uuid
from pathlib import Path

WINDOW=r"""
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework
$window=New-Object Windows.Window
$window.Title=$env:FIXTURE_TITLE
$window.Width=420
$window.Height=465
$window.ShowActivated=$false
$items=New-Object Windows.Controls.ListBox
$items.FontSize=11
$window.Content=$items
$files=Get-ChildItem -LiteralPath $env:FIXTURE_FOLDER -File | Sort-Object Name -Descending
foreach($file in $files){
  $row=New-Object Windows.Controls.ListBoxItem
  $row.Content=$file.Name
  $row.Height=21
  [Windows.Automation.AutomationProperties]::SetAutomationId($row,$file.Name)
  $null=$items.Items.Add($row)
}
$timer=New-Object Windows.Threading.DispatcherTimer
$timer.Interval=[TimeSpan]::FromMilliseconds(90)
$timer.add_Tick({
  if (Test-Path -LiteralPath $env:FIXTURE_EXIT){$window.Close()}
  if ((Test-Path -LiteralPath $env:FIXTURE_DOWN) -and $items.Items.Count){$items.ScrollIntoView($items.Items[$items.Items.Count-1])}
})
$timer.Start()
$null=$window.ShowDialog()
"""
def run(root,exe):
    env={k:os.environ[k] for k in ('SYSTEMROOT','WINDIR','TMP','TEMP','PATH') if k in os.environ}
    env.update(BOB_PILOT_STATE_DIR=str(root),LOCALAPPDATA=str(root),APPDATA=str(root))
    p=subprocess.Popen([exe,'mcp'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,encoding='utf-8',
                       env=env,creationflags=subprocess.CREATE_NO_WINDOW)
    def call(name,**args):
        p.stdin.write(json.dumps(dict(jsonrpc='2.0',id=1,method='tools/call',
            params=dict(name='pilot_desktop_'+name,arguments=args)))+'\n')
        p.stdin.flush()
        return json.loads(json.loads(p.stdout.readline())['result']['content'][0]['text'])
    expected,found=set(),set()
    try:
        for d in range(3):
            folder=root/str(d)
            folder.mkdir()
            for i in range(30 if d!=2 else 0):
                good=i in ([2,9,17,24] if d==0 else [2,12,27])
                name=('approved-' if good else 'unapproved-')+str(i)+'.txt'
                if good:
                    expected.add((d,name))
                (folder/name).write_text('fixture',encoding='utf-8')
            before={f.name:f.stat().st_mtime_ns for f in folder.iterdir()}
            title='Files '+uuid.uuid4().hex
            done=root/('done'+str(d))
            down=root/('down'+str(d))
            host=subprocess.Popen(['powershell.exe','-NoProfile','-STA','-Command',WINDOW],
                env=dict(env,FIXTURE_TITLE=title,FIXTURE_FOLDER=str(folder),FIXTURE_EXIT=str(done),FIXTURE_DOWN=str(down)),
                creationflags=subprocess.CREATE_NO_WINDOW)
            try:
                for _ in range(50):
                    rows=[r for r in call('list_windows',max_windows=100)['windows']
                          if r['pid']==host.pid and r['title']==title]
                    if rows:
                        break
                    time.sleep(.1)
                assert len(rows)==1
                seen=set()
                for mode in ['start','continue']:
                    if mode=='continue':
                        down.touch()  # simulated manual scroll, no synthetic inputs
                    time.sleep(.45)
                    v=call('inspect_html',hwnd=rows[0]['hwnd'],max_nodes=140,scan=mode)
                    assert v.get('ok'),v.get('status')
                    seen.update(re.findall(r'(?:un)?approved-[0-9]+\.txt',v['pseudo_html']))
                    assert not v['scan']['complete']
                    print('UIA',d,mode,'observed',len(seen),'verified',v['scan']['verified'],'reason',v['scan']['reason'])
                assert seen==set(before)
                assert before=={f.name:f.stat().st_mtime_ns for f in folder.iterdir()}
                found.update((d,n) for n in seen if n.startswith('approved-'))
            finally:
                done.touch()
                assert host.wait(timeout=6)==0
        assert len(found)==7 and found==expected
        print('PASS WPF UIA 60/60 and 7 matches, empty folder, unchanged')
    finally:
        p.stdin.close()
        assert p.wait(timeout=8)==0

if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='pilot-files-') as temp:
        run(Path(temp),str(Path(sys.argv[1]).resolve(strict=True)))
