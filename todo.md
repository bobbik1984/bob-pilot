# BobPilot — 需求池（todo.md）

> 当前活动状态只看 [docs/CURRENT_STAGE.md](docs/CURRENT_STAGE.md)。

## 可选真机外设与生态联调
- [ ] Even Realities G2 手机 Even Hub `.ehpk` 桥接联调（HUD 审批 + 镜腿放行/急停 + 4-Mic 语音）
- [ ] 可选安装 `sounddevice` 接入真实麦克风与 OpenAI 流式 STT
- [ ] 显式提供 OpenAI API Key 执行只读 `/v1/models` 确认实际赠送额度可用模型
- [ ] 待 `bob-agent-next` `WP-E4` 纯 Rust MCP 客户端就绪后挂载 `bob-pilot` 为 Bob `1`/`X` 执行器官

## P1 持续演进待办（源自 2026-12-20 竞品与代码审计）
- [ ] 落实 `resource_mode`（`eco`/`balanced`/`live`）三档差异化调度（截图分辨率、最大步数、复核策略与模型路由）
- [ ] 将配方（`recipe_list` / `recipe_replay` / `recipe_record`）接入独立对话循环，实现高频任务 `$0` 提速
- [ ] 独立对话多轮短期任务状态承接与 HITL 审批后原任务自动续跑
- [ ] 桌面执行单写者锁（防止 UI 与 MCP 并发抢鼠标/窗口）
- [ ] 固化 10 个固定回归验收场景（覆盖网页、设置、微信只读、权限隔离、打断改口与配方复放）
