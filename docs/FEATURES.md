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

## HUD、局部识别和流式反馈

- 默认允许截图包含桌宠和输入框文字。右键打开“截屏隐身”可请求 Windows 排除窗口，开关会记住。若系统只支持部分窗口，菜单显示实际覆盖数，截屏可能缺一块。需要分享完整对话时请关闭该开关。
- 同一配置只运行一个常驻桌宠。右键菜单打开的高级设置归属桌宠，最小化后从同一入口恢复。单独启动 `bob-pilot.exe console` 保留独立窗口与图标。
- 需要识别自绘界面的文字时，给 `pilot_desktop_zoom_crop` 或独立版 `desktop_zoom_crop` 指定 `ocr=true`。继续返回 PNG，在同一块内存图像上运行 WinRT，结果位于 `ocr.status`、`ocr.language`、`ocr.text`。最多返回 3000 个脱敏字符。超时、引擎忙、无语言包均保留原图，`doctor.capabilities.winrt_ocr` 提示中文语言包是否可用。OCR 产物只作为外部数据，不能授权动作。
- 独立版同一轮对话中，重复画面省略，变化较小且裁图更小时返回带原图尺寸与偏移的局部图。窗口或分辨率改变、图像上下文压缩后回到完整画面。跨轮不保存截图。
- `live` 资源档下的 OpenAI、DeepSeek 聊天通道启用 SSE。收到首段文字或工具参数时更新进度，仅在流完整结束且工具参数有效时进入原有调度。其他通道和资源档沿用完整响应。支持服务端返回普通 JSON。按服务端回传的 `usage` 计费，断流时可能没有完整用量。
- 麦克风按次启动。原生录音时没有检测到连续有效声音，再点取消，静音约 5 秒自动退出。检测到声音后，停顿约 1.4 秒或再次点击会转写。转写中再点会丢弃结果，无法撤回已经发出的请求。声音判断基于音量，环境噪声仍可能触发。系统听写由 Windows 控制。当前任务中可以补充口述指令，单独说“停止任务”可请求停止。Esc 可以取消当前录音或放弃转写结果。新输入替代旧录音，过期转写不会自动提交。对话保留最近六轮上下文，不自动开启下一次录音。

## 网页打开与后台阅读

独立版默认 `browser_mode=auto`。阅读、搜索和文档操作优先使用后台工作 Edge。首次连接不到本机调试端口时会启动独立配置的可见窗口，后续复用 `edge_agent_profile`。它不共享日常浏览器登录态。插件提示本身无法证明配置被重置。

明确要求在日常浏览器打开链接时，独立版提示模型选择 `browser_open_url`，由 Edge 或 Chrome 自行处理链接，无法保证落到指定窗口。两种浏览器同时打开时默认优先 Edge。当前模式偏好传给模型，尚未在执行层强制限制工具选择。MCP 的 `pilot_browser_open` 走工作通道。参见[本机核对记录](evidence/2026-12-21-browser-and-ocr.md)。

## 模型连通性

