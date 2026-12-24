"""Exercise an actual P22d -> selected binary swap in a disposable Windows profile."""
import hashlib
import argparse
from importlib import import_module
import json
import os
from pathlib import Path
import tempfile
import time

fixture = import_module("check-onboarding-trial")
dist = Path(__file__).resolve().parents[1] / "dist"


def check(temp, save, previous, target):
    folder = temp / "app"
    folder.mkdir()
    exe = folder / "bob-pilot.exe"
    exe.write_bytes(previous.read_bytes())
    assert hashlib.sha256(exe.read_bytes()).hexdigest() == "38cb3ff49f6469a9ff5135be2bc7f027708f9263d3dd45bcd95ad3cdff45b101"
    root = temp / "bob-pilot"
    os.environ["LOCALAPPDATA"] = str(temp)
    os.environ["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = (
        "--remote-debugging-port=0 --remote-debugging-address=127.0.0.1 --disable-background-networking")
    handle, pid = fixture.launch(exe)
    try:
        fixture.wait(lambda: fixture.find(pid,fixture.CONSOLE),"P22d welcome missing")
        js,socket = fixture.attach(root)
        if save:
            js("(el('Provider').selectedIndex=1,el('Provider').dispatchEvent(new Event('change')))")
            js("(el('Key').value='local-fixture-only',el('Key').dispatchEvent(new Event('input')))")
            js("el('Save').click()")
            fixture.wait(lambda:js("!el('Done').hidden"),"P22d save failed")
        fixture.dismiss(js,socket,pid,"Finish" if save else "Skip")
    finally:
        fixture.close_fixture(pid,handle)
    os.environ.pop("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS")
    cfg=root/"brain_config.json"
    assert cfg.exists()==save and (root/"models.json").exists()
    if save:
        assert json.loads(cfg.read_text(encoding="utf-8"))["supports_vision"] is False
    files=[p for p in root.iterdir() if p.is_file()]
    before={p:hashlib.sha256(p.read_bytes()).digest() for p in files}
    prior=json.loads((root/"hud_prefs.json").read_text(encoding="utf-8")) if root/"hud_prefs.json" in before else {}
    exe.write_bytes(target.read_bytes())
    handle,pid=fixture.launch(exe)
    try:
        fixture.wait(lambda:fixture.find(pid,fixture.ORB),"updated orb missing")
        time.sleep(2)
        assert not fixture.find(pid,fixture.CONSOLE)
        if save:
            fixture.click_orb(pid)
            fixture.wait(lambda:fixture.find(pid,fixture.PILL),"updated version did not reuse saved profile")
            assert not fixture.find(pid,fixture.CONSOLE)
    finally:
        fixture.close_fixture(pid,handle)
    assert cfg.exists()==save
    assert all(p.exists() for p in files)
    for p, digest in before.items():
        if p.name in ("models.json","brain_config.json","AGENTS.md","model_catalog_cache.json"):
            assert hashlib.sha256(p.read_bytes()).digest()==digest,p.name
    if prior:
        after=json.loads((root/"hud_prefs.json").read_text(encoding="utf-8"))
        assert all(after[k]==v for k,v in prior.items() if k not in ("x","y"))
    print("PASS P22d ->",target.name,"saved" if save else "skipped","retained",len(files),"root files")


if __name__=="__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--previous",type=Path,required=True,help="Original P22d EXE, pinned by SHA-256")
    parser.add_argument("--target",type=Path,default=dist/"bob-pilot.exe")
    args=parser.parse_args()
    for key in list(os.environ):
        if key.upper().endswith("_API_KEY") or key.upper().startswith(("BOB_PILOT_","BP_TEST_","WEBVIEW2_")):
            del os.environ[key]
    for save in (True,False):
        with tempfile.TemporaryDirectory(prefix="p23upgrade-",ignore_cleanup_errors=True) as temp:
            check(Path(temp),save,args.previous,args.target)
