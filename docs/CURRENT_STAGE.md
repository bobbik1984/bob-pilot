# BobPilot — 当前阶段与施工合同（CURRENT_STAGE）

> **当前阶段**：**P0–P4 全部交付（独立可视化桌面前端 + BYOK 多大脑 + 微信多模态截图与框选裁图 + DSH / `bob-agent` 双模插件 + 92 项测试全绿）**

## 1. 已完成里程碑

- `[x]` **P0**：建仓、PDLC 文档、GitHub 远端、`bob_pilot.doctor`
- `[x]` **P1**：`BP-D-005` 路线翻转、Playwright Work Profile 持久化、混合感知/HITL、确定性 `ActionGate` & 脱敏审计、双轨焦点锁 & 急停 & 防死循环、stdio FastMCP Server、零 UIA 微信副驾（实机验收通过）
- `[x]` **P2**：桌面视觉兜底、飞书双轨、`$0` 配方重放、多池路由、CLI、Antigravity/Codex 双端 MCP 接入（实机验证通过）
- `[x]` **P3**：跨进程预算文件锁、HITL 私有单次令牌、飞书凭据完整性校验、隔离浅层 UIA、零独显 PTT 语音状态机、Even G2 3 行 HUD 桥接
- `[x]` **P4**：
  - `router/brain_store.py`（BYOK 多大脑：OpenAI / Gemini / DeepSeek / Custom，防切服务商泄密）
  - `runtime/agent_loop.py`（独立有界 ReAct 工具循环，每步过门禁与急停）
  - `ui/server.py` + `ui/static/index.html`（`127.0.0.1` 防 DNS Rebinding 可视化桌面窗口，CSS Variables 明暗主题、中英双语、微信截图拖拽框选裁图、插件配置复制）
  - `pilot_wechat_capture_readonly` 多模态 `FastMCP Image` 回传 + `pilot_wechat_crop_image` 独占保存（16 MCP 工具）
  - `scripts/launch-ui.ps1` + `plugins/deepseek-harness/` 插件接入指南
  - Gemini Neon 4 High P4 独立审查全部 P0/P1/P2 修复

## 2. 立即体验

```powershell
cd d:\Code\bob-pilot
.\scripts\launch-ui.ps1
```