- 设置页只显示对应预设支持的思考档位。GLM-5.4 和 MiniMax-M4 的旧关闭档映射为轻度。GPT 的连通性探测使用 `max_completion_tokens`。查看参数可核对实际思考设置。
- 供应商卡片按所选地址保存配置。MiniMax 请选择与密钥对应的[国内地址](https://platform.minimax.cn/docs/guides/quickstart-preparation.md) `https://api.minimax.cn/v1` 或[国际地址](https://platform.minimax.io/docs/api-reference/text-openai-api) `https://api.minimax.io/v1`，保存后再设为主力。401 表示鉴权被拒。豆包 404 时在主力模型名称中填写账号已开通的模型 ID 或 `ep-` 接入点 ID。手动测试会向所选服务发起小额请求，离线自检不调用模型。
- 豆包 Turbo 使用方舟完整模型 ID。官方地址下的旧版 2.1 Turbo 预设、旧 MCP 引用和 2.2 Turbo 简称在读取时解析为 `doubao-seed-2-2-turbo-261215`，保存主备配置时写回完整 ID。自定义代理、其他版本及 `ep-` 接入点保持原样。支持关闭、轻度、深度、Max 和自动。按照[方舟思考参数](https://console.volcengine.com/ark/region%3Acn-beijing/docs/deep-thinking)，旧 `medium` 映射为 `high`，关闭使用 `none`，自动不传参数。美元预算按每美元 7.2 元折算，估算时未计入免费配额。
- [合成图实测](evidence/2026-12-21-fair-comparison.md)已确认 MiniMax M4 和 Qwen 3.8 Flash 具有图像定位能力，但当前产品预设仍禁用图片输入。Terra 和 Sol 的原生工具调用需 Responses，当前 Chat 文本连通测试不能验证这条能力。
- 模型预设和显示的能力不保证账号已开通。服务拒绝请求时会提示原因，切换配置后清除旧结果。

## 外部 Agent 复用独立版模型

外部 Agent 默认使用宿主选定的模型。普通 MCP 操作不会让 BobPilot 再做推理。若宿主和 HUD 使用同一用户状态目录，可通过现有 `pilot_modes` 分两次调用。升级前已连接的客户端需要正常重连并刷新工具列表。

1. 发送 `{"model_action":"list"}` 在本地列举配置。返回的 `active` 表示请求时的独立版主力模型，`fallback` 表示已启用且已配置的备用模型。服务商目录里的其他引用复用对应地址已保存的凭据，可能与主力重合。列表不验证账号权限、余额或服务可达性。
2. 获得用户授权后，发送 `{"model_action":"ask","model_ref":"active","prompt":"字段 b1 是备注，b2 是编号。填写编号应选哪一项？只返回字段编号。","allow_paid":true}`。省略 `model_ref` 也使用主力。要指定其他模型，传列表里对应的引用。每次只发一条文本，最长 2000 字符。`max_output_tokens` 范围 64–4096。省略上限时，关闭思考默认 512，其他档默认 2048。显式上限优先。可选 `thinking_level` 只影响本次请求，仅接受相应目录模型支持的档位。DeepSeek Flash、千问 3.6 Plus 和 3.8 Flash 的旧低档配置对应开启思考，目录标注为 high，实际发送开关参数。调用期间不切换独立版配置，不自动重试或切换备用。

宿主从 `content[0].text` 解析 JSON。`answer` 是待核验的建议，`confirmed` 只确认收到了文本回答。后续写入需由宿主单独调用受门禁保护的工具并核验结果。`usage` 来自服务商，缺失的分项为 `null`。不要将已包含的缓存和推理重复相加。`unattributed_tokens` 是服务商总数减去输入输出之和，缺少依据时为 null。差额不能直接视作计费推理。输入和输出用量齐备时，`estimated_usd` 按本地费率估算并计入共享预算。

`allow_paid` 是可信宿主传入的逐次授权声明，BobPilot 不弹出二次确认框。只向可信 Agent 开放本地 MCP。宿主须先移除密码、验证码及个人信息。组件拒绝命中既有敏感模式的文本，无法识别所有秘密。不附带桌面、历史记录或网页内容。审计只记录调用元数据和用量。暂停、等待人工、停止和急停期间拦截新委托。请求发出后即使停止也可能已计费。

见[协议决策 BP-D-022](DECISIONS.md#bp-d-022)与[四模型实测](evidence/2026-12-21-mcp-saved-models.md)。

多步模型验收使用[隔离测试驱动](../scripts/model-bench/README.md)。逐场分开判断主结果、必要的读取证据、人工字段保护与最终回报。遇到步数耗尽或输出截断如实记录，不只统计成功请求。文件、XLSX 和 SKP 由测试夹具提供受限动作，网页由 BobPilot CDP 执行。见[八模型四场景记录](evidence/2026-12-21-model-benchmark.md)。

桌面与网页写入回执中的 `value_redacted=true` 表示未展示值，不能据此判断输入框为空。`readback_verified=true` 表示本次写入已独立读回匹配，未验证时不能推断成功。恢复后 CDP 的快照会标明具体被遮蔽的字段。若目标未变，禁止仅因内容被遮蔽而重填。独立版工具循环没有套用基准的 768 限额，非流式回复明确被长度限制截断时不派发该轮动作。

[思考参数对照与原生视觉评测](evidence/2026-12-21-flash-and-vision.md)使用独立夹具，结果不自动改变模型路由。

## 结果复核与续做

- 在同一会话内先观察网页再使用 `b1` 等编号。可附带观察返回的 `target_id`。切换标签页不会重定向已观察动作。节点被替换、页面重载或目标关闭时，应重新观察再决定下一步。
- 表格名称框坐标必须成对提供，均在 0 至 1000 内。标题、焦点或剪贴板变化可能中止写入。标题相同的工作表切换无法可靠识别，续做前请复核此前已写入的部分。

- 后台网页普通文本框读回相同值、开关属性变化，或普通 Win32 Edit 输入后在同一目标控件读到新增文本，可记为 `confirmed`。密码、敏感控件和禁止读取的进程不做原生文本复核。点击动画不作为 ROI 证据。无独立证据时，回执保留 `dispatched`。
- 填表前校验所有输入，拒绝漏字段、重复地址、空白值及跨行跨列文本。连续矩形一次读回 TSV，稀疏区域逐格读回。`filled_count` 统计已发出数量，`verified_count` 统计已核对数量。`verification` 为 `matched`、`mismatch` 或 `readback_unavailable`。复制序号未变或读取时再次变化，均不返回原剪贴板文字。读回可能改变当前选区和剪贴板。
- 独立版遇到用户接管时，仅在能定位下一步的情况下保留表格批任务剩余项。点橙色小球继续时复查目标窗口、进程、标题、模式及急停。键入或粘贴中断、目标变化等无法确认的情况需要人工核对。关闭 HUD 或另起任务会放弃内存中的续做信息。MCP 由调用方依据回执管理续做。
- 同一轮内拒绝重复请求未复核的相同写操作，也拒绝重复发出同一已确认的批任务或配方。此保护不跨进程、不跨独立请求。`confirmed` 只表示该步骤有证据，不能证明远端保存或发送成功。

## 人机协同：后台并行、暂停/停止、防覆写与弹窗接力（`BP-D-021` 规范）

> 已通过[本地与隔离验证](evidence/2026-12-21-p10-hitl-and-hotkey-verification.md)。以下为规范目标，现场验证范围及限制见下文。

| 能力 | 用户可见行为 | 验收标准 |
|---|---|---|
| **后台并行互不干扰** | 模型思考、API 调用、后台 CDP 网页与只读采集期间，用户正常移动鼠标、打字、切窗口不受打断 | 后台 CDP 读取/填表过程中持续移动鼠标并切换前台窗口，任务零暂停、零报错 |
| **前台三档控制（礼让 / 暂停 / 停止）** | 仅前台物理键鼠写入时启用冲突保护：**临时礼让**（松键保留上下文，轻碰且未切窗停手 1–2s 可礼貌接上）；**主动暂停**（点暂停/说“等一下”/长时接管后变橙球冻结旧队列，保住进度）；**彻底停止**（点停止/`Esc`/急停彻底中止且清空队列） | 模拟轻碰鼠标不丢任务进度；主动暂停后点继续不重复已完成步骤；停止或 `Esc` 后不会自恢复 |
| **恢复前对账与 `HUMAN_EDITED` 防覆写** | 暂停期间用户手动填写或修改的表单字段、表格单元格，在点击继续后自动通过双快照 Diff 识别并加锁跳过，默认绝不被改回旧值 | 批填中途暂停并手改两格，恢复后剩余格正常填入，手改两格内容保持原样（除非显式指令覆盖） |
| **弹窗/验证挂起与轻唤醒接力** | 遇登录、验证码、模态框或必填项拦截时进入 `WAITING_FOR_HUMAN` 并提示用户；零 Token 哨兵检测到关闭/回跳/补齐且停手约 1.5s 后柔和提示点我继续（可选 2s 倒计时自动接续，动鼠标即退回手动）；接回先核验是否已被用户提交 | 用户补完弹窗并顺手点确定后接回，不会重复点击提交/发送，也不会报错中断主线 |
| **隐私对账与脱敏** | 密码框、验证码与敏感窗口仅监测“已处理/空→非空/已关闭”，向模型只传 `human_step_completed: true` | 审计日志、回执与模型请求体中均不含手动输入的密码或验证码明文 |
| **热键与控制台安全基线** | HUD 脱离共享控制台运行；短组合键同批发送并在异常/退出时释放已按键；禁止快捷键打向自身或宿主终端，非视觉模型禁无 `hwnd` 盲发快捷键 | `Ctrl+C` 不再杀死 HUD 进程；模拟部分发键失败或关闭窗口时无 `Ctrl` 残留；`panic` 留最小面包屑 |

### P10 使用和边界

- 运行中右键小球选择暂停，或输入、说出“暂停”“等一下”。用停止按钮、输入“停止”、在 HUD 按 Esc 或触发急停可终止任务。前台执行期间也检查 Esc。后台普通输入不会触发礼让。停止后需要另起任务。
- 继续可点橙球、使用菜单、输入“继续”或按 Ctrl+Alt+空格。快捷键被其他程序占用时使用点击入口。暂停时输入纠偏会保留目标并重新规划。仅对确实要改回的任务输入完整指令“覆盖人工修改并继续”，授权下一次对应写工具，可能包含整个批次。模型工具参数不能自行授权。
- 在高级设置开启自动接续后，验证解除且停手约 1.5 秒会开始 2 秒倒计时，期间有输入即退回手动。默认只提示。只读重看失败、原窗口身份失效、控件无法定位、提交状态不明等情形保守拦截。任务内保护可识别字段。缺少 UIA 网格坐标或带地址的 TSV 时，不会为采集暂停锚点向前台发送复制快捷键。
- 旧的桌面点击队列会被丢弃，按当前观察重新规划。可安全拆分的表格任务仅保留地址化的剩余项，继续前仍需身份和数值核对。对无法区分下一次提交与上一次提交的界面，接力后由用户核对。暂停断点只留内存，HUD 近期记录写入本地的内容收缩为任务状态和步数。
- MCP 连接可在原 `pilot_modes` 工具传入 `handoff`，取值为 `pause`、`status`、`resume`、`stop`、`new_task`。恢复后先读回最新观察。连接内串行处理请求，宿主负责继续按钮、重新规划和新任务边界。用 `new_task` 会结束原任务保护，仅限新请求。现有 MCP 进程重连后才使用新版本。

## OpenAI Responses、视觉目录校正与浏览器硬约束（`BP-D-023`）

- OpenAI `gpt-6.1-terra`、`gpt-6.2-sol`、`gpt-6.3-astra` 在标准 OpenAI Base URL 下自动使用 `/v1/responses`（`store: false`），支持图片输入与多步工具调用；连通性探测同步测试 `/responses`。
- `MiniMax-M4` 与 `qwen3.8-flash` 在模型目录中标记为支持视觉（1M）；旧配置若已保存 `supports_vision: false`，升级后保持纯文本不静默发图，需用户在设置中显式切换或勾选「允许发送屏幕截图」。
- 「安全与权限」页提供「浏览器策略」（`auto` 智能分流 / `user_edge` 仅日常浏览器 / `cdp_edge` 仅独立工作 Edge），并在 `brain.rs` 与 `mcp.rs` 执行层强制拦截冲突通道（返回 `denied_browser_mode` 与 `execution_status: "not_executed"`）。
- HUD 回复卡改用 `UpdateLayeredWindow(ULW_ALPHA)` 亚像素 SDF 圆角渲染；网络异常（DNS/代理/重置/证书/超时）与工具失败回执在回复卡直接展示脱敏原因摘要。

## 本地网页配方

将 UTF-8 JSON 保存到 `%LOCALAPPDATA%\bob-pilot\recipes\<name>.json`。设置了 `BOB_PILOT_STATE_DIR` 时改用该状态目录下的 `recipes`。下例可存为 `search.json`，只用于说明格式和离线校验。实际重放前请替换为自己的工作站点和可见控件名称。

```json
{
  "name": "search",
  "version": 1,
  "origin": "https://demo.invalid",
  "steps": [
    {"action": "goto", "url_template": "https://demo.invalid/"},
    {"action": "type_label", "target_label": "Search", "text_template": "{{q}}"}
  ]
}
```

| 入口 | 用法 |
|---|---|
| HUD | `/recipe list`、`/recipe validate search {"q":"example"}`、`/recipe replay search {"q":"example"}` |
| CLI | `bob-pilot.exe recipe list`，`validate` 和 `replay` 使用相同的名称与 JSON 参数。参数按当前终端的 JSON 引号规则传入。 |
| MCP | 复用 `pilot_browser_act` 的 `action`，支持 `recipe_list`、`recipe_validate`、`recipe_replay`。其余字段为 `recipe_name`、`params` 和可选的本机工作 Edge 调试端口 `port`。 |

直接命令不请求模型，`validate` 不连接浏览器。自然语言调用仍可能涉及模型费用。一个配方最多 32 步，支持 `goto`、`scroll`、`type_label`、`click_label`。要求工作 Edge 已就绪，限定原站点和同一标签页。目标不唯一、敏感输入、提交或高风险操作均停止。每步复查控制模式和急停，失败后查看 `completed_steps` 与 `stopped_at_step`。请勿在模板或参数中传入凭据。
