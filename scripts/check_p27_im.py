"""Run via check-p26.py --p27 --p27-im --hud --quick. Synthetic local events only."""
import base64
import json
import os
import subprocess
import time
import win32con as wc
import win32gui as gui
import win32process as wp
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import ec, utils


def b64(data):
    return base64.b64encode(data).decode("ascii")


def exercise(exe, root, wait, inspect, choose, post, orb, pump, label, hw, pos):
    assert root.name.startswith("bp-watch-") and os.environ["BOB_PILOT_STATE_DIR"] == str(root)
    profile = root / "im-trust.json"
    assert not profile.exists()
    key = ec.generate_private_key(ec.SECP256R1())
    pt = key.public_key().public_numbers()
    route = dict(provider="fixture-one", tenant="lab", account="receiver", chat="one", sender="actor")
    rules = dict(version=1, route=route, allow=["status", "remind", "pause_watch"],
                 public_key=b64(pt.x.to_bytes(32,"big")+pt.y.to_bytes(32,"big")))

    def cli(cmd, packet=b"", expected=None):
        r = subprocess.run([exe, "im", cmd], input=packet, capture_output=True, timeout=6,
                           creationflags=subprocess.CREATE_NO_WINDOW)
        receipt = json.loads(r.stdout.decode("utf-8"))
        assert r.returncode == (0 if receipt["ok"] else 2)
        assert not any(v.encode() in r.stdout for v in ("fixture-one","fixture-two","actor","body","signature\":\""))
        if expected:
            assert receipt["status"] == expected, (expected,receipt.get("status"))
            print("PASS", expected,flush=True)
        return receipt

    def item(command, hits=0):
        menu=inspect(hits)
        idx=next(i for i in range(gui.GetMenuItemCount(menu)) if gui.GetMenuItemID(menu,i)==command)
        choose(menu,idx)
        pump(.25)

    def enable(approve):
        profile.write_text(json.dumps(rules), encoding="utf-8")
        item(21)
        dlg=wait("#32770")
        assert wp.GetWindowThreadProcessId(dlg)[1]==wp.GetWindowThreadProcessId(orb)[1]
        assert gui.GetDlgItem(dlg,6) and gui.GetDlgItem(dlg,7)
        post(dlg,wc.WM_COMMAND,6 if approve else 7,0)
        pump(.45)
        receipt=cli("session")
        assert receipt["ok"]==approve
        print("PASS local confirmation",approve,flush=True)
        return receipt.get("session")

    def packet(eid,cmd="status",**override):
        event=dict(version=1, session=session, route=route, event_id=eid,
                   issued_at=int(time.time()),kind="direct_text",command=cmd)
        event.update(override)
        body=json.dumps(event,separators=(",",":")).encode("utf-8")
        raw=key.sign(b"BobPilot.IM.v1\n"+body,ec.ECDSA(hashes.SHA256()))
        r,s=utils.decode_dss_signature(raw)
        return json.dumps(dict(body=b64(body),signature=b64(r.to_bytes(32,"big")+s.to_bytes(32,"big")))).encode("utf-8")

    cli("session",expected="inactive")
    enable(False)
    session=enable(True)
    original=packet("first")
    bad=json.loads(original)
    bad["body"]=b64(base64.b64decode(bad["body"]).replace(b"status",b"remind"))
    cli("submit",json.dumps(bad).encode("utf-8"),"unverified_signature")
    cli("submit",b"BOB STATUS","invalid_envelope")
    cli("submit",b"x"*4097,"invalid_envelope")
    for name in route:
        cli("submit",packet("other",route={**route,name:"other"}),"wrong_origin_or_kind")
    for kind in ("forward","quote","image","group","edit","self"):
        cli("submit",packet("other",kind=kind),"wrong_origin_or_kind")
    cli("submit",packet("other",issued_at=1),"stale_or_future")
    cli("submit",packet("other","run"),"invalid_envelope")
    cli("submit",packet("other",extra=True),"invalid_envelope")
    assert cli("submit",original,"watch_count")["watch_count"]==1
    cli("submit",original,"duplicate")
    cli("submit",packet("second","remind"),"rate_limited")
    pump(2.1)
    cli("submit",packet("second","remind"),"reminder_queued")
    pump(2.1)
    cli("submit",packet("third","pause_watch"),"pause_requested")
    pump(.9)
    label.configure(bg="#219c57")
    pump(1.6)
    item(21)  # verifies the paused watch still has zero changes, then revokes
    cli("submit",original,"inactive")
    route["provider"]="fixture-two"
    rules["allow"]=["status"]
    prev=session
    session=enable(True)
    assert session!=prev
    cli("submit",packet("old",session=prev),"wrong_origin_or_kind")
    cli("submit",packet("denied","remind"),"outside_scope")
    assert cli("submit",packet("first"),"watch_count")["execution_status"]=="confirmed"
    profile.write_text("{}",encoding="utf-8")
    pump(1.2)
    cli("session",expected="inactive")
    assert not (root/"im-session.json").exists()
    print("PASS profile revocation, two connectors, no automatic resume",flush=True)
    session=enable(True)
    item(9)
    cli("session",expected="inactive")
    print("PASS stop all revokes receiver",flush=True)
    assert not any(b"first" in p.read_bytes() for p in root.glob("*.log"))
