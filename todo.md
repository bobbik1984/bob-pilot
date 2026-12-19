# BobPilot — 需求池（todo.md）

> 尚未进入当前施工合同的需求、待确认项与后续改进。当前活动任务只看 [docs/CURRENT_STAGE.md](docs/CURRENT_STAGE.md)。

## P0 待确认
- [ ] 创建 GitHub 远端私有仓库 `bob-pilot` 并绑定 `origin` 推送（可选：授权安装 `gh` CLI）
- [ ] 授权创建外部虚拟环境 `~/work/code/venvs/bob-pilot` 并安装 P1 核心依赖
- [ ] 确定首批优先适配与回归评测的 5 个高频 Windows 软件
- [ ] 在获得授权后只读核实 OpenAI `$100` API 账户实际可用模型与定价（`/v1/models`）
- [ ] （可选）1 天零开发验证：试用 Dive Makeup 的 `127.0.0.1` MCP 模式作为交互参照

## P1–P4 规划队列
- [ ] P1：DPIv2 坐标归一化模块与独立子进程 UIA Worker（含 `CacheRequest` 与超时自动重启）
- [ ] P1：Playwright 接管独立 Edge/Chrome Profile（支持放置第二虚拟桌面）
- [ ] P1：焦点锁校验（`GetForegroundWindow`）、低级键鼠让出钩子与双击 `Esc` 急停
- [ ] P2：`dxcam` DXGI Dirty Rects + WinRT CPU OCR + ROI 局部裁切与 SoM 标号
- [ ] P2：滑动窗口旧图剥离、分层模型路由与日/月预算硬熔断账本
- [ ] P2：状态指纹防死循环 + 动作后 150–250ms 局部差分校验
- [ ] P3：YAML Action Gate 确认浮层、草稿默认模式与敏感窗口/密码框脱敏
- [ ] P3：标准本地 Desktop MCP Server 并接入 Antigravity 与 Codex CLI
- [ ] P3：20 条 Prompt Injection 与高危动作红队回归集
- [ ] P4：高频任务配方（Recipe）录制与 `$0` 本地重放
- [ ] P4：Push-to-Talk 按键语音（Silero VAD CPU + 流式 STT + 10 秒 Follow-up 窗）
- [ ] P4：Even Realities G2 智能眼镜 HUD WebSocket 审批/进度/语音桥接（配合 `.ehpk`）
