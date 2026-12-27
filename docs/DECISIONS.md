# BobPilot — 关键决策记录（DECISIONS）

> HUD 截图与登录接力以 BP-D-028 为准，旧版截屏隐身条目仅保留决策历史。

> 决策 ID 命名空间：`BP-D-###`。已接受决策如需调整，通过新增条目 `supersede`，不直接改写历史理由。

## BP-D-001：独立建库作为 Bob `0.1 - 1 - X` 外置桌面执行器官
- **状态**：Accepted（2026-12-19）
- **背景**：评估是否放入 `bob-bot`（`0.1`）或直接写入 `bob-agent-next`（`1`）。
- **结论**：独立创建 `bob-pilot` 仓库，作为遵循 `GENOME` 软骨协议的可插拔 Windows 桌面执行器官。
- **理由**：`bob-bot` 定位纯云端 VPS 网页助理，明确不做本地 PC 控制；`bob-agent-next` 为生产级纯 Rust 脑干，高频 GUI 自动化试错会引入不稳定性。独立建库既立即可用，又可通过标准 MCP 零重构并入 `1` / `X`。

## BP-D-002：轻量自研 Windows 执行微内核，而非整体 Fork 开源平替
- **状态**：Accepted（2026-12-19）
- **背景**：对比整体 Fork `Freefall`、`Opensky`、`Dive Makeup` 与轻量自研。
- **结论**：自研约 3,000 行核心 Windows 调度/验证/安全微内核，底层直接复用成熟原子库（`uiautomation`、Playwright/CDP、`dxcam`、WinRT OCR、MCP SDK），仅把 `Dive Makeup` 作为交互与 MCP 设计参照。
- **理由**：现有开源平替普遍以截图循环为中心、跨平台抽象导致 Windows 端是二等公民，且魔改维护与上游同步成本高于轻量自研。严禁参考依赖非公开 Skydive 协议的项目。

## BP-D-003：MVP 阶段采用 Python 3.11+（独立 UIA Worker 子进程）
- **状态**：Accepted（2026-12-19）
- **背景**：对比 C#/.NET 10 + WPF（COM/低内存最稳）与 Python（开发最快、AI/Playwright/MCP 生态齐全）。
- **结论**：MVP（P0–P4）采用 Python 3.11+，通过**独立 UIA Worker 子进程**隔离 COM 卡死风险；30 天跑顺成主力后，如追求极限 `< 80MB` 常驻内存与原生透明浮层，再评估把感知/浮层薄壳迁至 C# 或 Rust。
- **理由**：最大化前 4 周落地效率，同时吸收工程架构审查的关键防卡死防护。

## BP-D-004：合规三池额度路由（零 OAuth 抽取）
- **状态**：Accepted（2026-12-19）
- **背景**：用户同时拥有 OpenAI 每月赠送 `$100` API、Antigravity Ultra 100 订阅与 ChatGPT Pro 100 订阅。
- **结论**：运行时无人值守自动化 100% 走 OpenAI 官方 API（带本地日/月预算硬熔断）；Antigravity 与 ChatGPT Pro（`codex-cli`）仅通过官方客户端与标准本地 `127.0.0.1` Desktop MCP Server 协作。
- **理由**：彻底规避非官方 OAuth 抽取引发的封号与合规风险，同时保护 ChatGPT Pro / Codex 共享周额度不被高频视觉点击耗尽。

## BP-D-005：路线翻转——Web 原生优先（60%）+ 视觉兜底与微信零 UIA 副驾（30%）+ 浅层 UIA（10%）
- **状态**：Accepted（2026-12-19，三模型联审一致通过）
- **背景**：经用户校准真实需求并核查微信 PC 4.0 与飞书客户端风控后确认：Web 浏览（Edge/Chrome）是头号高频刚需；Word/PPT/Excel 交由文件/代码 Agent 直接处理无需 GUI 点击；微信 PC 4.0 重构渲染层，高频深度遍历 UIA 易崩溃或触发“环境异常/自动退出登录”；飞书客户端字节风控极严但官方 API/CLI 与网页版完善。
- **结论**：
  1. 彻底移除 Office GUI 点击路线，将重型 UIA Worker 主线降级为 **P3 浅层按需辅助（10%）**。
  2. **P1（60%）**聚焦 **Web 原生优先**（专用 Work Profile + `launch_persistent_context` + 压缩无障碍树/SoM + 按需局部裁图 + HITL 挂起/Resume）+ **统一确定性 Action Gate / 双轨焦点锁 / 急停** + **本地 stdio Desktop MCP Server** + **微信零 UIA 只读副驾**。
  3. **永久禁止**：微信 UIA 遍历、Hook/DLL 注入、读本地数据库、后台轮询、自动发消息；飞书桌面客户端 GUI 点击（飞书走官方 API/CLI 主轨 + 网页版辅轨）。
  4. **浏览器接管默认主线**：独立专用 Work Profile（不偷拷日常 Cookie、不争抢默认目录；应对 Chrome 136+ 禁用默认目录调试端口限制），遇到验证码/登录/敏感确认自动挂起交人工接力。
- **理由**：把 80% 工程投入压在最高频、最稳定、不抢鼠标、零封号风险的 Web 主干，从根源避免重复造低价值 UIA 轮子。

## BP-D-006：独立可视化桌面前端 + BYOK 多大脑配置 + DeepSeek Harness / PC `bob-agent` 双模插件
- **状态**：Accepted（2026-12-19）
- **背景**：普通用户不一定拥有 Antigravity 或 Codex，需要一个看得见、可独立运行、能自己选大脑（OpenAI / Gemini / DeepSeek / 兼容 API）的前端窗口，同时也可作为插件挂入 DeepSeek Harness (`dsh`) 或 PC 版 `bob-agent`。
- **结论**：
  1. 新增仅绑定 `127.0.0.1` 的离线轻量本地桌面 UI（`python -X utf8 -m bob_pilot.cli ui` / `scripts/launch-ui.ps1`，自动用 Edge `--app=` 无边框窗口打开）。
  2. 提供 `BrainConfigStore`（BYOK 多服务商预设，仅存本机状态目录、接口只返回掩码、切换服务商/Origin 自动清空旧 Key 防外泄）。
  3. 同步增强 `pilot_wechat_capture_readonly` 回传多模态 `FastMCP Image` + WinRT OCR，并新增 `pilot_wechat_crop_image` 内存框选裁图（全程零点击微信、零 UIA）。
  4. 提供 `plugins/deepseek-harness/` 标准 MCP 配置片段，直接兼容 DSH / PC `bob-agent` / Antigravity / Codex。

## BP-D-007：P5 通用桌面语义唤窗、高 DPI 平滑光标与微信只读查看大图放行
- **状态**：Accepted（2026-12-19，用户明确确认）
- **背景**：用户实测 OpenAI Skydive 操作微信无异常，且期望 BobPilot 具备“语义找窗自动唤起到前台 → 真人曲线平滑鼠标移动 + 点击光环 → 点开微信缩略图看高清大图 → 按 `Esc` 关闭 → 切回 BobPilot”的完整桌面体验，同时补齐安全 Markdown 渲染与 WinRT 中文 OCR。
- **结论**：
  1. 在 `policies/default_policy.yaml` 增加 `wechat_guardrails.allow_readonly_view_click: true`，仅放行**低频只读查看动作**（`desktop_view_click` 点开大图、`desktop_scroll`、`desktop_press_escape` 关闭预览器）。
  2. **继续永久禁止**：微信 UIA 遍历、Hook/DLL 注入、读内存/数据库、后台轮询、自动输入文字与自动发消息；隐私黑名单（微信支付/银行/密码管理器/`.env`）和飞书桌面客户端 GUI 仍保持硬拦截。
  3. 桌面鼠标操作采用 Per-Monitor-V2 DPI 物理坐标、贝塞尔曲线缓动轨迹、非激活穿透点击光环、点击前 `GetForegroundWindow()` 焦点锁以及**人类抢回控制权毫秒级急停**（鼠标偏移 `> 45px` 或按 `Esc` 立刻中止且零点击）。
  4. 新增纯 DOM 安全 Markdown 渲染器（零 `innerHTML`）与 WinRT OCR `zh-Hans-CN` 优先识别 + 默认折叠展示。

