"""Windows developer fixture. Run with no other files than the onboarding ZIP.
Uses pywin32 + websocket-client for the test only. Never types on the desktop.
"""
import hashlib
import http.client
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
from urllib.parse import urlsplit
import zipfile

import websocket
import win32con as wc
import win32event
import win32gui as gui
import win32process
from win32com.shell import shell, shellcon

from importlib import import_module

pack = import_module("pack-onboarding-trial")
ORB = "BobPilotOrbHudRs"
CONSOLE = "BobPilotConsoleNativeWin"
PILL = "BobPilotInputPillRs"


def wait(check, label, timeout=12):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if result := check():
            return result
        time.sleep(.1)
    raise RuntimeError(label)


def find(pid, kind):
    found = []

    def record(hwnd, _):
        if win32process.GetWindowThreadProcessId(hwnd)[1] == pid and gui.GetClassName(hwnd) == kind:
            found.append(hwnd)

    gui.EnumWindows(record, None)
    return found[0] if found else None


def launch(exe):
    # Shell 'open', just like double-clicking the extracted executable. No args.
    started = shell.ShellExecuteEx(fMask=shellcon.SEE_MASK_NOCLOSEPROCESS,
                                   lpVerb="open", lpFile=str(exe), lpDirectory=str(exe.parent),
                                   nShow=wc.SW_SHOWNORMAL)
    handle = started["hProcess"]
    return handle, win32process.GetProcessId(handle)


def exited(handle):
    if win32event.WaitForSingleObject(handle, 6000) != 0:
        raise RuntimeError("Expected process to exit")
    assert win32process.GetExitCodeProcess(handle) == 0


