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

## P10 人机协同与输入安全加固（`BP-D-021` · [本地与隔离验收](docs/evidence/2026-12-21-p10-hitl-and-hotkey-verification.md)已通过，实机终验待办）

- [x] **热键与控制台隔离（P0）**：`hud` 模式脱离共享控制台（`FreeConsole` / `SetConsoleCtrlHandler`）并将 `scripts/launch-hud-rs.ps1` 改为独立进程拉起，阻断 `CTRL_C_EVENT` / `CTRL_CLOSE_EVENT` 自杀链路。
- [x] **同批发键与收尾同步（P0）**：短组合键按下与逆序释放合并入同批 `SendInput`，按实际返回数量补偿释放确实按下未释放的键；退出前阻止新动作并等待在途输入片段释放完毕；补 `std::panic::set_hook` 最小崩溃面包屑，HUD 回调裸 `borrow_mut()` 收口为 `try_borrow_mut()`。
- [x] **热键目标与盲操护栏（P0）**：`desktop_hotkey` 禁止打向自身 `bob-pilot.exe` 或宿主控制台，保护 `alt+space`；非视觉模型（`vision: false`）禁止无 `hwnd` 盲发快捷键。
- [x] **后台并行与前台三档控制**：确保后台 CDP、只读采集、API 与推理期间移动鼠标绝不中断；前台物理写入区分临时礼让（松键保留上下文，未切窗停手 1–2s 礼貌接上）、主动暂停（冻结旧队列保留断点）、彻底停止（清空队列不自恢复）。
- [x] **防覆写双快照对账（`HUMAN_EDITED`）**：暂停瞬间丢弃未执行物理队列并拍轻量锚点（表单哈希 / TSV / UIA 或局部哈希）；恢复首步强制只读 Diff，给人工修改的字段与单元格贴 `HUMAN_EDITED` 锁（批填跳过、单步写拒覆写，仅显式覆盖放行）。
- [x] **弹窗/验证挂起与轻唤醒接力（`WAITING_FOR_HUMAN`）**：遇登录/验证码/模态框/必填报错封存主线断点；零 Token L0 哨兵检测解除且停手约 1.5s 后默认轻提示（可选 2s 倒计时自动接续且动鼠标退回手动）；接回先核验防重复提交；密码/验证码仅传 `human_step_completed: true` 绝不读明文。

- [ ] **P10 实机终验**　用户确认后验证日常 HUD 的暂停、语音纠偏、热键冲突、按住修饰键及跨权限切窗。用非敏感工作簿验证 UIA 网格、人工改两格后的续填与不可读画布停写。实际登录及验证码均由用户完成，确认提示、自动倒计时取消和无重复提交。

## P11 Responses 协议、视觉校正、浏览器硬约束与回复卡收口（`BP-D-023` · [本地验证](docs/evidence/2026-12-21-p11-responses-browser-reply-verification.md)已通过）

- [x] 正式接入 OpenAI `/v1/responses`（`gpt-6.1-terra` / `gpt-6.2-sol` / `gpt-6.3-astra`），探测同步走 `/responses`。
- [x] 校正 `MiniMax-M4` 与 `qwen3.8-flash` 视觉能力（保留既有纯文本配置），并同步全局 `unified_model_registry.json`。
- [x] `browser_mode` 执行层硬约束（`user_edge` 禁 `web_bg_*`/`recipe_replay`，`cdp_edge` 禁 `browser_open_url`）+ 高级设置页控件。
- [x] HUD 回复卡双层 SDF 抗锯齿透明圆角 + WinHTTP 与工具失败脱敏原因直显。
- [ ] **P11 实机终验**　用户确认后复测 `gpt-6.1-terra` / `gpt-6.2-sol` 线上 Responses 连续工具调用与不同 DPI 下回复卡圆角观感。

## AF-01 自助接入与个人目录

