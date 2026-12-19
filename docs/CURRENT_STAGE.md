# BobPilot — 当前阶段与施工合同（CURRENT_STAGE）

> **当前阶段**：**P2 代码交付 + Antigravity/Codex 双端 MCP 正式接入已完成（`68` 项全量回归验证中/收尾），等待用户实机体验验收**
> **下一阶段**：P3 — 浅层单点 UIA、PTT 按键语音、Bob `1`/`X` 挂载与 Even Realities G2 HUD 审批桥接

## 1. 已完成里程碑

- `[x]` **P0**：建仓、PDLC 文档、GitHub 远端绑定、`bob_pilot.doctor`
- `[x]` **P1**：`BP-D-005` 路线翻转、Playwright Work Profile 持久化、混合感知/HITL、确定性 `ActionGate` & 脱敏审计、双轨焦点锁 & 急停 & 防死循环、stdio FastMCP Server、零 UIA 微信副驾、Codex 独立审查 P0/P1 修复
- `[x]` **MCP 双端正式接入**：已写入 Antigravity 与 Codex CLI 全局配置（备份与 JSON/TOML 校验通过），真实子进程 `initialize` + `tools/list` 15 工具握手通过
- `[x]` **P2**：
  - 安装 `imagehash 5.0.3`、`dxcam 0.3.0`、`mss 10.2.0`
  - `perception/desktop_vision.py`（抓屏降采样 + `phash` 帧差分 + WinRT CPU OCR + SoM 标号）
  - `perception/feishu_connector.py`（飞书官方 API/CLI 主轨 + 网页版辅轨，禁桌面 GUI）
  - `runtime/recipes.py`（敏感词/Origin 强校验、`$0` 本地确定性配方重放）
  - `router/model_router.py`（优先 Antigravity Neon High + OpenAI `$100` 池硬熔断路由）
  - `cli.py`（友好命令行：`doctor` / `browser-open` / `wechat-check` / `feishu-status` / `recipe-list` / `budget-status`）
  - 双模型独立审查（Gemini Neon 4 High + Codex Astra 6.3）全部 P0/P1 修复

## 2. 等待你实机体验（随时可用）

- `[ ]` 运行 `python -X utf8 -m bob_pilot.cli browser-open --profile work --url https://你的常用后台`，确认登录态复用
- `[ ]` 前台打开真实微信 PC 4.0，运行 `python -X utf8 -m bob_pilot.cli wechat-check`，确认 0 崩溃 / 0 自动退出
- `[ ]` 重启/重载一次 Antigravity 或 Codex 会话后，即可直接对话调用 `bob-pilot` MCP 工具
