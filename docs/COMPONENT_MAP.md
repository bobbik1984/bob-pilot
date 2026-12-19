# BobPilot — 模块与代码地图（COMPONENT_MAP）

> 逻辑架构见 [ARCHITECTURE.md](ARCHITECTURE.md)；本表仅反映真实文件落点与实现状态。

| 路径 | 职责 | 当前状态 |
|---|---|---|
| `src/bob_pilot/__init__.py` | 包版本入口 | `implemented` |
| `src/bob_pilot/doctor.py` | 零依赖 Windows 环境探针（DPIv2、虚拟桌面、Edge/Chrome、CLI 与可选库） | `implemented` |
| `src/bob_pilot/security/policy.py` | 确定性四级 YAML `ActionGate`、IM 红线、隐私黑名单、`BudgetLedger` | `implemented` |
| `src/bob_pilot/security/audit.py` | 脱敏追加式 JSONL 审计日志（含 `strip_url_for_audit`） | `implemented` |
| `src/bob_pilot/host/safety.py` | `KillSwitch`、双击 `Esc` 检测、`WebFocusLock`、`DesktopFocusLock` | `implemented` |
| `src/bob_pilot/runtime/loop_breaker.py` | 状态指纹防死循环（`ESCALATE` / `HALT_STUCK` / `HALT_ABA_CYCLE`） | `implemented` |
| `src/bob_pilot/perception/browser_session.py` | 隔离持久化 Edge/Chrome Work Profile 与 HITL 状态机 | `implemented` |
| `src/bob_pilot/perception/hybrid_perceptor.py` | 压缩 AXTree/SoM、密码框脱敏、CAPTCHA 检测、按需 ROI、滑动窗口 | `implemented` |
| `src/bob_pilot/perception/wechat_copilot.py` | 零 UIA 进程外窗口捕获与隐私标记剪贴板草稿 | `implemented` |
| `src/bob_pilot/executor/web_executor.py` | 统一过门禁、实时 DOM 复核、目的地隐私复核与动作后校验执行器 | `implemented` |
| `src/bob_pilot/mcp_server/server.py` | stdio FastMCP Server（无公网端口，防自批确认与自重置急停） | `implemented` |
| `src/bob_pilot/router/__init__.py` | OpenAI 分层模型路由（P2 实现） | `stub` (P2) |
| `policies/default_policy.yaml` | `schema_version: 2` 安全策略、微信/飞书红线与预算限额 | `implemented` |
| `tests/test_*.py` | 6 套测试（探针、红队门禁、安全与防循环、真实 Edge E2E、MCP、微信 AST） | `implemented` |
| `docs/evidence/` | 脱敏验证证据 | `active` |
