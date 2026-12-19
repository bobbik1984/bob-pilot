# BobPilot — 开发路线图（DEVELOPMENT_ROUTE）

> 修订：2026-12-19。本文件仅维护里程碑级阶段与 Exit Gate；当前施工任务只看 [CURRENT_STAGE.md](CURRENT_STAGE.md)。

| 阶段 | 周期参考 | 核心目标 | 关键交付 | Exit Gate |
|---|---|---|---|---|
| **P0：立项与环境基线** | 第 1 天 | 建仓、文档对齐、零依赖探针、参考基准调研 | 仓库骨架、PDLC 文档、`bob_pilot.doctor`、YAML 策略初稿、参考开源 MCP 实测、OpenAI 可用模型核对、首批 5 软件确认 | 本地 `doctor` 与 `unittest` 全绿；确定外部 venv 授权、远程 GitHub 绑定方式与首批 5 个目标软件 |
| **P1：确定性手脚（0 视觉模型）** | 第 1 周 | 打通无独显 Windows 毫秒级感知与安全执行地基 | DPIv2 坐标库、独立 UIA Worker 子进程、Playwright/CDP 独立 Profile、语义执行、焦点锁、急停与审计日志 | 记事本/Edge/资源管理器等 10 个固定任务零模型跑通；多屏缩放误差 `< 2px` |
| **P2：视觉补位与预算运行时** | 第 2 周 | 覆盖弱 UIA 界面并建立防爆成本的云端闭环 | `dxcam` Dirty Rects + WinRT OCR + ROI/SoM、滑动窗口旧图清理、OpenAI 分层路由与预算硬账本、状态指纹防死循环、动作后校验 | 20 个真实跨软件任务准确率 `≥ 90%`；常规任务均价 `≤ $0.03`；故障注入 100% 防死循环 |
| **P3：安全门禁与 MCP 器官化** | 第 3 周 | 焊死安全红线并正式对接 Antigravity / Codex | YAML Action Gate 确认浮层、草稿默认模式、敏感窗口与 `IsPassword` 脱敏、本地 `127.0.0.1` Desktop MCP Server | 20 条注入/高危红队用例 100% 拦截；Antigravity 与 Codex CLI 通过 MCP 稳定完成真实工作流 |
| **P4：体感丝滑与 Even G2 协同** | 第 4 周 | 提升日常顺手度并接通随身无感 HUD | 配方录制与 `$0` 重放、PTT 按键语音（Silero VAD CPU + 流式 STT + 10s 追问窗）、极简状态条、Even G2 WebSocket 审批桥接 | 连续 5 天真实办公实测 15 任务成功率 `≥ 85%`；空闲 `RAM < 180MB`、`CPU < 2%`；月折算 API `$65–$85`、Pro 周额度 `< 10%` |