## BP-D-008：P6 独立旋转原子球悬浮桌宠 HUD（Siri 式拉长单条回复 + 截屏隐身）
- **状态**：Accepted（2026-12-19，用户明确确认）
- **背景**：大聊天窗口在桌面执行时容易遮挡画面并与目标软件争抢焦点；用户希望先独立跑通“旋转原子球 + 下方输入框 + 回复时向下拉长浮空卡”的 Siri/桌宠形态，平时不绑定 `bob-agent`。
- **结论**：
  1. 默认启动模式切换为 **旋转原子球悬浮桌宠**（`pywebview` 复用 Windows 自带 Edge WebView2，极轻零 Chromium 打包），提供 `GET /hud`、`GET/POST /api/hud/prefs` 与 `Alt+Space` 全局呼出/隐藏热键；完整面板保留在 `/`（点右上角 `⚙` 或 `.\scripts\launch-ui.ps1 -Full` 打开）。
  2. 对悬浮 HUD 启用 `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` 实现“人眼可见、截屏隐身”，彻底避免 BobPilot 自身截屏被浮空回复卡遮挡；配合 Win11 圆角与柔光半透明背景。
  3. 仅展示最新一条回复（支持拖拽位置、拖拉边缘调大小、Markdown 表格与 `*斜体*` 纯 DOM 安全渲染），执行中自动加速原子球旋转并展示实时步骤状态。
  4. `focus_desktop_window` 增加 `SwitchToThisWindow` 回退，提高切回 BobPilot 窗口成功率。

## BP-D-009：P6.5 通用视觉桌面原语、UWP 点击修复、烟熏玻璃语音 HUD 与双轴模式
- **状态**：Accepted（2026-12-20，用户明确确认）
- **背景**：用户在实测“换壁纸”（Windows 设置 `ApplicationFrameHost.exe`）时发现点击仅触发悬停高亮且感觉受制于预设工具；同时实拍 HUD 反馈薄白半透明胶囊与小圆标对比度过低且缺少话筒按钮。
- **结论**：
  1. **修复 UWP 点击被吞根因**：`spawn_desktop_click_halo` 与新的 `show_tutor_overlay` 改为纯 Win32 `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE` 穿透覆盖层（移除 `tk.Tk()`），并在 `move_and_click` 中先完成点击再播光环、加 25ms 悬停 settle 与 45ms 按下时长；窗口边界改用 `DWMWA_EXTENDED_FRAME_BOUNDS`。
  2. **通用视觉桌面原语（不再受制于预设专用接口）**：新增 `desktop_capture_screen`、`desktop_inspect_ui`（复用浅层 UIA）、`desktop_click`（左/右/中/双击）、`desktop_drag`、`desktop_type`（Unicode）、`desktop_hotkey`（危险组合键硬拦截），并自动附带操作后验证截图与 `screen_changed` 像素差分；**微信 PC 4.0（零 UIA、零自动输入/发消息）与飞书桌面端（全禁）红线永久不变**。
  3. **P6.5 高可读烟熏玻璃 HUD + 真语音闭环 + SSE 流式打断**：输入胶囊与小圆标改用高对比度烟熏玻璃（深色 82%–94%、浅色 86%–96%、双层描边 + 2px 图标）；新增独立话筒按钮（按住说话 PTT / 单击切换 + WebView2 `getUserMedia({echoCancellation:true})` + 斐波那契球声波联动）；替换 700ms 轮询为 SSE `/api/chat/stream` + `/api/chat/cancel`；`BrainClient` 升级为真实 Token 计费。
  4. **正交双轴模式控件**：拆分 `control_mode`（`observe` / `tutor` / `copilot` / `auto`）与 `resource_mode`（`eco` / `balanced` / `live`），任何档位不得绕过 `ActionGate`。

## BP-D-010：吸收竞品评测结论——统一权限/跨进程急停、真实验证与诚实完成契约（P6.7）
- **状态**：Accepted（2026-12-20）
- **背景**：基于外部竞品分析与隔离实证审计（[2026-12-20-bobpilot-competitive-analysis.md](../references/2026-12-20-bobpilot-competitive-analysis.md) 与 [2026-12-20-competitive-review-fixtures.md](evidence/2026-12-20-competitive-review-fixtures.md)），在 `993ad68` 上确认了 5 类真实工程缺口，同时定位并复现了悬浮 HUD 窗口因 `GetPixel` + 高频 RPC 轮询 + 跨线程事件绑定导致的 WinForms/WebView2 卡死问题。
- **结论**：
  1. **P0（P6.7 立即落地）**：
     - **HUD 零卡死架构修复**：移除 `GetPixel` 与 `setInterval(2500)`/`mouseenter`/`focus` 亮度探测风暴，改用 `mss` 16×16 后台异步采样 + 非阻塞缓存返回；移除跨线程 `core.PermissionRequested` 绑定，WinForms 属性改用 `BeginInvoke`；拖拽/缩放落盘改为 450ms 防抖；移除 `#bob-atom-orb` 原生 `title` 悬浮框并修复 `#ctxMenu` 引用。
     - **全通道统一权限强制**：集中式 `_check_control_mode()` 覆盖 `browser_open`、`browser_act`、`recipe_replay`、`clipboard_stage_draft` 与全部桌面写/焦/滚/按键操作，确保「只看」与「指引」模式无法绕过写网页草稿或重放配方。
     - **跨进程共享急停**：`KillSwitch` 支持原子落盘 `state_root/kill_switch.json`，共享状态目录的 UI 与 MCP 服务实时联动急停与解除。
     - **任务生命周期与诚实完成契约**：每次新 `agent_loop.run()` 重置任务步数/耗时预算，空闲过期后的 `browser_open` 自动刷新（活动任务 `steps > 0` 严禁重置）；LLM 返回后二次校验 `cancel_event` 与 `KillSwitch`；工具失败且模型空回复严禁伪造 `"已完成。"`；单轮最多执行 1 个状态变更动作（强制先观察后行动）；连续 3 次目标区域及全屏无变化硬中止（`loop_halted`）。
     - **同尺度验证与局部 ROI 差分**：操作前后验证截图统一使用 `max_long_edge=1600` 消除尺度错配误报，并新增目标坐标 `48×48` ROI 像素差分（`roi_changed`）；`desktop_vision` 复用单例 `dxcam` 消除重复创建日志噪声。
  2. **P1（归入 `todo.md` 持续推进）**：落实三档 `resource_mode` 调度、独立对话接入配方工具、多轮短期任务状态承接与 HITL 自动续跑、桌面单写者锁、以及 10 个固定回归验收场景。

