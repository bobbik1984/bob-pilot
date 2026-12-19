# BobPilot — 需求池（todo.md）

> 尚未进入当前施工合同的需求、人工验收门与后续改进。当前活动任务只看 [docs/CURRENT_STAGE.md](docs/CURRENT_STAGE.md)。

## P1 人工验收门（进入 P2 前）
- [ ] 在 2–3 个真实常用网页后台验收专用 Work Profile 登录态复用与 HITL 挂起/Resume
- [ ] 前台打开真实微信 PC 4.0 验收 `pilot_wechat_capture_readonly` 与剪贴板草稿（0 崩溃 / 0 自动退出）
- [ ] 决定是否将 `bob-pilot` stdio MCP Server 写入 Antigravity / Codex 全局配置
- [ ] 授权安装 P2 依赖（`dxcam`、`imagehash`）并只读查询 OpenAI `/v1/models` 核实可用模型

## P2 排队（通用视觉兜底 + 飞书双轨 + 配方与预算路由）
- [ ] 加固 `default_foreground_probe`（真实 Win32 进程名与提权 token 探测，失败 fail-closed）
- [ ] `BudgetLedger` 默认落盘原子写与显式任务边界重置
- [ ] `wechat_copilot` 增加真实窗口进程名校验与遮挡检测
- [ ] `dxcam` DXGI Dirty Rects + WinRT CPU OCR + 通用 ROI/SoM 视觉兜底
- [ ] 飞书官方 OpenAPI / CLI 主轨与网页版辅轨
- [ ] 站点配方（Recipe）录制与 `$0` 本地重放
- [ ] OpenAI `$100` API 分层模型路由实测

## P3 排队（浅层 UIA + 语音 + Even G2）
- [ ] 浅层单点 UIA 辅助（禁整树遍历、禁微信/飞书）
- [ ] Push-to-Talk 按键语音（Silero VAD CPU + 流式 STT + 10 秒 Follow-up 窗）
- [ ] 接入 `bob-agent-next` 端侧 MCP 客户端与 Even Realities G2 HUD WebSocket 审批桥接
