# BobPilot — 开发路线图（DEVELOPMENT_ROUTE）

> 修订：2026-12-22（按 `BP-D-005` 更新为三阶段重心：**60% Web 主干 / 30% 视觉兜底与降本 / 10% 浅层 UIA 与生态协同**）。当前活动任务只看 [CURRENT_STAGE.md](CURRENT_STAGE.md)。

早期各行保留当时的方案、目标和历史验收数。当前的运行时、工具数和交付状态以[当前阶段](CURRENT_STAGE.md)为准。候选验证与正式分发分别记录。

| 阶段 | 状态或投入占比 | 核心目标 | 关键交付 | Exit Gate |
|---|---:|---|---|---|
| **P0：立项与环境基线** | — | 建仓、文档对齐、零依赖探针、远端绑定 | 仓库骨架、PDLC 文档、`bob_pilot.doctor`、GitHub 远端、`uiautomation` 安装校验 | 已完成（待用户最终接受即可收口） |
| **P1：Web 原生主干 + 安全底盘 + MCP + 微信只读副驾（D1–D7）** | **60%** | 跑通最稳、最省额度、带统一门禁的 Web 执行核与微信零 UIA 副驾 | `BP-D-005` 归并、Playwright Work Profile 持久化会话与 HITL 挂起/Resume、压缩 AXTree/SoM + 按需 ROI、确定性 `ActionGate` & 预算账本 & JSONL 脱敏审计、双轨焦点锁 & 急停 & 防死循环、stdio Desktop MCP Server、微信进程外截屏/隐私剪贴板副驾 | 30+ 越权/注入红队用例 100% 拦截；急停 `< 200ms` 阻断；本地 E2E 持久化 Cookie 跨重启复用 & 双 Profile 隔离；微信副驾 AST 验证零 UIA/零注入；Codex 独立对抗审查通过 |
| **P2：通用桌面视觉兜底 + 飞书双轨 + 配方与预算路由** | **30%** | 覆盖任意陌生桌面软件并把高频工作流压至 `$0` | `dxcam` DXGI Dirty Rects + WinRT CPU OCR + ROI/SoM、受控物理键鼠、飞书官方 OpenAPI/CLI + 网页版双轨、站点配方录制与 `$0` 重放、OpenAI `$100` API 分层路由实测 | 1080p ROI OCR P95 `≤ 500ms`；常规任务均价 `≤ $0.03`；高频配方 `$0` 重放 |
| **P3：浅层 UIA + 按键语音 + Bob `1`/`X` & Even G2 HUD** | **10%** | 补齐边缘单点控件定位与随身无感审批体验 | 浅层单点 UIA 辅助（禁整树遍历）、PTT 语音（CPU Silero VAD + 流式 STT）、对接 `bob-agent-next` MCP 客户端与 Even Realities G2 WebSocket HUD 审批 | 连续 5 天日常实测成功率 `≥ 85%`；空闲 `RAM < 180MB`、`CPU < 2%`；Pro 周额度占用 `< 10%` |
| **P4–P7：BYOK 独立桌宠 + 纯 Rust 单二进制 `bob-pilot.exe`** | — | 脱离 Python/WebView2，构建独立零依赖 Win32 桌面执行器官 | 原生原子球 + SDF 同心胶囊 + 5s 淡出极简看板 + 悬停额度圆环 + WinHTTP BYOK + 19 工具 stdio MCP + `KillSwitch`/`DesktopWriterLock`/Calm Guard | 已完成（`1.61 MB` 单二进制，21/21 测试通过，见 `BP-D-006`～`BP-D-014`） |
| **P8.1：DeepSeek-1214 主力 + 缓存友好循环 + 日常浏览器复用 + 个人化** | **体验闭环** | 融合五路研究与 Opus 5.5 审查（`BP-D-015`），日常常驻零打扰 | `deepseek-flash`（1214+ 关思考）+ 可选授权兜底、固定前缀与分段摘要、单任务 25 步/180s/\$0.20 限额、`browser_open_url` 复用日常浏览器、悬停不抢焦点输入框 + 可选截屏隐身（见 BP-D-020） + UIPI 提示、`AGENTS.md` + 近期会话持久化 + `kb_lookup_projects` | 零编译警告；单测全绿；`doctor` 与连续点击冒烟退出码 `0` |
| **P8.2：L1 表格批量快路 + L2 UIA 伪 HTML + L3 放大镜** | **核心壁垒** | 解决线上 `<canvas>` 表格慢、常规软件截图费 Token 两大痛点 | **P8.2a**：`sheet_read_tsv` / `sheet_fill_cells` / `desktop_batch` + MCP `duration_ms` 遥测；**P8.2b**：纯 Rust L2 UIA 伪 HTML（`windows 0.61.3` `CacheRequest`/500ms 超时/60s 拉黑/质量分降级，微信飞书硬排除）+ `desktop_zoom_crop`（MCP `23 → 28` 工具） | 单测全绿且零警告；`mcp --self-test` 返回 `tool_count: 28`；微信/飞书零 UIA 硬拦截 |
| **P8.3a：8 服务商视觉矩阵 + 原生无边框设置窗 + 双层抗锯齿胶囊** | **体验定型** | 接入多家国产/海外视觉模型，告别 Edge 弹窗与 1-bit 锯齿，统一纯黑白灰与白领文案 | `webview2-com` 原生 `960×840` 无边框窗口、21 模型 SSOT 矩阵、双层 `UpdateLayeredWindow` 胶囊、`256px` 极简右键菜单 | 已完成（56/56 测试，0 warnings，`2.14 MB`，见 `BP-D-017`） |
| **P8.3b：诚实回执分级 + UIA 密码隐藏 + 能力矩阵 + DSH 契约对齐** | **[x] 已完成** | 吸收 `dsh-cua-linux` 审视中的 4 项高价值收口（严守互不干扰与双轨同核，见 `BP-D-018`） | `execution_status` 五档回执、`CachedIsPassword` 硬隐藏 + `sanitize_text`、`pilot_doctor` 能力矩阵、`plugins/deepseek-harness/` 切纯 Rust 28 工具 | [本机验收](evidence/2026-12-21-p8-3b-verification.md)通过，66/66 单测，编译零警告，28 工具，自检及 HUD 冒烟通过，热同步哈希一致 |
| **HUD 与 P8.3c** | [x] 本地通过 | 输入底色一致、自绘文字可读、流式通知首段进度 | 单层合成、实测截屏保护、WinRT 中文 OCR、WinHTTP SSE | 5 档缩放、空白控件采样、中文合成图与回环流测试通过，详见[验收](evidence/2026-12-21-p8-followup-verification.md) |
| **P8.4** | [x] 已实现 | 复核并安全续做 | 表格 TSV 读回、普通控件输入核对、单轮去重与内存断点 | 矩形和稀疏读回、两次中断、目标变化与不完整输入保护 |
| **P8.5** | [x] 离线通过 | 固定场景回归 | `scripts/regression-rs.ps1` | 10 组 28 项通过，独立于真实业务验收 |
| **P8.6** | [x] 本机通过 | 常用网页动作可直接重放 | 复用 HUD、命令行与 `pilot_browser_act` 入口 | 隔离 Edge 四步重放、敏感输入与模式拒绝 |
| **P9** | 本机回归完成，现场联调中 | 桌宠交互、模型连接和执行复核 | 截屏保留文字、静音取消、设置归属、供应商请求参数、网页目标绑定、表格中断保护 | [91 项单测及回环验收](evidence/2026-12-21-p9-hud-and-provider-checks.md)，实际跨屏、工作簿、麦克风与外部服务仍待验证 |
| **P10** | 本地通过，实机待验 | 输入安全、人机接力 | 同批发键、精确释放、只读对账与防覆写 | [隔离验证](evidence/2026-12-21-p10-hitl-and-hotkey-verification.md)，待真实工作簿与跨权限切换 |
| **P11** | 本地通过，实机待验 | 视觉与工具协议、浏览器分流 | Responses 适配、浏览器门禁、回复卡圆角 | [离线验证](evidence/2026-12-21-p11-responses-browser-reply-verification.md)，待在线连续调用和混合 DPI |
| **运行时模型目录** | 正式分发基线 | 换代无需重编译 | 本地优先、可选订阅、内置兜底、思考与视觉能力 | [正式分发验证](evidence/2026-12-22-catalog-vision.md#正式分发验证) |
| **AF-01** | 候选验证 | 宿主自主接入和维护个人目录 | 内嵌宪章、6 个只读资源、单条增量校验和撤销 | [隔离验证](evidence/2026-12-22-af01.md#af-01c)，尚未正式分发 |
| **P12.1 / P12.2** | 候选验证 | [新工具教学与局部问答](FEATURES.md#p12) | 单步穿透浮签、指向与框选、只读视觉问答 | [离线证据](evidence/2026-12-22-p12.md)，待多屏实机验收。零 Token 自动推进与检索带路另排 |
| **P13.1–P13.3 / P13b** | [预热与复用候选验证](evidence/2026-12-22-p13b.md) | [实时语音输入、指向提问与纠偏](FEATURES.md#p13) | 两种转写协议与本地暂停 | [离线与合成语音结果](evidence/2026-12-22-p13.md)，连接失败、终稿超时及实机操作仍待复核 |
