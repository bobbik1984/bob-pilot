# BobPilot — 模块与代码地图（COMPONENT_MAP）

> 逻辑架构见 [ARCHITECTURE.md](ARCHITECTURE.md)；本表仅反映真实文件落点与实现状态。

| 路径 | 职责 | 当前状态 |
|---|---|---|
| `src/bob_pilot/__init__.py` | 包版本入口 | `implemented` |
| `src/bob_pilot/doctor.py` | 零依赖 Windows 环境探针（DPIv2、虚拟桌面、Edge/Chrome、CLI 与可选库） | `implemented` |
| `src/bob_pilot/cli.py` | 用户友好 CLI（`doctor` / `browser-open` / `wechat-check` / `feishu-status` / `recipe-list` / `budget-status` / `hitl-approve` / `hud-preview`） | `implemented` |
| `src/bob_pilot/security/policy.py` | 确定性四级 YAML `ActionGate`、IM 红线、隐私黑名单、`BudgetLedger`（跨进程锁 + 损坏 fail-closed） | `implemented` |
| `src/bob_pilot/security/audit.py` | 脱敏追加式 JSONL 审计日志（含 `strip_url_for_audit`） | `implemented` |
| `src/bob_pilot/host/safety.py` | `KillSwitch`、双击 `Esc`、`WebFocusLock`、`DesktopFocusLock`（64 位 HANDLE 安全探测） | `implemented` |
| `src/bob_pilot/host/voice_ptt.py` | 零独显 PTT 语音状态机（半双工 TTS 降敏 + 10s 自动休眠） | `implemented` |
| `src/bob_pilot/host/hud_bridge.py` | Even Realities G2 3 行 HUD 卡与认证审批/急停桥接 | `implemented` |
| `src/bob_pilot/runtime/loop_breaker.py` | 状态指纹防死循环（`ESCALATE` / `HALT_STUCK` / `HALT_ABA_CYCLE`） | `implemented` |
| `src/bob_pilot/runtime/recipes.py` | 敏感词与 Origin 强校验的 `$0` 配方存储与重放器 | `implemented` |
| `src/bob_pilot/router/model_router.py` | 多池智能路由（本地配方 / Antigravity Neon High / OpenAI `$100` / Codex MCP） | `implemented` |
| `src/bob_pilot/perception/browser_session.py` | 隔离持久化 Work Profile、HITL 私有单次 `resume_token` | `implemented` |
| `src/bob_pilot/perception/hybrid_perceptor.py` | 压缩 AXTree/SoM、密码框脱敏、CAPTCHA 检测、按需 ROI、滑动窗口 | `implemented` |
| `src/bob_pilot/perception/desktop_vision.py` | `dxcam`/`mss`/`ImageGrab` 降采样抓屏、`phash` 帧差分、WinRT CPU OCR、SoM 标注 | `implemented` |
| `src/bob_pilot/perception/wechat_copilot.py` | 零 UIA 进程外窗口捕获（含真实进程名校验）与隐私标记剪贴板草稿 | `implemented` |
| `src/bob_pilot/perception/feishu_connector.py` | 飞书官方 API/CLI 与网页版双轨适配器（区分 `api_credentials_ready`） | `implemented` |
| `src/bob_pilot/perception/shallow_uia.py` | 隔离浅层 UIA 子进程（反查真实 HWND 身份、`depth<=2`/`controls<=25`） | `implemented` |
| `src/bob_pilot/executor/web_executor.py` | 统一过门禁、实时 DOM 复核、目的地隐私复核、超时容错执行器 | `implemented` |
| `src/bob_pilot/mcp_server/server.py` | stdio FastMCP Server（15 个受控工具，无公网端口） | `implemented` |
| `policies/default_policy.yaml` | `schema_version: 2` 安全策略、微信/飞书红线与预算限额 | `implemented` |
| `tests/test_*.py` | 14 套测试（共 80 项） | `implemented` |
| `docs/evidence/` | 脱敏验证与实机验收证据 | `active` |
