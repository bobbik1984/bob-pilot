# BobPilot — 关键决策记录（DECISIONS）

> 决策 ID 命名空间：`BP-D-###`。已接受决策如需调整，通过新增条目 `supersede`，不直接改写历史理由。

## BP-D-001：独立建库作为 Bob `0.1 - 1 - X` 外置桌面执行器官
- **状态**：Accepted（2026-12-19）
- **背景**：评估是否放入 `bob-bot`（`0.1`）或直接写入 `bob-agent-next`（`1`）。
- **结论**：独立创建 `bob-pilot` 仓库，作为遵循 `GENOME` 软骨协议的可插拔 Windows 桌面执行器官。
- **理由**：`bob-bot` 定位纯云端 VPS 网页助理，明确不做本地 PC 控制；`bob-agent-next` 为生产级纯 Rust 脑干，高频 GUI 自动化试错会引入不稳定性。独立建库既立即可用，又可通过标准 MCP 零重构并入 `1` / `X`。

## BP-D-002：轻量自研 Windows 执行微内核，而非整体 Fork 开源平替
- **状态**：Accepted（2026-12-19）
- **背景**：对比整体 Fork `Freefall`、`Opensky`、`Dive Makeup` 与轻量自研。
- **结论**：自研约 3,000 行核心 Windows 调度/验证/安全微内核，底层直接复用成熟原子库（`uiautomation`、Playwright/CDP、`dxcam`、WinRT OCR、MCP SDK），仅把 `Dive Makeup` 作为交互与 MCP 设计参照。
- **理由**：现有开源平替普遍以截图循环为中心、跨平台抽象导致 Windows 端是二等公民，且魔改维护与上游同步成本高于轻量自研。严禁参考依赖非公开 Skydive 协议的项目。

## BP-D-003：MVP 阶段采用 Python 3.11+（独立 UIA Worker 子进程）
- **状态**：Accepted（2026-12-19）
- **背景**：对比 C#/.NET 10 + WPF（COM/低内存最稳）与 Python（开发最快、AI/Playwright/MCP 生态齐全）。
- **结论**：MVP（P0–P4）采用 Python 3.11+，通过**独立 UIA Worker 子进程**隔离 COM 卡死风险；30 天跑顺成主力后，如追求极限 `< 80MB` 常驻内存与原生透明浮层，再评估把感知/浮层薄壳迁至 C# 或 Rust。
- **理由**：最大化前 4 周落地效率，同时吸收工程架构审查的关键防卡死防护。

## BP-D-004：合规三池额度路由（零 OAuth 抽取）
- **状态**：Accepted（2026-12-19）
- **背景**：用户同时拥有 OpenAI 每月赠送 `$100` API、Antigravity Ultra 100 订阅与 ChatGPT Pro 100 订阅。
- **结论**：运行时无人值守自动化 100% 走 OpenAI 官方 API（带本地日/月预算硬熔断）；Antigravity 与 ChatGPT Pro（`codex-cli`）仅通过官方客户端与标准本地 `127.0.0.1` Desktop MCP Server 协作。
- **理由**：彻底规避非官方 OAuth 抽取引发的封号与合规风险，同时保护 ChatGPT Pro / Codex 共享周额度不被高频视觉点击耗尽。
