# BobPilot — 项目愿景（PROJECT_VISION）

> 修订：2026-12-19（立项基线）

## 1. 使命与痛点

OpenAI 推出的桌面实时操控方案（如 Skydive）交互体验惊艳，但采用全时音视频流直灌高阶模型，与 ChatGPT Work / Codex 共享周额度且消耗极快；同时社区涌现的开源平替（Freefall、Opensky、Dive Makeup 等）普遍面临截图循环延迟高、定位易飘易死循环、Windows 端不成熟、本地 VLM 依赖独显以及权限与 Prompt Injection 风险。

**BobPilot 的使命**：为**普通无独立显卡的 Windows 10/11 办公 PC（纯 CPU / 核显，8–16GB 内存）**提供一个轻量、低成本、准确、可审计且安全可控的桌面 GUI 执行器官，以极低 Token 成本实现逼近实时流体验的日常办公自动化。

## 2. 在 Bob `0.1 - 1 - X` 生态中的位置

- `bob-bot`（`0.1`）：云端轻装网页助理（专注单台 VPS Headless 浏览器与手机网页直控），不承担本地 PC 桌面控制。
- `bob-agent-next`（`1`）：纯 Rust 统一核心脑干（Brainstem），保持高稳定性与零外部重型试错依赖。
- **`bob-pilot`（本项目）**：独立演化的 **Windows 桌面执行器官（Organ）**：
  - **当下**：独立提供标准本地 `127.0.0.1` Desktop MCP Server 与 OpenAI 月度赠送 API 轻量运行时，直接服务于 Antigravity 与 Codex CLI。
  - **未来**：等 Bob `1` / `X` 的 MCP 客户端与跨端审批流就绪后，无需重构即可作为标准器官挂载，并预留薄 WebSocket 接口协同 Even Realities G2 等无感 HUD 穿戴设备。

## 3. 核心设计原则

1. **结构化优先（Structure-First）**：浏览器走 CDP/Playwright，标准桌面软件走 Windows UI Automation（UIA），视觉仅作为自绘/未知界面的兜底补位。
2. **滑动窗口与按需抓帧（Cost Discipline）**：拒绝全时视频流；只保留最近 1–2 张关键截图，旧图及时压缩为纯文本日志；用局部裁切（ROI）与低分辨率降 Token，而非仅靠 JPEG 压缩带宽。
3. **确定性人机门禁（Referee Isolation）**：屏幕/网页文本一律视作不可信数据，高危操作由本地确定性 YAML 策略引擎拦截确认，绝不由 LLM 自批。
4. **核显轻量化常驻（Zero-GPU Resident）**：严禁在普通办公本常驻本地 VLM 或大型 Whisper；目标空闲内存 `< 180MB`、空闲 CPU `< 2%`。
5. **合规多池路由（Compliance-First）**：独立 API 预算池跑高频自动化运行时；官方订阅（Antigravity / ChatGPT Pro）严格通过官方客户端或标准 MCP 合法协作。

## 4. 明确不做（Non-Goals）

- 不在普通 CPU/核显笔记本上运行本地视觉大模型（Local VLM）。
- 不整体 Fork 跨平台 Electron 开源平替仓并背负其历史架构包袱。
- 不绕过 Windows UAC / 管理员提权隔离、验证码或网站反自动化风控。
- 不提取、代理或复用 ChatGPT Pro / Antigravity 的非官方 OAuth 凭据作为第三方 API。