def click_orb(pid):
    hwnd = find(pid, ORB)
    left, top, right, bottom = gui.GetClientRect(hwnd)
    pos = ((bottom // 2) << 16) | (right // 2)
    for msg, key in [(wc.WM_LBUTTONDOWN, 1), (wc.WM_LBUTTONUP, 0)]:
        gui.SendMessageTimeout(hwnd, msg, key, pos, wc.SMTO_ABORTIFHUNG, 3000)


def attach(root):
    # Resolve only the browser created under our empty fixture directory.
    def connect():
        for f in (root / "console_webview_data").rglob("DevToolsActivePort"):
            try:
                port = int(f.read_text(encoding="utf-8").splitlines()[0])
                c = http.client.HTTPConnection("127.0.0.1", port, timeout=1)
                c.request("GET", "/json/list")
                pages = json.loads(c.getresponse().read())
                c.close()
                for page in pages:
                    url = urlsplit(page["url"])
                    if (url.hostname, url.fragment) != ("127.0.0.1", "welcome"):
                        continue
                    endpoint = page["webSocketDebuggerUrl"]
                    target = urlsplit(endpoint)
                    assert target.hostname == "127.0.0.1" and target.port == port
                    return websocket.create_connection(endpoint, timeout=3, suppress_origin=True)
            except (OSError, ValueError, IndexError, http.client.HTTPException, websocket.WebSocketException):
                continue
        return None

    socket = wait(connect, "WebView2 test channel not ready", 18)

    def js(expression):
        code = "(() => {const el=id=>document.getElementById('setup'+id);return (" + expression + ")})()"
        socket.send(json.dumps(dict(id=1, method="Runtime.evaluate",
                                    params={"expression": code, "returnByValue": True})))
        while True:
            msg = json.loads(socket.recv())
            if msg.get("id") == 1:
                result = msg["result"]
                if "exceptionDetails" in result:
                    raise RuntimeError("Page assertion could not run")
                return result["result"].get("value")

    wait(lambda: js("el('Provider')?.options.length>1 && !el('').hidden"), "guide not visible")
    return js, socket


def dismiss(js, socket, pid, button):
    js("setTimeout(()=>el('" + button + "').click(),30)>0")
    socket.close()
    wait(lambda: not find(pid, CONSOLE), "dialog did not close")
    time.sleep(.5)


def check_intents(js, root):
    path = root / "memory" / "intents.json"
    path.parent.mkdir(exist_ok=True)
    entry = dict(scene="chat_web", key="focus", value="return", source="explicit",
                 count=1, updated=int(time.time()), cues=[], pinned=False, enabled=True)
    path.write_text(json.dumps(dict(version=1, learning=True, entries=[entry])), encoding="utf-8")
    js("renderIntents("+path.read_text(encoding="utf-8")+")")
    def saved():
        return json.loads(path.read_text(encoding="utf-8"))
    def check(action, predicate):
        js(action)
        wait(lambda: predicate(saved()) and js("STATE.intents")==saved(), "intent setting not saved")
    select = "document.querySelector('#intentRows select')"
    assert js(select+".value==='return'")
    check("("+select+".value='stay',"+select+".dispatchEvent(new Event('change')))",
          lambda x: x["entries"][0]["value"]=="stay")
    btn = "document.querySelectorAll('#intentRows button')"
    check(btn+"[0].click()", lambda x: x["entries"][0]["pinned"])
    check(btn+"[1].click()", lambda x: not x["entries"][0]["enabled"])
    check(btn+"[2].click()", lambda x: not x["entries"])
    check("document.getElementById('intentLearn').click()", lambda x: not x["learning"])
    print("PASS intent edit, pin, disable, delete and learning switch", flush=True)


def simulate(exe, root, candidate=""):
    cfg = root / "brain_config.json"
    catalog = root / "models.json"
    assert not root.exists()
    handle, pid = launch(exe)
    try:
        orb = wait(lambda: find(pid, ORB), "orb missing")
        window = wait(lambda: find(pid, CONSOLE), "first run did not show setup")
        assert gui.GetWindow(window, wc.GW_OWNER) == orb and gui.IsWindowVisible(window)
        js, socket = attach(root)
        assert js("el('Save').disabled && el('Key').disabled && el('Key').type==='password'")
        initial = catalog.read_bytes()
        meta = json.loads(initial)
        assert meta["schema_version"] == "1.0.0" and meta["providers"]
        assert not cfg.exists()
        assert all(p["models"] and p["default_model"] for p in meta["providers"].values())
        print("PASS first-run public catalog", len(initial), "bytes", len(meta["providers"]),
              "providers", sum(len(p["models"]) for p in meta["providers"].values()), "models", flush=True)
        print("PASS fresh profile, owned WebView2, empty form", flush=True)
        dismiss(js, socket, pid, "Skip")
        assert not cfg.exists()
        click_orb(pid)
        wait(lambda: find(pid, CONSOLE), "orb did not reopen setup")
        js, socket = attach(root)
        js("el('Advanced').click()")
        wait(lambda: js("el('').hidden && !el('Open').hidden"), "manual settings")
        if js("document.querySelector('[data-tab=diagnostics]') !== null"):
            js("document.querySelector('[data-tab=diagnostics]').click()")
            prefix = json.dumps(candidate + "\n" if candidate else "")
            wait(lambda: js(f"document.getElementById('diagnosticSteps').textContent==={prefix}+uiText('noSteps')"),
                 "empty diagnostic history not rendered")
            assert js("document.getElementById('exportReport').getBoundingClientRect().width>0")
            assert js("document.getElementById('verTag').textContent.includes(STATE.version)")
            js("document.querySelector('[data-tab=models]').click()")
            assert js("!document.getElementById('diagnosticSteps').textContent")
            print("PASS native diagnostics tab, version, export control and leaving tab", flush=True)
        js("el('Open').click()")
        wait(lambda: js("!el('').hidden"), "manual quick setup")
        dismiss(js, socket, pid, "Skip")
        assert not cfg.exists()
        print("PASS skip, click orb, advanced settings, return, skip", flush=True)
    finally:
        close_fixture(pid, handle)
    handle, pid = launch(exe)
    try:
        orb = wait(lambda: find(pid, ORB), "orb missing after skip")
        time.sleep(2)
        assert not find(pid, CONSOLE) and not cfg.exists()
        assert catalog.read_bytes() == initial
        print("PASS cold relaunch after skip does not reopen setup", flush=True)
        duplicate, _ = launch(exe)
        exited(duplicate)
        time.sleep(1)
        assert find(pid, ORB) == orb and not find(pid, CONSOLE)
        # Reveal the same placeholder via the existing pin preference, without moving the mouse.
        prefs = root / "hud_prefs.json"
        initial_prefs = json.loads(prefs.read_text(encoding="utf-8")) if prefs.exists() else {}
        prefs.write_text(json.dumps({**initial_prefs,"pin_input":True}), encoding="utf-8")
        host = wait(lambda: (h := find(pid, "BobPilotEditHostRs")) and gui.IsWindowVisible(h) and h,
                    "setup hint did not appear")
        edit = gui.FindWindowEx(host, 0, "Edit", None)
        assert edit and win32process.GetWindowThreadProcessId(edit)[1] == pid
        prefs.write_text(json.dumps(initial_prefs), encoding="utf-8")
        for msg, keycode in [(wc.WM_LBUTTONDOWN, 1), (wc.WM_LBUTTONUP, 0)]:
            gui.SendMessageTimeout(edit, msg, keycode, (6 << 16) | 6, wc.SMTO_ABORTIFHUNG, 3000)
        wait(lambda: find(pid, CONSOLE), "missing setup after placeholder click")
        js, socket = attach(root)
        print("PASS duplicate launch stays quiet, clicking setup placeholder opens form", flush=True)
        logo = "['.wordmark svg','#setupTitle'].map(s=>{const b=document.querySelector(s).getBoundingClientRect();return [b.x,b.y]})"
        position = js(logo)
        choose = "(el('Provider').selectedIndex=%d,el('Provider').dispatchEvent(new Event('change')))"
        key = "(el('Key').value='%s',el('Key').dispatchEvent(new Event('input')))"
        assert js("el('Provider').options.length>=3")
        js(choose % 1)
        assert js("!!el('Model').value && el('Host').textContent.startsWith('https://')")
        js(key % 'local-fixture-only')
        js(choose % 2)
        assert js("!el('Key').value && !el('Vision') && el('Save').disabled")
        js(choose % 1)
        has_vision = js("!el('VisionRow').hidden")
        assert js("el('VisionRow').textContent.length>0 && !el('Vision')")
        js(key % 'invalid fixture')
        js("el('Save').click()")
        wait(lambda: js("!!el('Error').textContent && !el('Key').value"), "invalid input not rejected")
        assert not cfg.exists()
        print("PASS provider change clears input, invalid format rejected", flush=True)
        js(key % 'local-fixture-only')
        js("el('Save').click()")
        wait(lambda: js("!el('Done').hidden"), "save failed")
        assert js(logo) == position
        assert js("!el('Key').value && !el('Result').textContent && !el('Test').disabled")
        assert js("!performance.getEntriesByType('resource').some(r=>r.name.includes('/api/brain/ping'))")
        # Only read the fixture just created. Never print its credentials.
        saved = json.loads(cfg.read_text(encoding="utf-8"))
        assert saved["api_key"] == 'local-fixture-only'
        assert not saved["allow_fallback"] and saved["supports_vision"] == has_vision
        assert json.loads((root / "hud_prefs.json").read_text(encoding="utf-8"))["control_mode"] == "observe"
        # Only the synthetic credential in this temporary WebView profile.
        js("el('Advanced').click()")
        wait(lambda: js("el('').hidden && !!document.querySelector('.configured [data-clear-p]')"),
             "fixture missing from settings")
        assert js("document.querySelectorAll('.configured [data-clear-p]').length===1")
        assert js("!document.querySelector('#ctrlModeSegs,#wxModeSegs') && !document.querySelector('#autoControl').checked")
        if js("!!document.getElementById('intentRows')"):
            check_intents(js,root)
        for enabled in (True,False):
            js("document.querySelector('#autoControl').click()")
            wait(lambda: js("!document.querySelector('#autoControl').disabled") and
                 json.loads(prefs.read_text(encoding="utf-8"))["control_mode"] == ("copilot" if enabled else "observe"), "control toggle failed")
        print("PASS single automatic control switch, grant and revoke",flush=True)
        js("document.querySelector('.configured [data-toggle-p]').click()")
        js("document.querySelector('.configured [data-clear-p]').click()")
        wait(lambda: js("!el('Open').hidden"), "quick setup missing after clear")
        assert not json.loads(cfg.read_text(encoding="utf-8")).get("api_key")
        js("setTimeout(()=>document.getElementById('winCloseBtn').click(),30)>0")
        socket.close()
        wait(lambda: not find(pid, CONSOLE), "settings did not close")
        time.sleep(.5)
        click_orb(pid)
        wait(lambda: find(pid, CONSOLE), "missing setup after clear")
        js, socket = attach(root)
        assert js("!el('Key').value")
        js(choose % 1)
        js(key % 'local-fixture-only')
        js("el('Save').click()")
        wait(lambda: js("!el('Done').hidden"), "could not save after clearing")
        assert js(logo) == position
        print("PASS clear fixture via settings, orb prompts, save again", flush=True)
        dismiss(js, socket, pid, "Finish")
        print("PASS saved, no automatic probe, stable logo, ask before actions, model-specific visual notice", flush=True)
        click_orb(pid)
        wait(lambda: (pill := find(pid, PILL)) and gui.IsWindowVisible(pill), "input not shown")
        assert not find(pid, CONSOLE)
        print("PASS configured orb opens input", flush=True)
    finally:
        close_fixture(pid, handle)
    os.environ.pop("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS")
    # A legacy P22d profile may explicitly disable images. Seed only in this sandbox.
    profile = json.loads(cfg.read_text(encoding="utf-8"))
    profile.update(supports_vision=False, future_field="keep")
    cfg.write_text(json.dumps(profile),encoding="utf-8")
    prior = dict(control_mode="auto",wechat_mode="readonly",browser_mode="user_edge",future_field="keep")
    prefs.write_text(json.dumps(prior),encoding="utf-8")
    before = hashlib.sha256(cfg.read_bytes()).digest()
    handle, pid = launch(exe)
    try:
        wait(lambda: find(pid, ORB), "configured launch missing orb")
        for _ in range(25):
            assert not find(pid, CONSOLE)
            time.sleep(.1)
        click_orb(pid)
        wait(lambda: (pill := find(pid, PILL)) and gui.IsWindowVisible(pill), "configured input missing")
        assert not find(pid, CONSOLE) and before == hashlib.sha256(cfg.read_bytes()).digest()
        assert catalog.read_bytes() == initial
        actual = json.loads(prefs.read_text(encoding="utf-8"))
        assert all(actual[k] == value for k,value in prior.items())
        print("PASS legacy configured launch preserves profile, preferences and catalog", flush=True)
    finally:
        close_fixture(pid, handle)


def close_fixture(pid, handle):
    if win32event.WaitForSingleObject(handle, 0) != 0:
        for kind in [CONSOLE, ORB]:
            if hwnd := find(pid, kind):
                gui.PostMessage(hwnd, wc.WM_CLOSE, 0, 0)
    exited(handle)


def main(temp, source, archive):
    exe = temp / "试用 BobPilot" / "bob-pilot.exe"
    with zipfile.ZipFile(archive) as package:
        assert package.namelist() == ["bob-pilot.exe", "初次使用.txt"]
        assert "稍后设置" in package.read("初次使用.txt").decode("utf-8-sig")
        package.extractall(exe.parent)
    assert exe.read_bytes() == source.read_bytes()
    print("PASS extracted ZIP with matching EXE and guide", flush=True)
    for name in list(os.environ):
        if name.upper().endswith("_API_KEY") or name.upper().startswith(("BOB_PILOT_", "WEBVIEW2_", "BP_TEST_")):
            del os.environ[name]
    local = temp / "Local"
    local.mkdir()
    root = local / "bob-pilot"
    os.environ["LOCALAPPDATA"] = str(local)
    os.environ["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = (
        "--remote-debugging-port=0 --remote-debugging-address=127.0.0.1 --disable-background-networking")
    tag = source.stem.removeprefix("bob-pilot-").removesuffix("-preview")
    simulate(exe, root, "P" + tag[1:] if source.stem.endswith("-preview") else "")
    assert set(p.name for p in exe.parent.iterdir()) == {"bob-pilot.exe", "初次使用.txt"}
    print("PASS no profile files in distribution folder", flush=True)
    # Repeat first launch without WebView instrumentation.
    empty = temp / "Clean"
    empty.mkdir()
    os.environ["LOCALAPPDATA"] = str(empty)
    standalone = temp / "Single EXE"
    standalone.mkdir()
    single = standalone / "bob-pilot.exe"
    single.write_bytes(exe.read_bytes())
    handle, pid = launch(single)
    try:
        wait(lambda: find(pid, ORB), "missing uninstrumented orb")
        window = wait(lambda: find(pid, CONSOLE), "missing uninstrumented setup")
        wait(lambda: gui.IsWindowVisible(window), "hidden setup")
        time.sleep(1.5)
        assert gui.IsWindowVisible(window) and not (empty / "bob-pilot" / "brain_config.json").exists()
        assert (empty / "bob-pilot" / "models.json").exists()
        assert list(standalone.iterdir()) == [single]
        print("PASS uninstrumented EXE alone creates catalog and shows native window", flush=True)
    finally:
        close_fixture(pid, handle)
    os.environ["BOB_PILOT_STATE_DIR"] = str(temp / "checks")
    for args in [["mcp", "--self-test"], ["doctor"], ["hud", "--smoke-exit-ms", "400"]]:
        result = subprocess.run([str(exe), *args], capture_output=True, timeout=25)
        assert result.returncode == 0
        if args[0] == "mcp":
            assert json.loads(result.stdout)["tool_count"] == 28
        assert not (temp / "checks" / "models.json").exists()
        print("PASS", *args, flush=True)


if __name__ == "__main__":
    paths = pack.trial_paths()
    with tempfile.TemporaryDirectory(prefix="bob-onboarding-", ignore_cleanup_errors=True) as td:
        main(Path(td), *paths)
