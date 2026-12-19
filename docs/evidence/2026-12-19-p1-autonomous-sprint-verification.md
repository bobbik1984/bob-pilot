# P1 自主冲刺验证证据（2026-12-19）

> 范围：`bob-pilot` P1 核心安全底盘、Web 原生主干（Playwright + Edge Work Profile）、stdio Desktop MCP Server 与零 UIA 微信只读副驾。

## 1. 运行环境

- OS：Windows 10（`dpi_v2_applied=True`）
- Python：`3.13.7`
- 浏览器：`msedge=OK`、`chrome=OK`
- 已装关键模块：`yaml, pydantic, uiautomation, win32gui, playwright, PIL, openai, mcp, onnxruntime`
- 本轮外部商业 API 消耗：**`$0.00`**

## 2. 已执行验证

- **D1 环境探针**：`PYTHONPATH=src python -X utf8 -m bob_pilot.doctor` → exit 0，确认 `msedge` / `chrome` 与 DPIv2 物理坐标可用。
- **全量回归与真实 Edge 本地 E2E**：`PYTHONPATH=src python -X utf8 -m unittest discover -s tests -v` → **`Ran 49 tests in 18.122s — OK`**：
  - `test_action_gate.py`：34 项（四级策略、未知动作 fail-closed、微信/飞书红线、隐私黑名单、反 Prompt Injection、日/月预算熔断、密钥与 URL Query 脱敏）
  - `test_safety_and_loops.py`：5 项（急停 `< 200ms`、双击 `Esc`、`WebFocusLock`、`DesktopFocusLock`、`StateLoopBreaker` 升级/熔断/`A->B->A`）
  - `test_web_e2e_local.py`：2 项真实 Playwright + Edge 本地 `127.0.0.1` HTTP 服务器 E2E（持久化 Cookie 跨重启复用、双 Profile 隔离、翻页、下载 CSV、密码框 `[REDACTED_PASSWORD]` 脱敏、注入防御、Red 提交挂起→Resume 确认、CAPTCHA 自动挂起→Resume）
  - `test_mcp_server.py`：2 项（FastMCP 服务构建、策略阻断、急停触发与拒绝 MCP 自行 reset、审计脱敏读取）
  - `test_wechat_copilot.py`：3 项（源码 AST 零 UIA/零注入校验、三项 Windows 剪贴板隐私标记写入逻辑、空草稿拒绝）
  - `test_doctor.py`：3 项

## 3. Codex Astra 6.3 独立对抗审查与修复

- 会话 ID：`01a28e4c-f411-77a2-ab19-d88eb18be252`（`gpt-6.3-astra`，只读审查，已修复全部 P0/P1 及 P2 #12）
- 已修复项：
  1. **P0** 移除 MCP `pilot_browser_act` 的调用方 `human_confirmed` 自批参数。
  2. **P0** `click_som` 与 `download_by_som` 改为基于实时 DOM 元素语义分级（拦截 `input[type=file]`、支付/结账/提交/发送/删除）。
  3. **P0** 禁止 MCP `pilot_kill_switch` 重置急停（仅保留本机人工重置）。
  4. **P1** `goto` / `click_som` / `type_som` 执行后重新校验目标页隐私黑名单。
  5. **P1** 执行前重新校验实时 DOM 元素唯一性与 `is_password` 状态，拒绝过期/重复 SoM ID。
  6. **P1** `wechat_capture_readonly` 改为对**实际匹配窗口标题**执行 `ActionGate` 校验后再抓图。
  7. **P1** 审计日志新增 `strip_url_for_audit`（剥离凭据/Query/Fragment）并移除原始网页标题记录。
  8. **P1** `_win32_clipboard_writer` 改为先注册并写入隐私标记再写文本，异常时 `EmptyClipboard()` 防止泄露明文。
  9. **P2** `type_som` 与 `click_som` 统一走 `_post_action_check`，同步处理 `HALT_STUCK`、`HALT_ABA_CYCLE` 与新出现的 CAPTCHA。
- **待后续阶段（P2/P3）加固**：`default_foreground_probe` 的进程名/提权 token 完整查询、`BudgetLedger` 默认落盘原子写与显式任务边界重置、微信窗口真实进程名校验与遮挡检测。

## 4. 未验范围（等待人工验收门）

- 真实个人日常办公站点（登录态持久性 + 真实滑块/验证码 HITL 接力）
- 真实微信 PC 4.0 前台窗口单帧截屏与剪贴板隐私标记实测
- 将 `bob-pilot` stdio MCP Server 正式写入 Antigravity / Codex 全局配置
- P2 依赖（`dxcam`、`imagehash`）安装与 OpenAI `/v1/models` 账户核实