## BP-D-011：P6.8 闭环竞品审计遗留项（资源三档、独立配方、多轮/HITL 续跑、桌面单写者锁）
- **状态**：Accepted（2026-12-20）
- **背景**：在 P6.7 完成 HUD 零卡死与 P0 信任加固后，将 `references/2026-12-20-bobpilot-competitive-analysis.md` 中的 4 项工程遗留闭环落地，并归档新锐 Rust 竞品 `lymvista/DeskDive`（MIT/Apache-2.0）。
- **结论**：
  1. **跨进程 `DesktopWriterLock`**：在 `state_root/desktop_writer.lock` 上以非阻塞 OS 文件锁（Windows `msvcrt.locking` / POSIX `flock`）保护全部物理桌面写/焦/滚/按键操作，并发冲突返回 `desktop_busy`，避免 UI 与 MCP 抢鼠标。
  2. **`resource_mode` 三档真实调度**：`eco`（`1024px`、保留 1 张历史图、上限 10 轮、启用按意图工具裁剪）、`balanced`（`1440px`、保留 2 张、16 轮）、`live`（`1600px`、保留 2 张、20–24 轮、更短动作等待）；`BudgetLedger` 触发软降级时自动切入 `eco` 且前后验证图保持同尺度。
  3. **独立对话接入配方工具**：将 `recipe_list` / `recipe_replay` 纳入 `StandaloneAgentLoop` 工具表。
  4. **多轮短期上下文与 HITL 原任务续跑**：保留最多 6 轮纯文本历史（绝不存图）并提供 `POST /api/chat/reset`；暂停等待人工接管时记录 `_pending_hitl_task`，前端点击「我已完成，继续执行」携带 `continue_task: true` 自动重读现场并续跑剩余目标。

## BP-D-012：P6.9 单胶囊极简 HUD + 零扩展双轨浏览器 + 微信三档交互开关
- **状态**：Accepted（2026-12-20，用户明确确认）
- **背景**：用户实测发现三点体验问题：(1) 独立 Playwright Edge 窗口带 `--enable-automation` 横幅被 Google 登录风控拒绝；(2) 对白领用户而言安装浏览器扩展是额外摩擦，不应作为主力方向；(3) 悬浮 HUD 执行时上下叠两行胶囊（输入一行 + 状态一行）显得笨重。同时用户要求将微信是否主动交互做为显式开关。
- **结论**：
  1. **单胶囊极简 HUD**：移除独立 `#workingBar`，将执行进度与停止按钮合入主 `.input-dock`（工作态内嵌状态文案 + 右侧 `■`；用户一打字立即切回 `↑`，回车自动打断旧任务并发送新指令，全程保持单行简洁）。
  2. **零扩展双轨浏览器（`browser_mode`）**：提供 `auto`（默认：公开页后台无感快读，登录态站点优先引导操作用户日常 Edge 或自动附着 9222 正常 Edge）、`user_edge`（直控用户现有 Edge）、`cdp_edge`（一键拉起无自动化标记的原版 `msedge.exe` 登录一次后后台复用）、`isolated`（独立隔离浏览器）。明确排除浏览器扩展作为主力方向。
  3. **微信三档交互开关（`wechat_mode`）**：默认 `readonly`；显式切换支持 `draft_assist`（视觉点击输入框填草稿，硬禁回车/发送）与 `interactive_confirm`（发送前强制经 `red` 级人工确认）。永久禁止 UIA 树遍历、Hook 注入、读本地数据库与后台轮询。

## BP-D-013：P7 Phase 1 纯 Rust 单二进制 `bob-pilot.exe`（脱离 Python 与 WebView2）
- **状态**：Accepted（2026-12-20，用户明确确认「开始P7」）
- **背景**：借鉴 `lymvista/DeskDive`（MIT/Apache-2.0），用户希望获得无需 Python 运行时与 WebView2 壳的原生轻量单二进制桌面执行器官。
- **结论**：
  1. 在 `rust/` 建立纯 Rust `bob-pilot` v0.2.0 工程（仅依赖本机已缓存的 `windows-sys 0.59` / `serde` / `serde_json` / `base64` / `png` / `regex`），LTO+strip 发布版单二进制仅 **1.47 MB**（`1,538,560` bytes）。
  2. 与 Python 原型 100% 共享 `%LOCALAPPDATA%\bob-pilot` 状态目录（`hud_prefs.json`、`kill_switch.json`、`desktop_writer.lock` 字节 0 锁协议、`budget_ledger.json`、`logs/audit.jsonl`）。
  3. Phase 1 已交付：原生 Win32 逐像素透明旋转斐波那契原子球 HUD（`UpdateLayeredWindow` + `Alt+Space` + 右键菜单）、**SID 锁定 Windows Named Pipe** 单实例守护进程（`runtime.lock`）、纯 Win32 截屏/双线性缩放/ROI 局部差分/贝塞尔鼠标/Calm Guard/Unicode 打字/穿透光环与 Tutor 框/隐私剪贴板/无自动化标记原版 Edge 启动器、以及 **19 工具**原生 stdio JSON-RPC 2.0 MCP Server。
  4. Python 原型代码完全保留未删，继续提供独立 Web 面板与 Playwright 后台网页能力；后续按需推进 P7 Phase 2（原生 HTTP BYOK + Gemini 4 Live WebSocket 语音）与 Phase 3（原生 CDP 网页桥）。

## BP-D-014：P7 Phase 2 修复 Rust 圆球点击穿透与层级问题，并内置原生 Win32 单胶囊对话界面与 WinHTTP BYOK 大脑
- **状态**：Accepted（2026-12-20）
- **背景**：用户在实机体验 P7 Phase 1 `bob-pilot.exe` 时反馈：(1) 只能看到旋转球，没有对话界面；(2) 第二次点击拖拽有一定概率落到下方窗口。
- **结论**：
  1. **圆球防穿透与稳固置顶**：在 `render_orb_frame` 圆球半径内填充极低透明圆形命中盘（`alpha=2`，四角保持 `alpha=0` 完全穿透），点击圆点间隙再也不会落到下方窗口；改用 `SetCapture` 点击/拖拽状态机同步移动圆球+输入条+回复卡，并在定时同步中重申 `HWND_TOPMOST`。
  2. **纯原生 Win32 单胶囊输入条 + 可滚动回复卡**：零 WebView2/Electron，支持 Win11 圆角、明暗主题自适应、Cue Banner 实时进度显示、`Enter` 提交/打断、`Esc` 取消/收起、右侧 `↑`/`■` 动态切换、一键复制与步骤追踪，回复卡靠近屏幕底部自动向上翻转。
  3. **零依赖 WinHTTP BYOK 大脑与有界 ReAct 循环（`brain.rs`）**：自动兼容 Windows 系统代理与 TLS 1.3，直接复用 `%LOCALAPPDATA%\bob-pilot\brain_config.json` 与 `budget_ledger.json`，完整继承 P6.7–P6.9 安全/诚实完成/3 次硬中止/单轮单写/工具裁剪不变量；新增 `bob-pilot ask` 命令行入口。
  4. **单二进制体积**：**1.58 MB**（`1,660,416` bytes，零编译警告）。

