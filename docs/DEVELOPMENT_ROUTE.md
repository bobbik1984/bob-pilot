# BobPilot — 开发路线图（DEVELOPMENT_ROUTE）

> 修订：2026-12-19（按 `BP-D-005` 更新为三阶段重心：**60% Web 主干 / 30% 视觉兜底与降本 / 10% 浅层 UIA 与生态协同**）。当前活动任务只看 [CURRENT_STAGE.md](CURRENT_STAGE.md)。

| 阶段 | 投入占比 | 核心目标 | 关键交付 | Exit Gate |
|---|---:|---|---|---|
| **P0：立项与环境基线** | — | 建仓、文档对齐、零依赖探针、远端绑定 | 仓库骨架、PDLC 文档、`bob_pilot.doctor`、GitHub 远端、`uiautomation` 安装校验 | 已完成（待用户最终接受即可收口） |
| **P1：Web 原生主干 + 安全底盘 + MCP + 微信只读副驾（D1–D7）** | **60%** | 跑通最稳、最省额度、带统一门禁的 Web 执行核与微信零 UIA 副驾 | `BP-D-005` 归并、Playwright Work Profile 持久化会话与 HITL 挂起/Resume、压缩 AXTree/SoM + 按需 ROI、确定性 `ActionGate` & 预算账本 & JSONL 脱敏审计、双轨焦点锁 & 急停 & 防死循环、stdio Desktop MCP Server、微信进程外截屏/隐私剪贴板副驾 | 30+ 越权/注入红队用例 100% 拦截；急停 `< 200ms` 阻断；本地 E2E 持久化 Cookie 跨重启复用 & 双 Profile 隔离；微信副驾 AST 验证零 UIA/零注入；Codex 独立对抗审查通过 |
| **P2：通用桌面视觉兜底 + 飞书双轨 + 配方与预算路由** | **30%** | 覆盖任意陌生桌面软件并把高频工作流压至 `$0` | `dxcam` DXGI Dirty Rects + WinRT CPU OCR + ROI/SoM、受控物理键鼠、飞书官方 OpenAPI/CLI + 网页版双轨、站点配方录制与 `$0` 重放、OpenAI `$100` API 分层路由实测 | 1080p ROI OCR P95 `≤ 500ms`；常规任务均价 `≤ $0.03`；高频配方 `$0` 重放 |
| **P3：浅层 UIA + 按键语音 + Bob `1`/`X` & Even G2 HUD** | **10%** | 补齐边缘单点控件定位与随身无感审批体验 | 浅层单点 UIA 辅助（禁整树遍历）、PTT 语音（CPU Silero VAD + 流式 STT）、对接 `bob-agent-next` MCP 客户端与 Even Realities G2 WebSocket HUD 审批 | 连续 5 天日常实测成功率 `≥ 85%`；空闲 `RAM < 180MB`、`CPU < 2%`；Pro 周额度占用 `< 10%` |
