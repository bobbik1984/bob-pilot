# BobPilot — 当前阶段与施工合同（CURRENT_STAGE）

> **当前阶段**：**P0–P5 全部交付（独立可视化桌面前端 + 2026-12 最新模型 presets + Skydive 风格网页与桌面平滑光标 + 语义唤窗与微信看大图闭环 + WinRT 中文 OCR 与安全 Markdown 排版）**

## 1. 已完成里程碑

- `[x]` **P0**：建仓、PDLC 文档、GitHub 远端、`bob_pilot.doctor`
- `[x]` **P1**：`BP-D-005` 路线翻转、Playwright Work Profile 持久化、混合感知/HITL、确定性 `ActionGate` & 脱敏审计、双轨焦点锁 & 急停 & 防死循环、stdio FastMCP Server、零 UIA 微信副驾（实机验收通过）
- `[x]` **P2**：桌面视觉兜底、飞书双轨、`$0` 配方重放、多池路由、CLI、Antigravity/Codex 双端 MCP 接入（实机验证通过）
- `[x]` **P3**：跨进程预算文件锁、HITL 私有单次令牌、飞书凭据完整性校验、隔离浅层 UIA、零独显 PTT 语音状态机、Even G2 3 行 HUD 桥接
- `[x]` **P4**：
  - `router/brain_store.py`（BYOK 多大脑：OpenAI / Gemini / DeepSeek / Custom，防切服务商泄密，2026-12 最新模型 SSOT 预设 + Gemini `thought_signature` & DeepSeek `reasoning_content` 透传）
  - `runtime/agent_loop.py`（独立有界 ReAct 工具循环，每步过门禁与急停）
  - `ui/server.py` + `ui/static/index.html`（`127.0.0.1` 防 DNS Rebinding 可视化桌面窗口，CSS Variables 明暗主题、中英双语、微信截图拖拽框选裁图、插件配置复制、实时进度气泡）
  - `pilot_wechat_capture_readonly` 多模态 `FastMCP Image` 回传 + `pilot_wechat_crop_image` 独占保存
  - `scripts/launch-ui.ps1` + `plugins/deepseek-harness/` 插件接入指南
- `[x]` **P5**：
  - `executor/visual_cursor.py`（网页 Skydive 风格贝塞尔光标拖尾、点击波纹、`target="_blank"` 新标签页接管、正文 `<article>` 优先提取）
  - `executor/desktop_actuator.py`（纯 Win32 Per-Monitor-V2 DPI 语义找窗、自动唤起、平滑贝塞尔移动 + 穿透点击光环 + 焦点锁 + 人类抢控/Esc 急停）
  - `BP-D-007` 策略放行微信只读 `desktop_view_click` 看大图与 `desktop_press_escape` 关闭（仍严禁微信 UIA 与自动发消息）
  - `desktop_list_windows` / `desktop_focus_window` / `desktop_capture_window` / `desktop_zoom_crop` / `desktop_view_click` / `desktop_scroll` / `desktop_press_escape` 7 个新工具接入 MCP 与独立循环
  - WinRT OCR 优先 `zh-Hans-CN` + 默认折叠展示；纯 DOM 安全 Markdown 渲染（零 `innerHTML`）

## 2. 立即体验

```powershell
cd d:\Code\bob-pilot
.\scripts\launch-ui.ps1
```
