# BobPilot — 需求池（todo.md）

> 当前活动状态只看 [docs/CURRENT_STAGE.md](docs/CURRENT_STAGE.md)。

## P22d 独立版首次运行引导（已发布）

- [x] 单 EXE 首次生成基础 models.json 并引导设置。跳过后直接进入桌宠，不反复弹窗。小球静止，中心点缓慢明暗变化，点击可补填。[隔离验证](docs/evidence/2026-12-23-onboarding.md)。
- [x] [P22d 正式包](docs/evidence/2026-12-23-onboarding.md#release)已完成解压、单文件启动、跳过、保存与再次启动验证。分发与稳定安装同版，原候选留存于回滚归档。

## P22c.1 外观修正

- [x] 高级设置缩放边缘跟随深浅主题，任务栏图标去除圆底，箭头与左上圆点对齐。[正式分发与验证](docs/evidence/2026-12-23-console-frame.md)。

## P22c 正式版与鼠标归位

- [x] [正式分发](docs/evidence/2026-12-23-p22c.md#p22c-release)。P21 至 P22c 随单 EXE 发布，稳定安装、分发文件和离线包内 EXE 均与候选一致。真人语音与延迟优化留给 P13 专项。

- [x] 一段连续物理操作共享一个起点，点击、拖拽、滚动、批动作与任务栏回退完成后安全归还。用户挪动、暂停或急停时不抢回。[候选验证](docs/evidence/2026-12-23-p22c.md)。

## P22b 桌宠截图与登录接力

- [x] 移除截屏排除及旧开关。浮球左上角和右键菜单可最小化，任务栏还原。
- [x] 登录时手动选择「我来登录」或「不用登录」，支持点按、文字和最终语音指令继续。真实网站和真人录音仍按 P10 / P13 单独验收。[候选验证](docs/evidence/2026-12-23-p22b.md)。

## P22 候选验证

[16 项验收清单与复现](docs/evidence/2026-12-23-p22.md)。已完成的部分列在各项说明中，仍有外部依赖的条目保留未勾选。本轮改动随 P22c 发布。

## P21 候选验证

- [x] [候选证据与复现](docs/evidence/2026-12-22-p21.md)。208 项离线测试、19 组回归及隔离 HUD 快捷键冲突、注销恢复、截屏偏好兼容和圆角像素检查。本轮改动随 P22c 发布。
- [x] P10 / P18　临时桌面 Excel 逐格确认 33 格，保留 3 处编辑，切表与同名工作簿保护，独立重开。合成弹窗接力、敏感框零读值、提交不重放。
- [x] P11　Terra 和 Sol 线上 Responses SSE 各两轮合成图定位与工具结果接续，未点击真实桌面。
- [x] P13 / P19　两通道短悬停、冷启动和复用对照，限定握手重试，末轮 12/12 终稿。首字仍未达 500 ms。
- [x] P15 / P20　WPF 与网页列表各 60 项复核。在个人 Edge 新建金山表格，写入公开人口数据并制图，修正剪贴板误报，刷新后名称框批读验证 20 年原值和计算结果。

## 可选真机外设与生态联调
- [ ] Even Realities G2 仍需手机 Even Hub、镜腿审批、急停及阵列麦克风联调。P22 仅验证宿主可读三行状态，无远端放行。
- [ ] 真人麦克风与转写联调，单独授权录音后最后执行。合成通道见 P22。
- [x] 核实 OpenAI 账号可见模型并做真实推理。4 条在册线路可调用，赠金归属仍需独立账单凭据。
- [ ] 待 Bob 主工程 WP-E4 客户端及传输适配就绪后接入 1/X。P22 已验证 stdio 契约和副作用提示。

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
- [ ] **P7 Phase 2.5**　Gemini Live 单轮音频收发和有序取消见 P22。还需实时外放、真人打断和 HUD 交接，不替换既有 PTT。
- [x] **P7 Phase 3（纯 Rust 原生 CDP 后台网页桥）**：在单二进制内直连本机 9222 CDP，实现零 Python 后台网页快读与交互（`rust/src/cdp.rs`，已交付）

## P8.3b 已完成（`BP-D-018` · [验收记录](docs/evidence/2026-12-21-p8-3b-verification.md)）
- [x] 为桌面与后台 CDP 执行工具补齐统一 `execution_status` 五档回执字段（`confirmed` / `dispatched` / `partially_dispatched` / `not_executed` / `failed`），保持兼容 `ok`/`status`
- [x] 在 `rust/src/uia_html.rs` 缓存并检测 `UIA_IsPasswordPropertyId`（`CachedIsPassword`），密码控件彻底抹除名称与值；并对 `desktop_batch` / `sheet_*` 回执统一经 `sanitize_text` 脱敏
- [x] 将 `pilot_doctor` 升级为结构化能力矩阵（`capabilities`: `cdp_work_edge_ready`、`uia_available`、`voice_backend`、`elevation_uipi`、`known_boundaries`）
- [x] 更新 `plugins/deepseek-harness/mcp-snippet.json` 与 `plugins/deepseek-harness/README.md` 为纯 Rust 单二进制 `bob-pilot.exe mcp`（28 工具 + `connect --json` 自描述契约）

## HUD、P8.3c 至 P8.6 与 P9 首批改进（[验收记录](docs/evidence/2026-12-21-p8-followup-verification.md)）

- [x] 修复原生输入区重复叠色，同步唤起、聚焦与淡出，早期保护计数已由 P22b 移除。
- [x] P8.3c 在局部放大镜中接入本地 WinRT OCR，加入中文包探测与实时档 SSE 进度。
- [x] P8.4 表格及普通文本读回复核、剪贴板新鲜度、批任务剩余步骤续做与重复写入保护。
- [x] P8.5 固定离线回归脚本，指定用例缺失或失败即退出非零。
- [x] P8.6 纯 Rust 配方校验与重放，隔离工作 Edge 四步联调通过。
- [x] P9 首批交付按次语音打断、迟到转写隔离、实时改口与局部变化图。
- [ ] 双屏最终观感待人眼确认。P22 通过 125% / 150% 往返，透明角测试通过。P22b 已取消截屏排除。
- [ ] 补真人按键与礼让、语音体验。P22 复测冲突及纯鼠标模式，不代替真人接管。

## P9 桌宠与连接反馈（[本机验收](docs/evidence/2026-12-21-p9-hud-and-provider-checks.md)）

- [x] 默认截出输入文字，静音再次点击取消，语音错误给出可操作提示。
- [x] 桌宠单实例、WebView2 设置窗口归属及独立窗口图标。
- [x] 统一模型预览和请求，检查旧档位、凭据隔离和 4 个模型错误场景。
- [x] 普通网页动作绑定观察目标，表格写入检查文档与剪贴板，未解决的工具错误不报完成。
- [x] 按授权范围复核 OpenAI、DeepSeek 账号可用性和 Gemini 语音，服务失败及准确率见 P22。

## P10 人机协同与输入安全加固（`BP-D-021` · [本地与隔离验收](docs/evidence/2026-12-21-p10-hitl-and-hotkey-verification.md)已通过，实机终验待办）

- [x] **热键与控制台隔离（P0）**：`hud` 模式脱离共享控制台（`FreeConsole` / `SetConsoleCtrlHandler`）并将 `scripts/launch-hud-rs.ps1` 改为独立进程拉起，阻断 `CTRL_C_EVENT` / `CTRL_CLOSE_EVENT` 自杀链路。
- [x] **同批发键与收尾同步（P0）**：短组合键按下与逆序释放合并入同批 `SendInput`，按实际返回数量补偿释放确实按下未释放的键；退出前阻止新动作并等待在途输入片段释放完毕；补 `std::panic::set_hook` 最小崩溃面包屑，HUD 回调裸 `borrow_mut()` 收口为 `try_borrow_mut()`。
- [x] **热键目标与盲操护栏（P0）**：`desktop_hotkey` 禁止打向自身 `bob-pilot.exe` 或宿主控制台，保护 `alt+space`；非视觉模型（`vision: false`）禁止无 `hwnd` 盲发快捷键。
- [x] **后台并行与前台三档控制**：确保后台 CDP、只读采集、API 与推理期间移动鼠标绝不中断；前台物理写入区分临时礼让（松键保留上下文，未切窗停手 1–2s 礼貌接上）、主动暂停（冻结旧队列保留断点）、彻底停止（清空队列不自恢复）。
- [x] **防覆写双快照对账（`HUMAN_EDITED`）**：暂停瞬间丢弃未执行物理队列并拍轻量锚点（表单哈希 / TSV / UIA 或局部哈希）；恢复首步强制只读 Diff，给人工修改的字段与单元格贴 `HUMAN_EDITED` 锁（批填跳过、单步写拒覆写，仅显式覆盖放行）。
- [x] **弹窗/验证挂起与轻唤醒接力（`WAITING_FOR_HUMAN`）**：遇登录/验证码/模态框/必填报错封存主线断点；零 Token L0 哨兵检测解除且停手约 1.5s 后默认轻提示（可选 2s 倒计时自动接续且动鼠标退回手动）；接回先核验防重复提交；密码/验证码仅传 `human_step_completed: true` 绝不读明文。

- [ ] **P10 实机终验**　临时 Excel 与合成敏感弹窗已过。保留日常暂停、真人按住修饰键、语音纠偏、权限切换、实际登录和倒计时取消。

## P11 Responses 协议、视觉校正、浏览器硬约束与回复卡收口（`BP-D-023` · [本地验证](docs/evidence/2026-12-21-p11-responses-browser-reply-verification.md)已通过）

- [x] 正式接入 OpenAI `/v1/responses`（`gpt-6.1-terra` / `gpt-6.2-sol` / `gpt-6.3-astra`），探测同步走 `/responses`。
- [x] 校正 `MiniMax-M4` 与 `qwen3.8-flash` 视觉能力（保留既有纯文本配置），并同步全局 `unified_model_registry.json`。
- [x] `browser_mode` 执行层硬约束（`user_edge` 禁 `web_bg_*`/`recipe_replay`，`cdp_edge` 禁 `browser_open_url`）+ 高级设置页控件。
- [x] HUD 回复卡双层 SDF 抗锯齿透明圆角 + WinHTTP 与工具失败脱敏原因直显。
- [ ] **P11 实机终验**　回复卡双屏四角穿透通过。保留真人观感确认。

## AF-01 自助接入与个人目录

- [x] 复核[AF-01](docs/evidence/2026-12-22-af01.md#af-01c)的主机接入和个人目录维护流程。保留现有 28 工具与本地安全门禁。

## P12 新工具引导向导与屏幕指向问答

- [x] **P12e 控件超时回执候选**。同一窗口截图进入最终视觉请求后提示可见范围，保留未恢复读错误、写失败及权限拒绝。[离线证据](docs/evidence/2026-12-22-p12e.md)

- [x] **P12.1 单步指引候选**。带步骤的穿透浮签、控件或点位定位、模式保护，详见[使用与验收](docs/FEATURES.md#p12)。
- [x] **P12.2 指向问答候选**。快捷键、菜单点选与拖框、局部取景、无工具单轮回答。见[离线记录](docs/evidence/2026-12-22-p12.md)。
- [ ] **P12 实机终验**　双屏三级浮签、命中穿透、同名拒绝、原生悬浮菜单、取消和合成视觉问答已过。待授权真实应用超时范围、移动撤销、语音切换和真人单次代点。
- [x] **P12.3 多步向导候选**。框内点击或新目标稳定出现后重查并移框，逐步推进不调用模型。鼠标点「帮我点」授权当前一步，倒计时可撤销，语音不能代替确认。见[鼠标版回归](docs/evidence/2026-12-22-p12d.md)。
- [x] **深层菜单逐级带路候选**。宿主检索文档或模型提供具名路径，逐层重查可见 UIA 控件。见[验证及限制](docs/evidence/2026-12-22-p12c.md)。

## P14 Agent First、Human Second（BP-D-027）

- [x] P14.1–P14.5 通用候选实现与离线回归。面向不同窗口和软件，不固化应用名、图标或任务栏位置。见[接口与验收](docs/FEATURES.md#p14)。
- [x] P14 实机候选验证。在真实任务栏唤起最小化测试窗口，分别选取两张缩略图、核验点击计数并交还原窗；同名拒绝。见[任务栏记录](docs/evidence/2026-12-22-p14.md#live-taskbar)。
- [x] P14c 应用图标与交还。确认八点浅弧箭头的 11 种尺寸，验证分组转场、连续临时访问后自动交还及标题变化拒绝。自动隐藏和混合 DPI 已覆盖离线条件。见[候选复测](docs/evidence/2026-12-22-p14.md#p14c)。
- [ ] 跨应用终验。双屏切换、遮挡、归还及第三窗接管后拒绝抢回已过。待自动隐藏任务栏、更多渲染器、真实 HUD 输入前原窗交还和真人接管不抢焦点。

## P13 实时语音与任务纠偏

- [x] **P13.1 实时字幕候选**。独立选择转写通道，初版优先 Gemini，P13b 候选已改为 GPT 优先。见[中文识别、延迟与费用实测](docs/evidence/2026-12-22-p13.md)。
- [x] **P13.2 按住说话候选**。长按口述、松手提交、指向提问和取消保护。见[使用说明](docs/FEATURES.md#p13)。
- [x] **P13.3 任务纠偏候选**。本地检测到语音先暂停，临时字幕不能执行，纠偏后显式继续。
- [x] **P13b 候选**。悬停预热、按键并行准备、短时独占复用与切换隔离。见[中文时延与计费对照](docs/evidence/2026-12-22-p13b.md)。
- [ ] **P13 实机终验**　单网 36 次合成对照见 P22。待异网复验、真实麦克风、快捷键、在途纠偏及用户确认。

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
- [ ] P16/P17　双屏隔离测试已过，仍需自动隐藏、真实桌宠输入到三级菜单和真人接管全流程。[验收 A](docs/FEATURES.md#accept-window) / [D](docs/FEATURES.md#accept-coop)
- [x] P15/P18　按本轮指定范围，只在原公开人口表在线筛选、撤销、复原图表并刷新验证。未读真实业务文件，无独立证据不宣称提交成功。[验收 B](docs/FEATURES.md#accept-list) / [C](docs/FEATURES.md#accept-result)
- [ ] P19/P20　合成单网失败样本及轻量开销已记录。待真人麦克风、跨网络和长期冷启动统计。[验收 E](docs/FEATURES.md#accept-voice) / [共同验收](docs/FEATURES.md#accept-bench)