## BP-D-015：P8 统一架构定稿（整合竞品报告、L0–L3 漏斗、DeepSeek-1214、国内 DSH 生态与 Claude Opus 5.5 审查）
- **状态**：Accepted（2026-12-20）
- **背景**：综合五路输入（竞品分析与 10 道固定评测题、L0–L3 逐层加料伪 HTML 架构、`DeepSeek-V4.1-Flash-1214` / `deepseek-flash` 原生 Computer Use 能力与国内 DSH 插件生态、日常个人化体验需求、以及 Claude Opus 5.5 独立架构评审），正式锁定 P8.1 → P8.2 → P8.3 演进路线。
- **核心决策**：
  1. **双脑边界与静态一主一备路由**：
     - 宿主驱动模式（Antigravity / Codex / DSH 通过 MCP 调用）：BobPilot 仅做确定性感知与执行，**内部绝不再调用大模型**。单独请求文本推理的例外见 [BP-D-022](#bp-d-022)。
     - 独立桌宠模式：放弃“三模型并列 + 智能路由器”；默认主力推荐 **`deepseek-flash`（底层 `DeepSeek-V4.1-Flash-1214`）**，高频桌面步骤默认关闭长思考（`thinking.type = "disabled"`），国内免代理直连；`gpt-6.1-terra` 仅在显式开启 `allow_fallback: true` 时作为 2 次失败/校验不通过后的兜底，默认不跨渠道偷偷切换收费 API。
  2. **缓存友好上下文策略（替代每步滑窗删图）**：
     - 将固定前缀（System + Tools + 只读 `AGENTS.md`）保持逐字节稳定放在最前；运行中采用追加式历史 + 达到阈值时分段摘要压缩（而非每步滚动改写删除旧截图），以吃满 `deepseek-flash` 缓存命中折扣（`\$0.003/1M`）。
     - 审计日志强制记录接口实际返回的 `reported_model` 与单任务用量（初始上限：25 步 / 180s / `\$0.20`）。
  3. **浏览器复用与持久化 Agent 配置（放弃日常目录 CDP）**：
     - 鉴于 Chrome 136+ / 新版 Edge 在默认用户目录下已禁用 `--remote-debugging-port`，不再尝试对日常浏览器挂载调试端口。
     - 默认工具改为 `browser_open_url`：直接用用户日常 Edge/Chrome 新开标签页（不传 `--user-data-dir` 与 `--enable-automation`），100% 保留登录态且不覆盖当前页。
     - 右键菜单保留「打开持久工作 Edge」（持久化 `%LOCALAPPDATA%\bob-pilot\edge_agent_profile`，登录一次长期复用）。
  4. **极简桌宠交互、默认自身隐身与 UIPI 明确提示**：
     - 输入框默认隐藏（0 遮挡），鼠标移到小球上**不抢焦点平滑浮现**，带过渡走廊防闪退，离开 1.2s 自动淡出收起；`Alt+Space` 键盘直达聚焦，右键保留「固定显示输入框」。
     - HUD 三窗默认开启 `WDA_EXCLUDEFROMCAPTURE` 截屏隐身（右键可切换），避免模型误点悬浮球或输入框。
     - 操作管理员提权窗口（UIPI 隔离）时返回明确中文提示，严禁静默失败。
  5. **轻量个人化与安全边界**：
     - 自动生成并只读热加载 `%LOCALAPPDATA%\bob-pilot\AGENTS.md`；近期 6 轮会话经 `sanitize_text` 脱敏后持久化至 `memory/recent_chat.json`。
     - 环境变量 Key 发现仅检查白名单变量名（`DEEPSEEK_API_KEY` / `OPENAI_API_KEY` / `GEMINI_API_KEY` / `GOOGLE_API_KEY`），配置仅存 `env:VAR_NAME` 引用；严禁扫描或私读其他项目的 `.env`。
     - 可选只读挂载 `project_registry.yaml`（`kb_lookup_projects`），严格屏蔽 `.env`/密钥/Cookie/凭据；外部屏幕内容永不自动改写规则或记忆。
  6. **P8.2 / P8.3 锁定边界**：
     - **P8.2**：先建 10 道固定评测回归题基座（`W1–W4 / D1–D3 / I1 / C1–C2`），再落地纯 Rust **L2 UIA 伪 HTML**（专用线程池 + `CacheRequest` 批量抓取 + 超时拉黑 60s + 快照新 ID + 边界框 + 质量分自动降级 L3，优先 `Invoke`/`Value` 少抢真实鼠标；**微信 PC 4.0 永久排除 UIA 子树与全局事件**）与 `desktop_zoom_crop` 局部放大镜。
     - **P8.3**：Windows 原生 WinRT OCR（含中文语言包检测，零 OpenCV/RapidOCR）、线上表格**只读 TSV**（带隐私剪贴板标记不入 Win+V，写回走官方 API）、WinHTTP SSE 流式首步提速（严守每轮单写 + 焦点锁 + 差分校验，仅只读工具可并行）。

## BP-D-016：P8.2a 线上表格 L1 批量快路 + P8.2b 纯 Rust L2 UIA 伪 HTML 与局部放大镜
- **状态**：Accepted（2026-12-20，用户确认「按这个方向，更新一下项目文档（最初远景很关键），然后开始修改」）
- **背景**：实测填报周例会线上 `<canvas>` 表格（13 项更新）耗时约 15 分钟，根因在于缺少 L1 表格剪贴板 TSV 批读/批量填表工具，导致每格往返云端 LLM 4–5 次；同时常规 Windows 桌面软件仍依赖全图截屏，尚未落地 L2 UIA 伪 HTML 与 L3 `desktop_zoom_crop`。
- **结论**：
  1. **P8.2a（L1 线上表格批量快路与 MCP 延迟遥测）**：
     - 新增 `sheet_read_tsv`（焦点校验 → 可选 `Ctrl+G` 跳转范围或 `Ctrl+A` → `Ctrl+C` → 隐私剪贴板读取 + 行列号摘要 + `duration_ms`）、`sheet_fill_cells`（1–50 格逐格 `KillSwitch`/`Esc`/取消/焦点校验，`Ctrl+G` 或名称框坐标直跳 + 原子剪贴板粘贴 + 回车）及 `desktop_batch`（1–12 步复合桌面批动作）。
     - 同步暴露为 MCP 工具 `pilot_sheet_read_tsv`、`pilot_sheet_fill_cells`、`pilot_desktop_batch`；三者在 `observe`/`tutor` 模式下统一硬拦截。
     - MCP `tools/call` 记录 `mcp_tool_call`（含 `duration_ms` 与 `ok`）到 `AuditLogger`（跳过 `pilot_audit_tail` 避免自递归刷屏），用于后续耗时归因。
  2. **P8.2b（L2 纯 Rust UIA 伪 HTML + L3 局部放大镜）**：
     - 在 `rust/Cargo.toml` 启用本机已离线缓存的 `windows = "0.61.3"`（仅 `Win32_Foundation`、`Win32_System_Com`、`Win32_UI_Accessibility`），保持 100% 纯 Rust 单二进制、零 OpenCV/RapidOCR/Node/Python 依赖。
     - 新增 `rust/src/uia_html.rs`：工作线程 `CoInitializeEx(COINIT_MULTITHREADED)` + `CUIAutomation` + `CreateCacheRequest` + `FindAllBuildCache(TreeScope_Descendants, ...)`（上限 400 节点），**500ms 硬超时**与 **60s 慢窗口拉黑**断路器；输出剪枝后的伪 HTML、归一化坐标、`quality_score`（`< 0.35` 自动标记 `recommended_fallback: "L1_sheet_or_L3_vision"`）。
     - **微信 PC 4.0 / 飞书零 UIA 硬红线**：`is_uia_forbidden_process` 在调用 `CoInitializeEx` 或 `ElementFromHandle` 之前直接拦截 `weixin.exe`、`wechat.exe`、`wechatappex.exe`、`feishu.exe`、`lark.exe`。
     - 新增 L3 只读放大镜 `desktop_zoom_crop`（MCP 工具 `pilot_desktop_zoom_crop`），支持对归一化矩形区域进行高清局部裁剪返回 PNG。
     - MCP 工具数由 `23` 扩展至 `28`。

## BP-D-017：P8.3a 8 家服务商视觉模型矩阵 + 内嵌极客 Advanced 控制台 + 极简右键菜单重构
- **状态**：Accepted（2026-12-20）
- **背景**：用户已有 DeepSeek / 通义千问 / 智谱 GLM / MiniMax / 火山豆包 / Kimi 以及 OpenAI / Google Gemini 多家余额与 API Key，希望把主流可看图模型作为备选，并希望把“模型明细、思考程度、遥测”放进正式的极客 `Advanced` 界面，同时重做当前偏拥挤丑陋的右键菜单。
- **结论**：
  1. **8 家服务商 SSOT 模型矩阵与思考档位映射**（`rust/src/brain.rs` + `rust/src/state.rs`）：
     - `ALLOWLISTED_ENV_KEYS` 扩展覆盖 `DASHSCOPE_API_KEY`、`ZHIPU_API_KEY`、`KIMI_API_KEY`、`MOONSHOT_API_KEY`、`DOUBAO_API_KEY`、`ARK_API_KEY`、`MINIMAX_API_KEY`（仍严禁读取 `.env`）。
     - 内置 2026-12-19 核实的 8 家服务商 21 个主流模型（标注 `vision` / `computer_use` / 单价 / 思考档位 / 上下文），支持 `thinking_level`（`off`/`minimal`/`low`/`medium`/`high`/`xhigh`/`auto`）按服务商准确映射（Qwen `enable_thinking`、DeepSeek/MiniMax/Kimi/GLM/Doubao `thinking.type`、OpenAI/Gemini `reasoning_effort` 并对 `astra`/`neon`/`carbon` 保护映射 `low`）。
     - `BrainConfig` 新增 `max_steps`/`max_task_secs`/`max_task_usd`/`max_image_edge` 并在循环中生效；纯文本模型自动跳过图片并提示改走 L1/L2。
  2. **纯 Rust 内嵌极客 Advanced 控制台**（`rust/src/console.rs` + `rust/src/console.html`）：
     - 零新 crate 依赖，仅绑定 `127.0.0.1:0` 回环端口，校验 `Host` 防 DNS Rebinding，使用 128-bit 随机会话 Token 鉴权；新增 `bob-pilot.exe console` 入口。
     - 4 个极客标签页：**模型与推理**（8 服务商 Key 槽位矩阵、视觉筛选目录表、思考程度与实时 JSON 参数预览、用户触发的连通性探测）、**安全与模式**、**规则与记忆（AGENTS.md）**、**极客遥测与 MCP（28 工具配置片段 + `audit.jsonl` 延迟统计）**。
  3. **极简右键菜单重构**（`rust/src/settings_panel.rs`）：
     - 移除拥挤双标签与 Win32 子 `EDIT` 控件，改为 `256px` 宽单列极简风格（顶部大脑状态 + `高级 ↗`、权限/微信分段胶囊、3 个平滑开关、`⚙ 高级控制台…` 快捷入口、急停/退出），保持双缓冲无闪烁渲染。

## BP-D-018：吸收 `dsh-cua-linux` 0.4.0 架构审视结论 — 立项 P8.3b 四项高价值收口与明确不采纳边界
- **状态**：Accepted（2026-12-21，P8.3b 已完成[本机验收](evidence/2026-12-21-p8-3b-verification.md)）
- **背景**：对照 `xqcherry/dsh-cua-linux` 0.4.0 评审建议，结合 BobPilot「**后台无感互不干扰 + 独立 App 与 MCP 双轨同核**」两大核心定位做逐项取舍。
- **P8.3b 已采纳并实现**：
  1. **统一执行回执分级字段 `execution_status`**：向后兼容现有 `ok`/`status` 字段，为桌面点击/输入/快捷键/滚动/批动作/填表与后台 CDP 动作统一补齐 `confirmed` / `dispatched` / `partially_dispatched` / `not_executed` / `failed` 五档机器可读回执。
  2. **UIA 密码控件硬隐藏 + 批动作回执统一脱敏**：在 `rust/src/uia_html.rs` 缓存并校验 `UIA_IsPasswordPropertyId`（`CachedIsPassword`），密码框在伪 HTML 中彻底抹除名称与值；`desktop_batch` 与 `sheet_*` 返回文本统一经 `sanitize_text` 脱敏。
  3. **`pilot_doctor` 升级为结构化能力矩阵**：输出 `capabilities`（`cdp_work_edge_ready`、`uia_available`、`voice_backend`、`elevation_uipi`、`known_boundaries`），帮助宿主启动即选对最优通道与降级路线。
  4. **清理最后旧 Python 契约残留**：更新 `plugins/deepseek-harness/mcp-snippet.json` 与 `plugins/deepseek-harness/README.md` 为纯 Rust 单二进制 `bob-pilot.exe mcp`（28 工具 + `connect --json` 自描述契约）。
- **明确不采纳 / 延后（严禁破坏）**：
  - 严禁“任何用户输入一刀切中断所有任务”：后台 CDP 与只读探测必须保持与用户操作**完全互不干扰**，仅前台共享物理键鼠写操作走礼让暂停。
  - 严禁砍薄独立桌宠 HUD 与原生 WebView2 高级设置窗（保持双轨同核）。
  - 严禁把内存直编直传的截屏改为落盘临时文件（保持零落盘）。
  - 暂不引入脆弱的全局短命快照令牌（保持执行前 `GetForegroundWindow` + 进程名校验）。
  - 暂不提前抽取跨平台 Linux Provider Trait 层。

## BP-D-019　HUD 单层底色、可核对的续做与本地提速

2026-12-21 已落实，见[本机验证](evidence/2026-12-21-p8-followup-verification.md)。沿用 `BP-D-018` 的双轨、礼让、隐私与离线约束。

1. 保留原生编辑框以支持中文输入法。胶囊背景仅绘制编辑框外部，避免同一像素重复合成。读取各窗口的实际截屏排除属性，无法完整排除时提示覆盖数量。
2. 区分已发出和已验证。批任务续做只保留当前会话剩余项，续做前重新验证目标身份。已部分注入的单步不重试。仅前台共享输入走礼让，后台浏览器和只读探测独立运行。
3. 继续沿用 `P8.3c` 的 WinRT OCR 与 SSE 规划。局部 OCR 显式启用，增量画面只在同一轮内复用。允许流式通知进度，完整校验前禁止执行分片指令。
4. 在现有 MCP 工具内增加受限的 v1 网页配方功能，保留 28 工具。直达命令绕过模型。录音继续按次启动，未启用持续监听或外部实时语音流。

## BP-D-020　桌宠截屏、设置窗口归属与模型参数一致性

2026-12-21 已落实，见[本机验证](evidence/2026-12-21-p9-hud-and-provider-checks.md)。沿用 BP-D-018 与 BP-D-019 的执行边界，更新早期默认隐身约定。

1. 默认允许截取完整桌宠，包括用户输入。截屏隐身改为显式选择并持久化。UIA 密码隐藏、微信及飞书零 UIA 和日志脱敏不变。
2. 同一配置目录只运行一个常驻 HUD。由桌宠打开的高级设置归属于悬浮球，保留独立 `console` 入口。录音按次启动，未检测到连续有效音量时取消，不发起转写。
3. 预览、探测与正式模型请求由 Rust 生成思考参数。连接测试只用当前供应商和同一来源的凭据，不自动改用其他端点试错。预设不代表账号权限。
4. 普通 CDP 编号绑定当前会话观察的标签页与元素，失效后重新观察。前台写入重新核对目标和剪贴板，续做的尾段读回不证明先前步骤成功。

## BP-D-021：人机协同分层（后台并行 / 前台三档控制）、防覆写对账、弹窗接力与热键安全基线
- **状态**：Accepted（2026-12-21，已通过[本地隔离验证](evidence/2026-12-21-p10-hitl-and-hotkey-verification.md)，实机验收待办）
- **背景**：综合两路输入：(a) 2026-12-21 独立版桌宠消失与 `Ctrl` 残留审查（[现场记录](evidence/2026-12-21-hud-hotkey-incident.md)）及对共享控制台 `CTRL_C_EVENT`、`Alt+Space` 隐藏、UIPI 单边吞松键和主线程 `RefCell` 重入的补充分析；(b) 用户对人机协同时序的明确要求——区分后台并行与前台抢控、区分「暂停」与「停止」、防止恢复后覆写用户手动填写的内容，以及弹窗/验证处理完毕后丝滑接续。
- **核心决策**：
  1. **后台并行与前台三档控制分离**：后台通道（CDP 网页、只读采集、API 调用、模型思考/规划）与用户键鼠完全互不干扰，不因鼠标移动或打字中断；仅前台共享物理键鼠写入区分三档——**临时礼让（软暂停）**（立即松键保住上下文，未切窗且短时停手约 1–2 秒可礼貌接上，持续操作或切窗转为待继续）、**主动暂停（Pause）**（冻结待执行动作并保留断点与短期记忆，支持纠偏或手动补步后继续）、**彻底停止（Stop / Kill / `Esc`）**（清空队列中止任务，绝不自恢复）。
  2. **暂停冻队列 + 恢复前双快照对账 + `HUMAN_EDITED` 防覆写锁**：暂停瞬间丢弃未执行的裸物理队列并采集轻量“暂停锚点”；点击继续后第一步必为只读重看与确定性 Diff（网页表单值哈希、L1 表格 TSV、L2 UIA/局部哈希），凡被用户填写或改写的字段/单元格在本次任务余下生命周期内标记 `HUMAN_EDITED`，本地执行层与批任务续做默认跳过并拒绝覆写（除非用户显式要求覆盖）。
  3. **弹窗/验证挂起（`WAITING_FOR_HUMAN`）与零 Token 轻唤醒接力**：遇登录页、验证码、模态确认或必填项拦截时不报错结束，封存主线断点进入 `WAITING_FOR_HUMAN`；本地零 Token L0 哨兵监测弹窗关闭/URL 回跳/必填满足且用户停手约 1.5 秒后，默认触发**轻唤醒提示**（不突袭抢鼠标，用户点继续或按快捷键接力；可选开启 2 秒倒计时自动接续且动鼠标即退回手动）；接回前必须先核验原步骤是否已被用户顺手提交，防止重复提交。
  4. **隐私对账边界与前台热键安全不变量**：密码框/验证码/敏感窗只监测状态变化（空→非空、弹窗关闭、页面跳转），向模型仅回传 `human_step_completed: true`，严禁读回或外发明文；同步落实热键安全修复（`hud` 模式脱离共享控制台防 `CTRL_C_EVENT` 自杀、短组合键同批 `SendInput` 与按实际插入数补偿释放、禁止打向自身进程/宿主终端与 `alt+space` 保护、退出前等待在途输入清理、`panic` 面包屑与 `try_borrow_mut()`、非视觉模型禁止无 `hwnd` 盲发快捷键）。

<a id="bp-d-022"></a>
## BP-D-022　外部 Agent 按次委托独立版模型

2026-12-21，根据用户提出的模型配置复用需求，补充 BP-D-015 的宿主驱动规则。常规感知和执行不触发额外推理。保留 28 工具，允许可信宿主通过 `pilot_modes` 查询本地配置，并在用户授权后显式委托一次可能计费的文本推理。

- 复用 HUD 按服务商及地址来源隔离的凭据、模型映射、思考参数和共享预算。宿主不能传入密钥或端点，不能借委托修改偏好。
- 只返回建议和用量。所有后续动作继续遵循 BP-D-021。禁止模型回答直接触发动作、隐式重试、自动换模型和附送桌面上下文。
- [调用规范](FEATURES.md#外部-agent-复用独立版模型)及[验证记录](evidence/2026-12-21-mcp-saved-models.md)。

## BP-D-023：OpenAI Responses 协议正式接入、视觉目录校正、浏览器硬约束与回复卡圆角收口
- **状态**：Accepted（2026-12-21，已通过[本地离线验证](evidence/2026-12-21-p11-responses-browser-reply-verification.md)）
- **背景**：基于 2026-12-21 十一模型公平对照（[报告](evidence/2026-12-21-fair-comparison.md)）与浏览器/OCR 排查（[记录](evidence/2026-12-21-browser-and-ocr.md)），确认：`gpt-6.1-terra`/`gpt-6.2-sol` 带图工具调用须走 `/v1/responses`；`MiniMax-M4` 与 `qwen3.8-flash` 实测 6/6 支持视觉；`browser_mode` 此前未在执行层硬约束；回复卡受 Win11 DWM 圆角与 `LWA_ALPHA` 影响存在锯齿且失败提示过于笼统。
- **核心决策**：
  1. **OpenAI Responses API（`rust/src/brain/responses.rs`）**：OpenAI `gpt-6*` 系列（`terra`/`sol`/`astra`）默认走 `/v1/responses`（`store: false`、扁平工具定义、`input_image`、`function_call`/`function_call_output`、`reasoning.effort` 与 `usage` 归一化），探测同样走 `/responses`；显式指定 `/chat/completions` 的端点保持原路径。
  2. **视觉能力校正与隐私默认保留**：`MiniMax-M4` 与 `qwen3.8-flash` 目录能力更新为 `vision: true`（1M），但已保存 `supports_vision: false` 的用户配置保持原值，绝不静默开始发送截图；全局 SSOT `unified_model_registry.json` 同步校准。
  3. **`browser_mode` 执行层硬约束**：`ActionGate::check_browser_mode` 在 `brain.rs` 与 `mcp.rs` 统一拦截违背用户偏好的浏览器通道（`user_edge` 硬禁 `web_bg_*`/`recipe_replay`，`cdp_edge`/`isolated` 硬禁 `browser_open_url`，返回 `denied_browser_mode` + `execution_status: "not_executed"`），并在设置页新增「浏览器策略」分段控件。
  4. **回复卡 SDF 透明圆角与失败原因直显**：`reply_hwnd` 统一使用 `UpdateLayeredWindow(ULW_ALPHA)` 预乘 BGRA 亚像素圆角与圆角内 alpha 恢复（移除 `apply_win11_round` / `LWA_ALPHA` 冲突），并在 `connection_hint` 与 `unresolved` 汇总中直显脱敏失败原因。

## BP-D-024

**Agent First 成为产品设计原则**（2026-12-22，已采纳）。延续 BP-D-018 的执行回执、BP-D-021 的人机协同与 BP-D-022 的宿主默认推理。新增能力按[产品愿景中的设计问题](PROJECT_VISION.md#agent-first)评审。

用户应能换用自己的 Agent，在没有 BobPilot 专属云服务的情况下理解接口、维护可变知识并核对执行结果。Agent 负责检索与规划。BobPilot 提供可发现的最小操作、机器可读的参数和回执，并独立检查权限与结果。保留纯 Rust 单二进制、独立 HUD 和原生设置窗口。

**取舍。** 只靠外部规则文件，宿主可能读不到，文件也可能过期。只把文字编入 EXE，宿主仍可能忽略说明。两种做法都无法单靠文字阻止越权。安全底线必须落实为执行前检查，使用说明应能随版本查询，个人习惯与模型数据可独立更新。详见[架构边界](ARCHITECTURE.md#agent-first)。

**落地范围。** [AF-01](FEATURES.md#agent-first) 先以候选版验收。宪章随 EXE 提供，MCP 增加只读资源并保留 28 个工具。用户自己的 Agent 通过本机 CLI 维护单条记录。用户授权的个人增量与完整订阅分开保存，禁止把模型资料当作授权。具体命令和限制见[目录契约](model-catalog-schema.md#af-01)。经确认已随 [P20b 正式分发](evidence/2026-12-22-office-reliability.md#p20b-release)。

## BP-D-025

**按步骤标注与指向问答分开授权（2026-12-22，P12 候选）。** 教学时由宿主 Agent 或独立版模型决定当前一步的含义，BobPilot 负责在本机核对控件、定位并绘制。屏幕文字不能授予操作权限。沿用点击工具的坐标契约，指引字段只在 Tutor 生效。画出一步即可结束本轮，回执区分「已显示」与「已执行」。切换到可写模式必须由本机用户完成。

用户主动指向或框选时，只取一次局部画面。独立版提交后只让当前已获截图权限的视觉主力模型解释，禁用工具与备用模型。MCP 只向宿主返回受检选区，由宿主解释，不主动调用独立版模型。沿用 [BP-D-024](#bp-d-024) 的 28 工具与单文件发现入口。详见[交互与验收](FEATURES.md#p12)。

**P12c 增补**　由宿主查文档或模型提供名称路径。复用点击工具和模式查询，让单 EXE 自带使用说明。Rust 在本机逐层取证、画框与撤销，拒绝路径中的执行参数。全局 Tutor 保持只读，本机用户可将当前具名步骤临时切到协作，独立确认一次代点。状态不写入偏好，不授予宿主写权限，后续步骤不继承。仅在名称、窗口与所有门禁复核通过时执行。

**P12d 鼠标优先**　高亮框和文字仍然穿透，只有「帮我点」「取消代点」和「×」响应鼠标。去掉 P12c 的两组全局快捷键。点击「帮我点」即明确授权一次协作，短暂倒计时内允许撤销。语音仅改变提示，执行仍须本机点击。单步授权不得通过模型、宿主命令或偏好文件授予。原有指向问答和语音快捷键保持不变。

## BP-D-026

**语音输入独立于执行模型，停止权保留在本机（P13.1–P13.3 候选，2026-12-22）。** 原候选的 Gemini 优先与建连时点由下述 P13b 更新。按键或点击后才采集，检测到人声才上传音频。没有常驻麦克风、连续桌面视频或自动跨供应商重传。专用模型按[目录契约](model-catalog-schema.md#realtime-voice)登记，令牌只能用于已绑定的官方来源。语音不改变当前主力或信用授权。

**选择依据。** [合成普通话对照](evidence/2026-12-22-p13.md)中，OpenAI 首字更早，Gemini 的整句一致率和末尾等待更好。样本量不足以证明跨网络、口音或真实办公环境的优劣。短制止词有识别错误且首次连接耗时可超过整句，因此执行中的语音快捷键在本机检测到人声时先暂停。字幕只供显示和暂停，明确终稿可以停止；暂停后另行确认才继续。既有 Esc 和急停独立生效。详见[使用说明](FEATURES.md#p13)。

**P13b 候选修订（2026-12-22）。** 按用户的额度偏好，本候选的自动路由优先 GPT，固定通道选择仍生效。宿主继续负责规划，独立版在本机按需预热，MCP 和 doctor 不建立语音连接。预热只做认证和协议准备，不授权采集或执行。只复用完整结束、无异常且同一身份的连接，每句话重新判断权限和人声。空闲连接不发静音包。开始上传后遇到失败直接结束，不自动重试。见[实测边界](evidence/2026-12-22-p13b.md)。

## BP-D-027

**Agent First、Human Second 与真人接管（2026-12-22，已采纳）。** 延续 BP-D-024 的宿主分工。Agent 优先走结构化接口，技术路径失效再从人看得见的入口继续。用户接管优先级始终最高。观察、选路和结果核验分开，通用机制不依赖应用白名单、固定坐标或预存图标。权限拒绝、人工介入、急停、保护窗口和不确定的业务写入均不得借回退重试。

P14 在现有桌面工具中扩展参数和证据，独立版共用本机执行层。优先后台只读，前台物理动作按原门禁与礼让规则执行。原窗口的 UIA 冷却仅约束控件读取。任务栏回退须明确启用，多义时提示接力。窗口恢复只用于临时访问，尊重访问期间的用户操作。详见[架构](ARCHITECTURE.md#p14)和[验收](FEATURES.md#p14)。

## BP-D-028

**桌宠可演示，登录由用户选择（2026-12-23，已采纳）。** 去除截屏排除与对应设置，支持通过鼠标最小化和还原。截图、宣传和录屏前由用户决定展示范围。敏感内容保护、截图发送权限与隐私黑名单继续生效。

识别到登录阻塞时冻结任务并给出「我来登录」「不用登录」。由用户在网站内完成登录或关闭可选提示。禁止自动倒计时接管登录，访客请求不能绕过认证。点击、输入或按麦克风说“继续”均须先复核目标和阻塞状态。见[功能说明](FEATURES.md#p22b-登录接力)。

## BP-D-029

**按需授权与窗口恢复（P23，候选）。** 用户只需决定是否允许自动操作电脑。首次配置视觉模型时，直接说明任务画面会发送给所选模型。模型可以提出动作请求，用户通过本机界面授权。教学由当前指令触发。替代 P22d 快速设置的截图复选框和四档权限菜单，保留旧版配置格式。

确认后仍须复核权限、急停、窗口身份及受保护动作。一次授权不跨任务，不传给其他 MCP 会话。持久授权使用同一用户的本地操作偏好，外部 Agent 不能自行扩大权限。微信唤醒只走系统窗口机制或经核验的 Explorer 入口。允许切窗不授权操作微信内容。详见[功能与边界](FEATURES.md#p23)和[验证](evidence/2026-12-23-p23.md)。

## BP-D-030

**P24 个人操作意图记忆。** 本地小型结构化记录与词片检索，复用当前 Agent 理解语义。拒绝将原文、窗口内容、任意提示词和授权写入偏好。只允许约定的场景和取值。MCP 提供按需只读召回。明确纠正与推断分级，已确认习惯优先于弱候选。缺失、过期或损坏时继续按当前任务执行。独立版与 MCP 不互相代理模型请求。

## BP-D-031

**P25 消息证据与 P26 本地待命。** 用户批准 P25、P26 候选实现。按需采集同一小块内存画面的有限时序证据。图中内容、表情标签和情绪推测均不能授权动作。待命只发送本机提示或只读事件，模型调用预算固定为零。观察目标和表情标签随进程退出清除，用户可随时停止。

继续执行 BP-D-024。宿主可以按用户要求订阅明确的观察对象，程序核验窗口归属、可见性和保护边界。没有必要为同一功能引入新的云服务、模型依赖或系统通知全局读取权限。图标信号只表示所选区域有变化。禁止据此自动进入会话或代用户处理消息。P27 可信 IM 指令入口独立评审。

## BP-D-032

**P27 可信 IM 接收（候选）**。沿用 BP-D-024、BP-D-031。用同一契约支持不同组织、IM 和已获许可的接入器。每次仅配对一条平台、组织、接收账号、会话、发送者的完整路由。接入器负责通过组织认可的方式核验原始平台事件，由接入器签名。BobPilot 只信任经本机确认的公钥及限定范围。私钥不进入 BobPilot。实际平台接入与本地协议验收分开记录。

图标变化只触发提醒。由用户框选的文字只作候选意图提示，不能变成签名请求。允许列表上限为观察任务数、本机提醒、暂停观察。禁止把任意文本传给执行模型、脚本或键鼠层。收到签名不意味着可绕过急停、切换权限、远端恢复、读写业务数据或自动回复。锁屏、授权失效、用户停止时收回接收权。微信、飞书与其他受限客户端继续沿用已有保护。

## BP-D-033

**P28 本机加密分层记忆（候选）**。用户确认独立版对话保留 7 天、任务来源片段 2 小时、步骤与失败诊断 24 小时，三类记录合并到本地加密文件。截图不落盘，长期操作偏好仍由 P24 单独管理。沿用 BP-D-024，独立版在原有执行结果上整理资料，无新增 MCP 工具、后台服务或远端索引。回看无需模型，追问只引用目标任务，不重放动作。历史不担任业务事实或授权的最终依据。

## BP-D-034

**用户操作优先，后台并行，前台按需借用**（P29）。补充 BP-D-021。尚未派发、已绑定且能复核的低风险导航动作可等待其他窗口的操作结束。持续输入不等同于用户主动暂停。进入目标、遮挡或范围变化时不得按旧坐标继续。只为一个动作借用桌面，重读并核验后再计划下一步。键盘输入、拖拽、批操作和有外部后果的操作不因此获得新权限。多屏共用一套物理输入。禁止用强制夺焦、屏蔽真人输入或伪造用户授权改善指标。

## BP-D-035

**P30 由 Agent 选择证据，本机校验动作边界**（正式版）。通用检查清单只登记操作顺序和成功回执，不授予控制权。动态列表按目标身份重新定位，禁止靠旧坐标重放。涉及已读回执的访问还需本次授权。角标消失、标题匹配、正文片段和内容判断分别记录，任何一项都不能单独证明全部读完。重试限于可判定的只读操作。人接管时以用户选择为准。诊断报告按字段白名单在本机生成，由用户决定是否分享。沿用双轨同核、28 项 MCP 和既有安全门禁。

## BP-D-036

**P32 按对象核对，结果不明时优先复核**（2026-12-25，已采纳，候选验证）。扩展 BP-D-035 的通用清单。原来相同工具的多次成功可以由同一对象满足，见[原始对照](../references/2026-12-25-noca-bobpilot.md)。现在由 Agent 申报目标、依赖与业务判断，执行层绑定来源和已观测范围。无预先声明时可补交本轮观察编号，仍不能推算目标总数。MCP 宿主维护自己的清单。独立版不按问题中的数量词猜测用户意图。

网页和桌面动作结果丢失后按目标保留待核对记录。重新规划、重启和更换发起入口都不能把同一条未决操作变成安全重试。输入释放未确认时，本机停止授予新的物理操作。用户在桌宠执行本地核对，不把解锁权限授予模型。保留独立的权限门禁、人工编辑保护、急停和五档回执。适用范围见 [P32 执行边界](ARCHITECTURE.md#p32)。

## BP-D-037

**P33 有边界的连续阅读与性能核验**（候选）。沿用 BP-D-024、BP-D-036。独立版 Agent 可以在已授权的正文阅读工具中指定方向、位置与最多四次滚动，默认一次。多页仅适用于同一已核验的阅读区域。每次重新执行目标、用户接管、礼让及权限检查。断页、无进展或标题不明就交回判断。普通 MCP 调用保持原有契约，不增加可绕过门禁的批量写工具。

执行层可以并行处理已有画面和证据，禁止在等待模型决定时擅自翻页。局部图片只提供阅读证据，不能重定义窗口坐标。性能对照单列模型往返、取图等待、识别、传输量、费用、失败与缺口，有不同样本时注明差异。历史笔记不产生新授权，不自动重放点击。

## BP-D-038

**P36 多对象阅读与可交接证据**（2026-12-25，候选）。沿用 BP-D-024、BP-D-037。宿主规划目标和业务优先级。桌宠与 MCP 共用标题、翻页、正文片段、缺口对账与本地断点。通过现有窗口取图工具的可选参数发现能力，旧调用保持原行为。断点可阻止重复点击，不授予权限、不代替实时观察。正文片段数、Agent 对首尾的判断、独立人工复核分别记录。模糊名称、断页、重复模板或无法阅读的图片均允许返回部分结果。继续遵循物理输入的接管和结果不明保护。

## BP-D-039

**Outcome First · 在授权内把事情办完**（2026-12-26，已采纳，[派发与核验](ARCHITECTURE.md#outcome-evidence)、[恢复与路径选择](ARCHITECTURE.md#outcome-recovery) 已在候选版部分落实）。

[首轮验收](evidence/2026-12-25-acceptance.md)中，已保存的草稿仍要求用户核对，正确的口算总数也没有变成表内公式。两者都说明，用户需要的是能核实的结果。把所有已派发动作算作成功会掩盖漏做，把每次工具异常交给用户又会诱发重复操作。

**RC5 实施边界**　用户授权决定可做什么，Agent 依据实际页面选择对象，执行器约束来源与副作用。不同通道共用先观察、再限定对象、再读回的流程。跨通道、换任务、换文档不继承许可。一次明确拒绝或仅看预览不能被同轮重问绕开。续做带回进度，已尝试但无结果的动作只能补证。自绘界面的识别局限必须如实保留。验收按[同一套证据标准](ARCHITECTURE.md#rc-scoped-review)执行。

在用户限定的对象、操作和数据去向内，Agent 主动补证、调整路径、完成可独立推进的部分。BobPilot 守住授权和停止条件，提供可核对的事实。需要扩大范围、由本人操作或作出业务决定时，只把具体缺口交给用户。用户要求“只指导”时，清楚说明路径并保持界面不变就是完成。

本决策补充 BP-D-024、034、035、036、038，不改变授权来源、用户优先权和未决写入保护。独立版与 MCP 采用同一[执行边界](ARCHITECTURE.md#outcome-first)，按[结果与介入指标](FEATURES.md#outcome-acceptance)分别验收。

**1.0 RC 验收口径（OF-06）。** 按[稳定性判据](FEATURES.md#outcome-acceptance)，将独立结果、程序确认、实际安全后果和中断分列。每次修改单独标记版本，同一版本两套变体按题配对。新窗口只提供可复核的候选身份。局部可见变化不替代业务核验，零派发提示不授权代点。

**核验责任。** 由 Agent 明确要核对的目标、范围与后续动作，由执行器优先在原对象上用[原生接口和结构化结果](ARCHITECTURE.md#rc-verification)独立复查。字段生效、结果生成与持久化分别记录。证据冲突时保留缺口，禁止换成相似文字、单张画面或模型重述来确认。

**合成任务的外发范围。** 当宿主指定模型和测试对象时，执行层须限制可枚举、可抓取的对象，不得只依赖模型遵守提示词。换模型时不得沿用其他服务方的窗口标题授权。用本机模拟模型主动请求越界观测作为负例。

**确认缺口处理。** Agent 判断目标与解释结果。运行时可补取同目标的只读证据、保留必要原图或关联已有动作，不得用猜测、重复写入、改题或放宽判据来补足确认。跨版按相同任务和变体的共同达标集对照，所有未通过和中断另列。

**原生结果与证据冲突。** 有可用的应用接口时，优先在原窗口、原工作表或原标签页上复读结果。执行器只比较已经绑定的对象和属性，业务解释交给 Agent。不能用截图覆盖已知的不匹配。控件接口缺失时可以在已授权的范围内交叉核对图像。预算预留拒绝、无用量回包和模型报告缺口在验收时分别列出，禁止将离线补测计入在线成绩。
