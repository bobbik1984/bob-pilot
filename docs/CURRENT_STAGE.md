# BobPilot — 当前阶段与施工合同（CURRENT_STAGE）

> **当前阶段**：**P1 代码与离线/本地 E2E 已交付，等待人工真实验收门（Human Acceptance Gate）**
> **下一阶段**：P2 — 通用桌面视觉兜底（DXGI/OCR/ROI/SoM）+ 飞书双轨 + 配方重放 + OpenAI `$100` 分层路由

## 1. P1 已完成交付（2026-12-19，详见 [验证证据](evidence/2026-12-19-p1-autonomous-sprint-verification.md)）

- `[x]` `BP-D-005` 路线翻转归并（Web 优先 60% / 视觉兜底与微信只读 30% / 浅层 UIA 10%）、策略升级至 `schema_version: 2`
- `[x]` D1：`doctor.py` 扩展 Edge/Chrome 探测 + Playwright/Edge 持久化上下文冒烟通过
- `[x]` D2：`security/policy.py`（确定性 `ActionGate` + `BudgetLedger`）与 `security/audit.py`（秘密与 URL Query 脱敏 JSONL）
- `[x]` D3：`host/safety.py`（`KillSwitch`、双击 `Esc` 状态机、双轨 `WebFocusLock`/`DesktopFocusLock`）与 `runtime/loop_breaker.py`
- `[x]` D4–D5：`perception/browser_session.py`（隔离 Work Profile + HITL 挂起/Resume）、`perception/hybrid_perceptor.py`（压缩 AXTree/SoM + 密码脱敏 + 按需 ROI + 滑动窗口）、`executor/web_executor.py`
- `[x]` D6：`mcp_server/server.py`（stdio FastMCP Server，全工具过门禁与审计，禁调用方自批 `human_confirmed` 与自重置急停）
- `[x]` D7：`perception/wechat_copilot.py`（零 UIA 进程外窗口捕获 + 隐私标记剪贴板草稿）及 AST 不变量测试
- `[x]` Codex Astra 6.3 独立对抗审查（P0/P1 修复完成，待最终测试全绿与推送）

## 2. 人工验收门（仅需用户确认以下 4 项即可启动 P2）

- `[ ]` 在 2–3 个真实日常办公站点测试专用 Work Profile 首次登录与 HITL Resume
- `[ ]` 在前台打开真实微信 PC 4.0，实测 `pilot_wechat_capture_readonly` 与剪贴板草稿（0 崩溃 / 0 自动退出）
- `[ ]` 授权是否将 `bob-pilot` stdio MCP Server 登记进 Antigravity / Codex 全局配置
- `[ ]` 授权安装 P2 依赖（`dxcam`、`imagehash`）并只读查询 OpenAI `/v1/models` 核实可用模型

## 3. P2 顺延加固项（来自 Codex 审查）

- `[ ]` `default_foreground_probe` 补充真实 Win32 进程名与提权 token 探测（探测失败 fail-closed）
- `[ ]` `BudgetLedger` 默认落盘原子写与显式任务边界重置
- `[ ]` `wechat_copilot` 补充实际窗口进程名校验与遮挡检测
