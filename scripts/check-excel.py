"""Isolated real Excel + BobPilot stdio acceptance. No clipboard or global workbook attachment."""
import ctypes
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import win32com.client
import openpyxl


def run(exe):
    with tempfile.TemporaryDirectory(prefix="bp-sheet-") as tmp:
        root = Path(tmp)
        path = root / "PilotFixture.xlsx"
        (root / "hud_prefs.json").write_text(json.dumps({"control_mode": "copilot"}), encoding="utf-8")
        env = {k: os.environ[k] for k in ("TEMP", "TMP", "PATH", "WINDIR", "SYSTEMROOT")}
        env.update(LOCALAPPDATA=tmp, APPDATA=tmp, BOB_PILOT_STATE_DIR=tmp, HOME=tmp, USERPROFILE=tmp)
        p = subprocess.Popen([str(exe), "mcp"], cwd=tmp, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                             stderr=subprocess.DEVNULL, creationflags=subprocess.CREATE_NO_WINDOW, encoding="utf-8")
        sequence = 0

        def call(name, **args):
            nonlocal sequence
            sequence += 1
            request = dict(jsonrpc="2.0", id=sequence, method="tools/call",
                           params=dict(name="pilot_"+name, arguments=args))
            p.stdin.write(json.dumps(request)+"\n")
            p.stdin.flush()
            result = json.loads(p.stdout.readline())
            assert result["id"] == sequence
            v = json.loads(result["result"]["content"][0]["text"])
            print(name, {k:v[k] for k in ("ok","status","execution_status","channel","verified_count","handoff","skipped_human_edited") if k in v},flush=True)
            return v

        def idle():
            data = (ctypes.c_uint32 * 2)(8, 0)
            assert ctypes.windll.user32.GetLastInputInfo(ctypes.byref(data))
            if (ctypes.windll.kernel32.GetTickCount() - data[1]) & 0xffffffff < 3000:
                raise SystemExit("SKIP active user before Excel fixture")

        app = book = None
        try:
            idle()
            app = win32com.client.DispatchEx("Excel.Application")
            if app.Workbooks.Count:
                app = None
                raise SystemExit("SKIP nonempty instance")
            app.DisplayAlerts = False
            app.EnableEvents = False
            app.AutomationSecurity = 3
            book = app.Workbooks.Add(-4167)
            first = book.Worksheets(1)
            first.Name = "Work"
            other = book.Worksheets.Add(After=first)
            other.Name = "Other"
            first.Activate()
            first.Range("A1:F6").Value2 = tuple(tuple("v" + str(6*r+c) for c in range(6)) for r in range(6))
            first.Range("G1").Formula = "=1+2"
            first.Range("H1").NumberFormat = "0.00"
            first.Range("H1").Value2 = 3
            book.SaveAs(str(path), FileFormat=51)
            idle()
            app.Visible = True
            time.sleep(1)
            hwnd = app.ActiveWindow.Hwnd
            assert hwnd and hwnd == app.Hwnd

            def fill(addresses):
                return call("sheet_fill_cells", hwnd=hwnd, cells=[dict(cell=k, text="bp"+k) for k in addresses])

            addresses = [c+str(r) for r in range(1,7) for c in "ABCDEF"]
            # Simulate an unrelated physical writer in the isolated state root.
            # COM observation must neither contend with it nor use Ctrl+C.
            import msvcrt
            with (root/"desktop_writer.lock").open("w+b") as lock:
                lock.write(b"0")
                lock.seek(0)
                msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
                try:
                    v = call("sheet_read_tsv",hwnd=hwnd,range="A1:H6")
                finally:
                    lock.seek(0)
                    msvcrt.locking(lock.fileno(), msvcrt.LK_UNLCK, 1)
            assert v.get("channel") == "excel_native" and v["ok"] and "v35" in v["text"]
            assert v["action_facts"]["phase"] == "observed" and v["clipboard_changed"] is False
            assert v["action_facts"]["channel"] == "worksheet" and v["worksheet_ref"]
            assert v["range_proof"] == {"samples":2,"scope":"active_sheet","cells":48,"formula_cells":["G1"]}
            assert "=1+2" not in json.dumps(v)
            original_subject = v["subject_ref"]
            assert v["scope"] == "A1:H6" and v["evidence_kind"] == "cell_values"
            assert fill(["A1","G1"])["status"] == "denied" and first.Range("A1").Value2 == "v0"
            if ctypes.windll.user32.GetForegroundWindow()!=hwnd:
                idle()
                assert call("desktop_focus_window",hwnd=hwnd,taskbar_fallback=True)["ok"]
            assert fill(addresses[:12])["verified_count"] == 12
            assert call("modes",handoff="pause")["handoff"]=="Paused"
            first.Range("B3").Value2 = "manual1"
            first.Range("D5").Value2 = "manual2"
            first.Range("H1").NumberFormat = "0.000"
            other.Activate()
            assert call("modes",handoff="resume")["status"]=="target_changed"
            first.Activate()
            result = call("modes",handoff="resume")
            assert result["reconciliation"]["HUMAN_EDITED"]==3
            # Same worksheet title, different document. A new surface must not inherit permission.
            twin = app.Workbooks.Add(-4167)
            try:
                twin.Worksheets(1).Name = "Work"
                reply = call("sheet_fill_cells", hwnd=app.ActiveWindow.Hwnd,
                             cells=[dict(cell="A3", text="wrong")])
                assert not reply["ok"] and twin.Worksheets(1).Range("A3").Value2 is None
            finally:
                twin.Close(False)
            book.Activate()
            other.Activate()
            assert fill(addresses[12:])["status"]=="target_changed"
            first.Activate()
            first.Range("A3").Value2 = "late"
            result = fill(addresses[12:])
            assert result["verified_count"]==21 and result["skipped_human_edited"]==3
            assert fill(["B3"])["status"]=="HUMAN_EDITED"
            assert fill(["A1"])["status"]=="replay_blocked"
            assert fill(["X10"])["status"]=="anchor_unavailable"
            assert call("modes",handoff="stop")["ok"]
            assert fill(["H1"])["status"]=="cancelled"
            assert call("modes", handoff="new_task")["ok"]
            other.Activate()
            different = call("sheet_read_tsv", hwnd=hwnd, range="A1:H6")
            assert different["ok"] and different["subject_ref"] != original_subject
            first.Activate()
            book.Save()
            book.Close(False)
            book = None
            saved = openpyxl.load_workbook(path, data_only=False)
            try:
                for k in addresses:
                    assert saved["Work"][k].value == {"B3":"manual1","D5":"manual2","A3":"late"}.get(k,"bp"+k)
                    assert saved["Other"][k].value is None
                assert saved["Work"]["G1"].value=="=1+2"
                assert saved["Work"]["H1"].number_format=="0.000"
            finally:
                saved.close()
            print("PASS real Excel, 33/36 verified, 3 edits protected, tab switch, formatting, formula, stop, independent reopen")
        finally:
            p.stdin.close()
            if book is not None:
                book.Close(False)
            if app is not None and app.Workbooks.Count == 0:
                app.Quit()
            p.wait(timeout=6)


if __name__=="__main__":
    run(Path(sys.argv[1]).resolve(strict=True))
