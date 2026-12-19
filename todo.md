# BobPilot — 需求池（todo.md）

> 当前活动状态只看 [docs/CURRENT_STAGE.md](docs/CURRENT_STAGE.md)。

## 可选真机外设与生态联调
- [ ] Even Realities G2 手机 Even Hub `.ehpk` 桥接联调（HUD 审批 + 镜腿放行/急停 + 4-Mic 语音）
- [ ] 可选安装 `sounddevice` 接入真实麦克风与 OpenAI 流式 STT
- [ ] 显式提供 OpenAI API Key 执行只读 `/v1/models` 确认实际赠送额度可用模型
- [ ] 待 `bob-agent-next` `WP-E4` 纯 Rust MCP 客户端就绪后挂载 `bob-pilot` 为 Bob `1`/`X` 执行器官
