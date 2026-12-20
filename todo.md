# BobPilot — 需求池（todo.md）

> 当前活动状态只看 [docs/CURRENT_STAGE.md](docs/CURRENT_STAGE.md)。

## 可选真机外设与生态联调
- [ ] Even Realities G2 手机 Even Hub `.ehpk` 桥接联调（HUD 审批 + 镜腿放行/急停 + 4-Mic 语音）
- [ ] 可选安装 `sounddevice` 接入真实麦克风与 OpenAI 流式 STT
- [ ] 显式提供 OpenAI API Key 执行只读 `/v1/models` 确认实际赠送额度可用模型
- [ ] 待 `bob-agent-next` `WP-E4` 纯 Rust MCP 客户端就绪后挂载 `bob-pilot` 为 Bob `1`/`X` 执行器官

## P1 持续演进待办（源自 2026-12-20 竞品与代码审计）
- [x] 落实 `resource_mode`（`eco`/`balanced`/`live`）三档差异化调度（截图分辨率、最大步数、复核策略与软降级联动）
- [x] 将配方（`recipe_list` / `recipe_replay`）接入独立对话循环，实现高频任务 `$0` 提速
- [x] 独立对话多轮短期任务状态承接与 HITL 审批后原任务自动续跑
- [x] 桌面执行单写者锁（防止 UI 与 MCP 并发抢鼠标/窗口）
- [ ] 固化 10 个固定回归验收场景（覆盖网页、设置、微信只读、权限隔离、打断改口与配方复放）

## 下一阶段规划候选（待用户确认启动）
- [x] **微信交互分级开关 (`wechat_mode`)**：默认只读 (`readonly`) / 辅助输入不发送 (`draft_assist`) / 确认后交互 (`interactive_confirm`)，永久保持零 UIA/Hook/读库/轮询
- [x] **纯 Rust 单二进制 `bob-pilot.exe` Phase 1（P7）**：原生 Win32 透明球 HUD + 桌面执行 + SID Named Pipe 守护进程 + 19 工具 stdio MCP（1.47 MB，零 Python/WebView2 依赖）
- [x] **P7 Phase 2（纯 Rust 独立大脑与原生对话界面）**：修复圆球命中穿透/置顶 + 原生 Win32 单胶囊输入条/回复卡 + WinHTTP BYOK 大脑与有界 ReAct 循环（1.58 MB）
- [ ] **P7 Phase 2.5（Gemini 4 Live WebSocket 双向语音流）**：借鉴 DeskDive 帧合并与有序延迟取消，替代单向 PTT 录音转写
- [x] **P7 Phase 3（纯 Rust 原生 CDP 后台网页桥）**：在单二进制内直连本机 9222 CDP，实现零 Python 后台网页快读与交互（`rust/src/cdp.rs`，已交付）

## P8.3b 已完成（`BP-D-018` · [验收记录](docs/evidence/2026-12-21-p8-3b-verification.md)）
- [x] 为桌面与后台 CDP 执行工具补齐统一 `execution_status` 五档回执字段（`confirmed` / `dispatched` / `partially_dispatched` / `not_executed` / `failed`），保持兼容 `ok`/`status`
- [x] 在 `rust/src/uia_html.rs` 缓存并检测 `UIA_IsPasswordPropertyId`（`CachedIsPassword`），密码控件彻底抹除名称与值；并对 `desktop_batch` / `sheet_*` 回执统一经 `sanitize_text` 脱敏
- [x] 将 `pilot_doctor` 升级为结构化能力矩阵（`capabilities`: `cdp_work_edge_ready`、`uia_available`、`voice_backend`、`elevation_uipi`、`known_boundaries`）
- [x] 更新 `plugins/deepseek-harness/mcp-snippet.json` 与 `plugins/deepseek-harness/README.md` 为纯 Rust 单二进制 `bob-pilot.exe mcp`（28 工具 + `connect --json` 自描述契约）