- [ ] 复核[AF-01](docs/evidence/2026-12-22-af01.md#af-01c)的主机接入和个人目录维护流程。保留现有 28 工具与本地安全门禁。

## P12 新工具引导向导与屏幕指向问答

- [x] **P12e 控件超时回执候选**。同一窗口截图进入最终视觉请求后提示可见范围，保留未恢复读错误、写失败及权限拒绝。[离线证据](docs/evidence/2026-12-22-p12e.md)

- [x] **P12.1 单步指引候选**。带步骤的穿透浮签、控件或点位定位、模式保护，详见[使用与验收](docs/FEATURES.md#p12)。
- [x] **P12.2 指向问答候选**。快捷键、菜单点选与拖框、局部取景、无工具单轮回答。见[离线记录](docs/evidence/2026-12-22-p12.md)。
- [ ] **P12 实机终验**。复核实际应用控件超时后的截图范围，核对多屏、缩放、悬浮菜单、真实前台浮签穿透、同名项、按钮命中、移动撤销、语音切换、单次代点及经授权的视觉问答。
- [x] **P12.3 多步向导候选**。框内点击或新目标稳定出现后重查并移框，逐步推进不调用模型。鼠标点「帮我点」授权当前一步，倒计时可撤销，语音不能代替确认。见[鼠标版回归](docs/evidence/2026-12-22-p12d.md)。
- [x] **深层菜单逐级带路候选**。宿主检索文档或模型提供具名路径，逐层重查可见 UIA 控件。见[验证及限制](docs/evidence/2026-12-22-p12c.md)。

## P14 Agent First、Human Second（BP-D-027）

- [x] P14.1–P14.5 通用候选实现与离线回归。面向不同窗口和软件，不固化应用名、图标或任务栏位置。见[接口与验收](docs/FEATURES.md#p14)。
- [x] P14 实机候选验证。在真实任务栏唤起最小化测试窗口，分别选取两张缩略图、核验点击计数并交还原窗；同名拒绝。见[任务栏记录](docs/evidence/2026-12-22-p14.md#live-taskbar)。
- [x] P14c 应用图标与交还。确认八点浅弧箭头的 11 种尺寸，验证分组转场、连续临时访问后自动交还及标题变化拒绝。自动隐藏和混合 DPI 已覆盖离线条件。见[候选复测](docs/evidence/2026-12-22-p14.md#p14c)。
- [ ] 跨应用正式终验。实机验证任务栏自动隐藏、多屏缩放、不同渲染方式、HUD 输入前原窗交还、接管后不抢焦点。结果见[候选证据](docs/evidence/2026-12-22-p14.md)。

## P13 实时语音与任务纠偏

- [x] **P13.1 实时字幕候选**。独立选择转写通道，初版优先 Gemini，P13b 候选已改为 GPT 优先。见[中文识别、延迟与费用实测](docs/evidence/2026-12-22-p13.md)。
- [x] **P13.2 按住说话候选**。长按口述、松手提交、指向提问和取消保护。见[使用说明](docs/FEATURES.md#p13)。
- [x] **P13.3 任务纠偏候选**。本地检测到语音先暂停，临时字幕不能执行，纠偏后显式继续。
- [x] **P13b 候选**。悬停预热、按键并行准备、短时独占复用与切换隔离。见[中文时延与计费对照](docs/evidence/2026-12-22-p13b.md)。
- [ ] **P13 实机终验**。真实麦克风、快捷键、在途纠偏、[联网对照](docs/evidence/2026-12-22-p13b.md)中 5 次终稿超时与 2 次握手失败复查、跨网络延迟与用户确认。

## 办公任务可靠性（P20b 正式版）

参见[当前范围](docs/CURRENT_STAGE.md#p14d)和[验收证据](docs/evidence/2026-12-22-office-reliability.md)。以下勾选仅代表对应实现与具名夹具，正式分发和实机验收分开记录。

- [x] P16　窗口独立取帧、资源有界回收、恢复前核对身份和接管状态。完成百次对照与千次混合测试。
- [x] P15　网页与 UIA 共用列表进度。校验重叠、重排、同名、未知总数、动态新增及暂停重看。
- [x] P18　表格和批动作互斥计数，暂停保护与已发防重，本地表单提交和副本重开验证。
- [x] P17　HUD 悬停与 MCP 查询共用任务进度，严格指针归还条件，复测教学单步授权。
- [x] P17　操作标记改用图标中央小箭头，点击路径仅移动标记，保留系统指针与接管保护。用户选定慢速移动与八点点击反馈。
- [x] P19　新增语音纠偏口令、过期帧拒绝和取消保护。完成同网络双通道合成语音 36 次对照。
- [x] P20b　[正式分发](docs/evidence/2026-12-22-office-reliability.md#p20b-release)。圆点版、dist、稳定安装和离线包内的 EXE 哈希一致。
- [x] P20　增加离线回归组、临时列表窗口、回环网页与工作簿副本夹具。保留失败与未测记录。
- [ ] P16/P17　多屏、自动隐藏、真实桌宠输入到三级菜单与接管全路径，不抢回焦点。[验收 A](docs/FEATURES.md#accept-window) / [D](docs/FEATURES.md#accept-coop)
- [ ] P15/P18　授权后验证真实业务筛选、Excel 桌面续填及工作表同名切换。无独立提交证据继续只读复核。[验收 B](docs/FEATURES.md#accept-list) / [C](docs/FEATURES.md#accept-result)
- [ ] P19/P20　补真人麦克风、短悬停与跨网络对照，核查冷启动异常并补充实机记录。[验收 E](docs/FEATURES.md#accept-voice) / [共同验收](docs/FEATURES.md#accept-bench)
