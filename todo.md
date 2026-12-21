# BobPilot — 需求池（todo.md）

> 当前活动状态只看 [docs/CURRENT_STAGE.md](docs/CURRENT_STAGE.md)。

## 可选真机外设与生态联调
- [ ] Even Realities G2 手机 Even Hub `.ehpk` 桥接联调（HUD 审批 + 镜腿放行/急停 + 4-Mic 语音）
- [ ] 真实麦克风与转写通道联调（沿用 Rust 原生采集，无需安装 Python 录音依赖）
- [ ] 显式提供 OpenAI API Key 执行只读 `/v1/models` 确认实际赠送额度可用模型
- [ ] 待 `bob-agent-next` `WP-E4` 纯 Rust MCP 客户端就绪后挂载 `bob-pilot` 为 Bob `1`/`X` 执行器官

## P1 持续演进待办（源自 2026-12-20 竞品与代码审计）
- [x] 落实 `resource_mode`（`eco`/`balanced`/`live`）三档差异化调度（截图分辨率、最大步数、复核策略与软降级联动）
- [x] 将配方（`recipe_list` / `recipe_replay`）接入独立对话循环，实现高频任务 `$0` 提速
- [x] 独立对话多轮短期任务状态承接与 HITL 审批后原任务自动续跑
- [x] 桌面执行单写者锁（防止 UI 与 MCP 并发抢鼠标/窗口）
- [x] 固化 10 个固定回归验收场景（覆盖网页、设置、微信只读、权限隔离、打断改口与配方复放），本机离线 10/10 组通过，业务场景另验。

## 早期规划与可选联调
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

## HUD、P8.3c 至 P8.6 与 P9 首批改进（[验收记录](docs/evidence/2026-12-21-p8-followup-verification.md)）

- [x] 修复原生输入区重复叠色，同步唤起、聚焦与淡出，显示实际截屏保护数量。
- [x] P8.3c 在局部放大镜中接入本地 WinRT OCR，加入中文包探测与实时档 SSE 进度。
- [x] P8.4 表格及普通文本读回复核、剪贴板新鲜度、批任务剩余步骤续做与重复写入保护。
- [x] P8.5 固定离线回归脚本，指定用例缺失或失败即退出非零。
- [x] P8.6 纯 Rust 配方校验与重放，隔离工作 Edge 四步联调通过。
- [x] P9 首批交付按次语音打断、迟到转写隔离、实时改口与局部变化图。
- [ ] 真机复核跨屏缩放与最终显示观感。已验证默认截屏保留文字，显式开启隐身时本机 2/4。
- [ ] 用可丢弃的真实目标工作簿检验快捷键、格式变化、礼让暂停及续做。线上 SSE 与真实语音分别验收。

## P9 桌宠与连接反馈（[本机验收](docs/evidence/2026-12-21-p9-hud-and-provider-checks.md)）

- [x] 默认截出输入文字，静音再次点击取消，语音错误给出可操作提示。
- [x] 桌宠单实例、WebView2 设置窗口归属及独立窗口图标。
- [x] 统一模型预览和请求，检查旧档位、凭据隔离和 4 个模型错误场景。
- [x] 普通网页动作绑定观察目标，表格写入检查文档与剪贴板，未解决的工具错误不报完成。
- [ ] 真实账号授权和服务可用性由独立联调验收，保留原跨屏、语音和工作簿验收项。
