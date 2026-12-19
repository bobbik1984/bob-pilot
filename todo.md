# BobPilot — 需求池（todo.md）

> 当前活动任务与实机体验清单只看 [docs/CURRENT_STAGE.md](docs/CURRENT_STAGE.md)。

## 待用户实机体验（可随时执行）
- [ ] 用 `python -X utf8 -m bob_pilot.cli browser-open --profile work --url <常用网址>` 体验隔离工作浏览器与登录态复用
- [ ] 前台打开真实微信 PC 4.0，运行 `python -X utf8 -m bob_pilot.cli wechat-check` 确认 0 崩溃 / 0 自动退出
- [ ] 重启/重载 Antigravity 或 Codex 后在对话中直接调用 `bob-pilot` MCP 工具

## P3 排队（浅层 UIA + 语音 + 加固 + Even G2）
- [ ] `BudgetLedger` 增加跨进程文件锁（并发 MCP 多进程安全）
- [ ] `dxcam` 多显示器坐标覆盖一致性归并与 `pilot_hitl_resume` 人工令牌校验
- [ ] `detect_feishu_channel` 区分“CLI/变量存在”与“已实际鉴权”
- [ ] 浅层单点 UIA 辅助（禁整树遍历、禁微信/飞书）
- [ ] Push-to-Talk 按键语音（Silero VAD CPU + 流式 STT + 10 秒 Follow-up 窗）
- [ ] 接入 `bob-agent-next` 端侧 MCP 客户端与 Even Realities G2 HUD WebSocket 审批桥接
