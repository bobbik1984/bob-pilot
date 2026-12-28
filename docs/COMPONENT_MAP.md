# BobPilot — 模块与代码地图（COMPONENT_MAP）

> 逻辑架构见 [ARCHITECTURE.md](ARCHITECTURE.md)。本表反映真实文件落点与实现状态。当前主力为 **`rust/` 纯 Rust 单二进制 `bob-pilot.exe`**，版本见[当前正式基线](CURRENT_STAGE.md)。早期 `src/bob_pilot/` Python 原型仅作研究对照保留。

## 1. 纯 Rust 单二进制主力版（`rust/src/`）

| 路径 | 职责 | 当前状态 |
|---|---|---|
| `rust/src/brain/scope.rs`、`consent.rs`、`cdp/review.rs`、`hitl.rs` | 阅读来源、同意、文档绑定、逐项核对与同任务进度 | [范围与续做](ARCHITECTURE.md#rc-scoped-review) |
| `rust/src/brain/local_result/patch.rs`、`win32_desktop/session.rs` | 自绘区域前后证据与前台锁屏检查 | [RC5c 验证](evidence/2026-12-26-rc5.md) |
| `rust/src/win32_desktop/readback.rs`、`uia_html.rs`、`win32_desktop/excel.rs`、`cdp.rs` | 焦点控件、工作表及 DOM 读回，核对后续字段连续性 | [RC4](ARCHITECTURE.md#rc-verification) |
| `scripts/acceptance/rubric.py`、`audit_rubric.py`、`workflows.py`、`operate_workflows.py` | 评分契约与反例、独立检查、当前 Agent 操作本地合成页 | [验收分工](../scripts/acceptance/README.md#rubric-v2) |
| `rust/src/brain/allowance.rs`、`scripts/acceptance/run.py` | 限定模型的进程内请求预留与整套复测计量 | [复测约束](../scripts/acceptance/README.md) |
| `rust/src/brain/local_result.rs`、`brain/outcomes.rs`、`win32_desktop/navigation.rs` | 本地结果证据、后续窗口验证和借用归还 | [1.0 RC](ARCHITECTURE.md#rc-verification) |
| `rust/src/brain/delegate.rs`、`main.rs` | 单次问答指定本机已保存的模型引用，禁用备用路线并保留原有屏幕权限上限 | [验收说明](../scripts/acceptance/README.md) |
| `rust/src/brain/readback.rs`、`brain/checks.rs`、`brain/arithmetic.rs`、`ocr.rs` | 实际入模的全窗证据、动作与计划绑定、整数复算、局部文字框核对 | [确认依据](ARCHITECTURE.md#rc-verification) |
| `rust/src/brain/recovery.rs`、`brain/scope.rs` | 单次复查、来源限制、未决动作及归还条件 | [OF-04 / OF-05](ARCHITECTURE.md#outcome-recovery) |
| `rust/src/dispatch.rs`、`effects.rs`、`recipe.rs` | 共享前置检查、派发阶段、未决保护与归还证据 | OF-02 候选 |
| `rust/src/brain/checks.rs`、`brain/outcomes.rs`、`brain/readback.rs`、`cdp_effect.js` | [有序检查、观察引用、网页局部后态和证据缺口](ARCHITECTURE.md#outcome-evidence) | OF-03 候选 |
| `rust/src/brain/folio.rs`、`brain/evidence.rs`、`brain/unread.rs`、`mcp.rs`、`frames.rs` | 列表与详情核验、证据对账、密封断点、增量窗口图，见 [P36](ARCHITECTURE.md#p36) | 本机候选 |
| `rust/src/brain/unread/discovery.rs`、`brain/unread.rs` | 入口计数、限次列表翻页、跨页红标登记、逐会话完成率 | P35f 候选 |
| `rust/src/brain/evidence.rs`、`brain/unread.rs`、`brain/unread/fixture.rs` | 同帧正文复核、重复画面识别与核验统计，短标题由 `brain/short_heading.rs` 复核 | P34 候选 |
| `rust/src/brain/reading.rs`、`brain/connection.rs`、`brain.rs` | 批量采集、局部帧与上下文压缩、分段计时、单任务连接复用 | P33 候选 |
| `rust/src/brain/evidence.rs`、`brain/unread.rs`、`win32_desktop/observe.rs`、`win32_desktop.rs` | 悬停字形复核、标题恢复、正文跨页去重与滚动前复核 | P32d 候选 |
| `rust/src/consent/unread_apps.rs`、`consent/native.rs`、`local_seal.rs`、`brain/unread/retry.rs`、`console.rs` | 本机应用未读授权、加密、短期重试与撤销 | P32c 候选 |
| `rust/src/observation.rs`、`brain/checks.rs`、`brain/evidence.rs` | 两入口观察来源、独立版清单及补交引用 | P32 候选 |
| `rust/src/effects.rs`、`cdp.rs`、`brain.rs`、`mcp.rs`、`hud.rs` | 未决动作记录、表单重放拦截、本地核对 | P32 候选 |
| `rust/src/input_desktop.rs`、`input_guard.rs`、`win32_desktop.rs` | 会话级输入互斥、精确补偿与清理保护 | P32 候选 |
| `rust/src/message.rs`、`guidance/native.rs`、`brain/delegate.rs` | 消息裁切提示、局部关键帧、表情标注与按需问答 | P25 候选 |
| `rust/src/hud/history_card.rs`、`hud/debug_history.rs`、`hud/debug_history/vault.rs`、`hud.rs` | 单轮翻页、本机日历时间、索引检索、重启回看与完整回答加密 | P31 · 0.3.3 |
| `rust/src/hud/debug_history.rs`、`hud/debug_history/vault.rs`、`recall.rs`、`hud.rs`、`brain.rs`、`console.rs` | 本机加密记录、悬停回看、问答检索与只读追问、独立的诊断视图 | 0.3.2 |
| `rust/src/standby/im.rs`、`rust/src/standby/im/cng.rs`、`rust/src/standby/im/desktop.rs`、`rust/src/agent/im.md` | IM 来源与权限、组织签名验证、桌宠配对、本机投递及内嵌接入说明 | P27 候选 |
| `rust/src/standby.rs`、`standby/menu.rs`、`hud.rs`、`settings_panel.rs` | 会话观察、数字识别、原生启动和管理、待命通知 | P26 候选 |
| `scripts/check-p26.py` | Windows 合成窗口与资源测量 | P25–26 |
| `rust/src/intent.rs`、`intent/tests.rs` | 本地偏好、词片检索、纠正与有效期、离线场景对照 | P24 候选 |
| `rust/src/console.rs`、`console.html`、`mcp.rs` | 习惯管理与 `pilot_modes(intent_query)` 只读召回 | P24 候选 |
| rust/src/consent.rs、consent/native.rs、brain.rs | 桌宠授权范围、原生确认框、操作前复核、最小化窗口读取 | P23 候选 |
| scripts/check-p23.py、scripts/check-onboarding-trial.py | 模拟微信窗口及旧配置升级测试 | P23 |
| `rust/src/win32_desktop/excel.rs` | 当前窗口的 Excel COM、范围哈希、逐格读回与人工修改保护 | P21 |
| `rust/src/win32_desktop/frame.rs` | 短时同 EXE 进程，窗口内存取帧、区域读取与低质量 UIA 视觉回退 | P20b |
| `rust/src/traversal.rs`、`rust/src/cdp_list.js`、`rust/src/uia_html.rs` | 任务内列表范围和身份，后两者负责页面与窗口适配。JS 编入 EXE，由目标网页现有运行环境执行 | P20b |
| `rust/src/receipt.rs`、`rust/src/hitl.rs` | 批动作统计、前台保护、暂停范围、任务摘要与悬停提示 | P20b |
| `rust/src/win32_desktop/navigation.rs`、`navigation/taskbar.rs`、`navigation/search.rs` | 前台核验、任务栏与多屏分组、只读恢复、默认浏览器搜索窗口归属和临时交还 | P24 候选 |
| `rust/build.rs`、`rust/assets/bob-pilot.ico` | Windows MSVC 构建时写入应用图标资源。HUD 和设置窗共享资源。`scripts/pack-icon.ps1` 定义透明图标的对称轮廓并生成 ICO，`scripts/check-icon.ps1` 验证 EXE 嵌入资源并生成[尺寸预览](assets/bob-pilot-icon-transparent.png) | P20b |
| `rust/src/main.rs` | 单二进制 CLI 入口（`hud` / `console` / `mcp` / `init` / `install` / `connect` / `doctor` / `daemon` / `recipe` / `ask` / `status`） | `implemented` |
| `rust/src/voice.rs`、`speech.rs`、`speech/socket.rs`、`speech/session.rs`、`speech/bench.rs` | P13 WinMM 采集、WinHTTP 双通道、预热与单连接复用、字幕合并、对话控制与显式付费合成测试。HUD 和原生设置窗负责入口 | P20b |
| `rust/src/brain/readback.rs` | 对照窗口、进程与当轮请求中的图片，区分 UIA 超时回退和未恢复的读取失败 | P20b |
| `rust/src/guidance/route.rs`、`guidance/native/walk.rs` | P12d 名称匹配、稳定推进、菜单重查与单步协作。独立鼠标按钮见 `guidance/native/buttons.rs` | P20b |
| `rust/src/guidance.rs`、`guidance/native.rs` | P12 标注几何、穿透浮签、框选、窗口与敏感区域核对。HUD 在 `settings_panel.rs` 提供入口，`brain/delegate.rs` 处理无工具问答 | P20b |
| `rust/src/hud.rs` | 原生 Win32 旋转斐波那契原子球桌宠、亚像素抗锯齿胶囊与原生输入区分开绘制、分层窗口 SDF 圆角回复卡、纯黑白灰配色、实时纠偏与语音入口 | `implemented` |
| `rust/src/settings_panel.rs` | `256px` 宽纯黑白灰极简右键菜单（双缓冲 SDF 渲染、中文思考档位、直达原生高级设置窗口） | `implemented` |
| `rust/src/console/onboarding.rs`、`rust/src/console/onboarding.html` | 首次生成基础目录后按主力模型凭据状态显示引导，复用设置窗口，校验端点并回读保存结果。见[隔离验证](evidence/2026-12-23-onboarding.md) | P22d |
| `scripts/pack-onboarding-trial.py`、`scripts/check-onboarding-trial.py` | 仅打包选定的候选或正式 EXE 与使用说明。解压至临时目录，通过 Windows Shell 启动，验证桌宠和 WebView2。 | 开发夹具 |
| `rust/src/console.rs` + `rust/src/console.html` | 无边框 DPI 自适应 `960×840` 原生 Win32 + 内嵌 WebView2「高级设置」窗口（桌宠所属或独立启动、隔离 `console_webview_data`、回环 `127.0.0.1` + `Host` 校验 + 128-bit Token、纯黑白灰白领友好中文文案） | `implemented` |
| `rust/src/agent.rs`、`rust/src/agent/` | 随 EXE 查询的宪章、指南、能力与 MCP 只读资源 | `candidate` |
| `rust/src/model_catalog/personal.rs`、`rust/src/model_catalog/personal/` | AF-01 单条规范、校验、个人增量合并与回退 | `candidate` |
| `rust/src/model_catalog.rs`、`rust/src/model_catalog/subscription.rs`、`rust/src/models.default.json` | [运行时模型目录](model-catalog-schema.md)，本地优先、匿名订阅、按地址隔离的原子缓存、三跳迁移和最小兜底 | `implemented` |
| `rust/src/hud/login.rs`、`hitl.rs`、`brain.rs` | 登录选择、暂停、原目标复核与当轮对账上下文。鼠标验证见 `scripts/check-hud-handoff.py` | P22b |
| `rust/src/brain/accounts.rs` | 显式查询官方可见条目，按本地 ID 匹配，过滤未知部署，不作账单断言 | P22 |
| `rust/src/speech/dialog.rs` | 单轮音频管道，复用独立 WinHTTP 连接和限额检查，收到终态前不交付播放 | P22 |
| `rust/src/brain.rs` | 纯 WinHTTP BYOK 客户端、运行时目录快照与视觉权限、思考档位精准映射、缓存友好分段摘要、单任务限额、按供应商和来源隔离的手动连通性探测 | `implemented` |
| `rust/src/brain/delegate.rs` | 接收 MCP 单次文本委托，按独立版配置解析模型引用，检查授权和预算，收敛错误并记录用量 | `implemented` |
| `rust/src/mcp.rs` | **28 工具**原生 stdio JSON-RPC 2.0 MCP Server（含 `initialize.instructions`、`connect --json`、`mcp --self-test`、`pilot_doctor` 能力矩阵、`SKILL.md` 生成与 `duration_ms` 遥测） | `implemented` |
| `rust/src/input_guard.rs` | 在途输入计数、关闭屏障和短写逆序补偿 | `implemented` |
| `rust/src/brain/progress.rs` | 中英文进度提示与内部工具名分离 | 0.3.1 |
| `rust/src/brain/evidence.rs`、`rust/src/brain/unread.rs` | 有序回执、动态行定位与正文覆盖核对 | P30 |
| `rust/src/win32_desktop/observe.rs`、`scripts/check-p29.py --p30` | 局部稳定取图、点击前复核、变更拒绝回归 | P30 |
| `rust/src/diagnostics.rs`、`rust/src/settings_panel.rs` | 本地白名单报告与菜单入口 | P30 |
| `rust/src/win32_desktop/cooperate.rs`、`scripts/check-p29.py` | 单次借用、空闲间隔、后台列表滚动与临时窗口回归 | P29 候选 |
| `rust/src/brain/unread.rs`、`brain/unread/fixture.rs`、`consent/native.rs` | 独立版未读核对申请、结构化补充提案、一次性本机选择、单窗行范围和离线模拟 | P28h 候选 |
| `rust/src/hitl/read_resume.rs`、`brain/readback.rs`、`scripts/check-history-trial.py` | 桌宠单窗只读恢复、回答请求画面核实与模拟聊天夹具 | P28f 候选 |
| `rust/src/hitl.rs` | 任务级暂停锚点、字段保护、阻塞接力与倒计时策略，HUD 与 MCP 共用 | `implemented` |
| `rust/src/checkpoint.rs` | HUD 批任务剩余步骤、累计进度与窗口身份校验，仅驻内存 | `implemented` |
| `rust/src/frames.rs` | 同一轮视觉去重和带原图偏移的局部变化图 | `implemented` |
| `rust/src/ocr.rs` | Windows 本地 OCR、中文语言检测、超时及降级 | `implemented` |
| `rust/src/sse.rs` | SSE 跨包解码、分片工具参数校验与用量合并 | `implemented` |
| `rust/src/recipe.rs` | 本地 v1 配方校验、受控回放与逐步回执 | `implemented` |
| `scripts/regression-rs.ps1` | 14 组固定离线回归，缺项或失败时退出非零 | `implemented` |
| `rust/src/receipt.rs` | 独立版与 MCP 共用的五档 `execution_status`、批动作计数和嵌套文本脱敏 | `implemented` |
| `rust/src/win32_desktop/pointer.rs` | 一段物理操作内保存原点，核实接管状态后归还系统指针 | P22c |
| `rust/src/win32_desktop/cursor.rs` | 从应用图标提取中央箭头，按系统 DPI 生成预乘透明位图与热点 | `implemented` |
| `rust/src/win32_desktop.rs` | DPIv2 桌面捕获、ROI 差分、点击路径动画与穿透式操作标记、礼让等待、UIPI 检测、**L1 线上表格批读批填（`sheet_read_tsv`/`sheet_fill_cells`）**、`desktop_batch`、**L3 `desktop_zoom_crop`**、隐私剪贴板、无自动化标记浏览器启动 | `implemented` |
| `rust/src/uia_html.rs` | **L2 纯 Rust Win32 UIA 伪 HTML**（`windows 0.61.3` `CacheRequest`、`CachedIsPassword` 硬隐藏、500ms 硬超时、60s 慢窗口断路器、微信/飞书硬排除） | `implemented` |
| `rust/src/cdp.rs` | 零新 crate 回环 `127.0.0.1` RFC 6455 WebSocket + SHA-1 后台 CDP 网页桥（会话内绑定标签与控件、零抢鼠标、零抢焦点） | `implemented` |
| `rust/src/voice.rs` | 零新 crate `winmm.dll` 16kHz PCM16 录音 + RMS 静音取消与断句 + OpenAI Whisper / Gemini / `Win+H` 转写 | `implemented` |
| `rust/src/safety.rs` | `KillSwitch`（跨进程同步、MCP 禁 reset）、`DesktopWriterLock`、`ActionGate`（模式门禁、微信三档红线、隐私黑名单、快捷键拦截） | `implemented` |
| `rust/src/state.rs` | 状态目录、`HudPrefs`、`AuditLogger` 脱敏 JSONL、白名单环境变量引用（禁读 `.env`）、`AGENTS.md`、近期脱敏对话、`kb_lookup_projects` | `implemented` |
| `rust/src/ipc.rs` | SID 锁定 Windows Named Pipe 单实例守护进程（`runtime.lock`） | `implemented` |

## 2. 早期 Python 原型（Legacy Reference，`src/bob_pilot/`）

| 路径 | 职责 | 当前状态 |
|---|---|---|
| `src/bob_pilot/__init__.py` | 包版本入口 | `legacy` |
| `src/bob_pilot/doctor.py` | 零依赖 Windows 环境探针 | `legacy` |
| `src/bob_pilot/cli.py` | Python 版 CLI | `legacy` |
| `src/bob_pilot/security/policy.py` | YAML `ActionGate` 与 `BudgetLedger` | `legacy` |
| `src/bob_pilot/security/audit.py` | 脱敏 JSONL 审计日志 | `legacy` |
| `src/bob_pilot/host/safety.py` | `KillSwitch` 与焦点锁 | `legacy` |
| `src/bob_pilot/host/voice_ptt.py` | PTT 语音状态机 | `legacy` |
| `src/bob_pilot/host/hud_bridge.py` | Even Realities G2 HUD 桥接 | `legacy` |
| `src/bob_pilot/runtime/loop_breaker.py` | 状态指纹防死循环 | `legacy` |
| `src/bob_pilot/runtime/recipes.py` | `$0` 配方存储与重放器 | `legacy` |
| `src/bob_pilot/router/model_router.py` | 多池智能路由 | `legacy` |
| `src/bob_pilot/perception/browser_session.py` | Playwright Work Profile 会话 | `legacy` |
| `src/bob_pilot/perception/hybrid_perceptor.py` | 压缩 AXTree/SoM | `legacy` |
| `src/bob_pilot/perception/desktop_vision.py` | `dxcam`/`mss` 抓屏与 WinRT OCR | `legacy` |
| `src/bob_pilot/perception/wechat_copilot.py` | 零 UIA 微信只读捕获 | `legacy` |
| `src/bob_pilot/perception/feishu_connector.py` | 飞书双轨适配器 | `legacy` |
| `src/bob_pilot/perception/shallow_uia.py` | 隔离浅层 UIA 子进程 | `legacy` |
| `src/bob_pilot/executor/web_executor.py` | Playwright 网页执行器 | `legacy` |
| `src/bob_pilot/mcp_server/server.py` | FastMCP Server（已修 asyncio 线程隔离，不再作为主力入口） | `legacy` |
| `policies/default_policy.yaml` | 策略基线。硬禁集合与 `rust/src/safety.rs` 离线对照，运行时由 Rust 裁决 | `reference` |
| `tests/test_*.py` | Python 原型回归测试 | `legacy` |
| `docs/evidence/` | 脱敏验证与实机验收证据 | `active` |
