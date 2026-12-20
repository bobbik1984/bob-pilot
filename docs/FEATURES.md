# BobPilot — 功能与验收标准（FEATURES）

> 只定义用户可观察能力与客观验收标准；阶段归属见 [DEVELOPMENT_ROUTE.md](DEVELOPMENT_ROUTE.md)。

| ID | 功能域 | 核心能力 | 可验证验收标准 |
|---|---|---|---|
| **F1** | Windows 环境探针与坐标基线 | DPIv2 声明、虚拟桌面与多屏负坐标探测、Edge/Chrome 与 CLI/依赖检查 | `python -X utf8 -m bob_pilot.doctor` 退出码 0；多屏缩放坐标映射误差 `< 2px` |
| **F2** | 确定性安全与隐私底盘 | 四级 YAML `ActionGate`（fail-closed）、预算硬熔断账本、脱敏 JSONL 审计、双轨焦点锁、急停 | 30+ 越权/Prompt Injection/微信飞书红线用例 100% 拦截；急停 `< 200ms` 阻断；失焦零误输；秘密/密码脱敏 0 泄露 |
| **F3** | Web 原生主干（Work Profile + 混合感知） | 专用持久化 Profile、AXTree/SoM 压缩（`< 2k tokens/页`）、按需 ROI、滑动窗口旧图清理、HITL 挂起/Resume | 跨重启 Cookie 复用且双 Profile 零串号；搜索/提取/翻页/填草稿/下载本地 E2E 全通；遇密码框/CAPTCHA/`red` 动作自动挂起 |
| **F4** | 本地 Desktop MCP Server | stdio 传输（不暴露公网端口）统一封装策略检查、急停、浏览器操控、微信只读副驾与审计读取 | 全工具经 `ActionGate` 校验与审计；可直接挂接 Antigravity 与 Codex CLI |
| **F5** | 微信 PC 4.0 零 UIA 副驾 & 飞书双轨 | 微信进程外窗口矩形捕获（内存抓图不落盘）+ 隐私标记剪贴板草稿；飞书走官方 API/CLI 或网页版 | 源码 AST 验证零 UIA/零 Hook/零自动发送；实测前台微信 0 崩溃、0 自动退出 |
| **F6** | 通用桌面视觉、配方重放与 Even G2 延伸 | DXGI Dirty Rects + WinRT OCR + ROI/SoM、配方 `$0` 重放、PTT 语音、Even G2 HUD 审批桥接 | 1080p ROI OCR P95 `≤ 500ms`；空闲 `RAM < 180MB`、`CPU < 2%`；HUD 可接收审批摘要并放行/急停 |

## P8.3b 执行回执与能力探测

独立版和 MCP 的桌面、表格及后台 CDP 动作共用 [receipt.rs](../rust/src/receipt.rs)。MCP 调用方解析 `content[0].text` 内的 JSON。旧的 `ok` 和 `status` 保留，新增 `execution_status` 区分以下结果。

| 值 | 判据 | 宿主如何继续 |
|---|---|---|
| `confirmed` | 目标 ROI 改变、前台窗口匹配、剪贴板读回非空，或后台页面已加载且 URL 与目标匹配。表格复制还要求剪贴板序号改变。 | 证据仅覆盖该步骤，保存或提交仍需核对业务结果。 |
| `dispatched` | 已发出动作，尚无独立证据。例如输入结束、点击后只有全屏变化、批量填表未读回。 | 先观察目标区域或重新读表，避免重复输入。 |
| `partially_dispatched` | 中途失败或被拦下，已有部分动作发出。 | 读取 `completed_steps` 或 `filled_count`，检查失败步骤和目标现状，仅续做未完成部分。 |
| `not_executed` | 执行前遇到策略、急停、隐私、礼让或模式拦截。指引模式仅画框，仍可返回 `ok=true`。 | 保留原因并等待放行，禁止自动重试。 |
| `failed` | 目标不存在、参数无效、输入失败或 CDP 错误。 | 检查原有状态和错误信息。旧版导航成功字段可能只代表打开标签页，另查 `navigation_failed`。 |

批动作每步单独分级。首步被拦且未发出动作时，外层即使为 `step_failed` 也按 `not_executed` 处理。已有完成项后遇到急停时，外层为 `partially_dispatched`，停止原因仍保留。所有批动作与表格回执的字符串都经 `sanitize_text` 处理。UIA 密码控件只允许输出 `<password id="eN" xy="x,y" redacted="true" />`，微信与飞书仍在遍历前硬拦截。

`pilot_doctor.capabilities` 和 `bob-pilot.exe doctor` 共用探测逻辑。`cdp_work_edge_ready` 仅读取本机默认端口的 `/json/version` 并校验 Edge 与回环调试地址，不启动浏览器。`uia_available` 表示平台支持，单个窗口仍受隐私和超时限制。`voice_backend` 仅标识所选通道，不测试线上转写。`elevation_uipi.current_process_elevated` 取布尔值，无法查询时为 `null`。`known_boundaries` 提供不支持或受限的环境。
