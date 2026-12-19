"""User-friendly CLI entrypoint for BobPilot (`python -X utf8 -m bob_pilot.cli`)."""

from __future__ import annotations

import argparse
import json
import sys

from bob_pilot.doctor import collect_environment_report, format_report


def main(argv: list[str] | None = None) -> int:
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")

    parser = argparse.ArgumentParser(prog="bob-pilot", description="BobPilot Windows Desktop Execution Organ CLI")
    sub = parser.add_subparsers(dest="command", required=True)

    p_doc = sub.add_parser("doctor", help="Run zero-dependency environment probe.")
    p_doc.add_argument("--json", action="store_true")

    p_br = sub.add_parser("browser-open", help="Open dedicated Edge/Chrome Work Profile for interactive login.")
    p_br.add_argument("--profile", default="work")
    p_br.add_argument("--url", default="https://example.com")
    p_br.add_argument("--timeout-ms", type=int, default=45000)

    p_wx = sub.add_parser("wechat-check", help="Test zero-UIA WeChat read-only capture & optional clipboard draft.")
    p_wx.add_argument("--stage-draft", default="", help="Optional draft text to place in privacy clipboard.")
    p_wx.add_argument("--wait-seconds", type=float, default=3.0, help="Countdown seconds to click WeChat foreground.")

    sub.add_parser("feishu-status", help="Show compliant Feishu dual-track channel status.")
    sub.add_parser("recipe-list", help="List saved $0 deterministic web recipes.")
    sub.add_parser("budget-status", help="Show current daily/monthly API budget ledger.")
    sub.add_parser("hitl-approve", help="Display pending HITL pause info and single-use local resume_token.")
    sub.add_parser("hud-preview", help="Preview a sample Even Realities G2 3-line HUD approval card.")
    p_ui = sub.add_parser("ui", help="Launch visible local desktop UI window (127.0.0.1 only).")
    p_ui.add_argument("--port", type=int, default=18790)
    p_ui.add_argument("--full", action="store_true", help="Open full dashboard/settings window instead of floating Atom Orb HUD.")
    p_ui.add_argument("--no-open", action="store_true")

    args = parser.parse_args(argv)

    # Keep `doctor` truly zero-dependency (lazy-import service only for other subcommands).
    if args.command == "doctor":
        rep = collect_environment_report()
        if args.json:
            print(json.dumps(rep.to_dict(), ensure_ascii=False, indent=2))
        else:
            print(format_report(rep))
        return 0

    if args.command == "ui":
        from bob_pilot.ui.server import serve_ui

        return serve_ui(port=args.port, open_window=not args.no_open, mode="full" if args.full else "hud")

    from bob_pilot.mcp_server.server import BobPilotMcpService

    svc = BobPilotMcpService()

    if args.command == "browser-open":
        print(f"正在打开专用工作浏览器 Profile='{args.profile}' -> {args.url}")
        print("说明：此目录与你日常 Edge 完全隔离，登录后 Cookie 会自动持久化保留。")
        try:
            res = svc.browser_open(
                profile_name=args.profile,
                url=args.url,
                headless=False,
                timeout_ms=args.timeout_ms,
            )
            print(json.dumps({"ok": res.get("ok"), "status": res.get("status"), "message": res.get("message")}, ensure_ascii=False))
            if res.get("status") == "timeout":
                print("提示：初始页面加载超时，但浏览器已保持打开；你可以直接在窗口中继续等待加载、输入网址或登录。")
            try:
                input("完成登录或查看后，在此按 Enter 安全关闭浏览器...")
            except EOFError:
                pass
        finally:
            svc.session.close()
        return 0

    if args.command == "wechat-check":
        wait_s = max(0.0, min(10.0, float(args.wait_seconds)))
        if wait_s > 0.0:
            print(f"请在 {wait_s:.1f} 秒内点击微信窗口将其置顶到前台...")
        res = svc.wechat_capture_readonly(window_title_hint="微信", wait_seconds=wait_s)
        print("微信只读检测结果:", json.dumps(res, ensure_ascii=False))
        if args.stage_draft:
            dr = svc.clipboard_stage_draft(text=args.stage_draft)
            print("剪贴板草稿结果:", json.dumps(dr, ensure_ascii=False))
        return 0

    if args.command == "feishu-status":
        print(json.dumps(svc.feishu_status(), ensure_ascii=False, indent=2))
        return 0

    if args.command == "recipe-list":
        print(json.dumps(svc.recipe_list(), ensure_ascii=False, indent=2))
        return 0

    if args.command == "budget-status":
        print(json.dumps(svc.budget_status(), ensure_ascii=False, indent=2))
        return 0

    if args.command == "hitl-approve":
        hitl_path = svc.state_root / "hitl_pending.json"
        if not hitl_path.exists():
            print("当前没有挂起等待人工接力的 HITL 任务。")
            return 0
        print(hitl_path.read_text(encoding="utf-8"))
        return 0

    if args.command == "hud-preview":
        from bob_pilot.host.hud_bridge import format_g2_hud_card

        card = format_g2_hud_card(
            title="[BobPilot 审批] RED",
            body="提交表单: 报销草稿确认",
            hint="轻触放行 | 双击急停",
            approval_id="appr-demo",
            severity="red",
        )
        print(card.to_text())
        return 0

    return 1


if __name__ == "__main__":
    raise SystemExit(main())
