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

## 模型连通性

- 设置页只显示对应预设支持的思考档位。GLM-5.4 和 MiniMax-M4 的旧关闭档映射为轻度。GPT 的连通性探测使用 `max_completion_tokens`。查看参数可核对实际思考设置。
- 供应商卡片按所选地址保存配置。MiniMax 请选择与密钥对应的[国内地址](https://platform.minimax.cn/docs/guides/quickstart-preparation.md) `https://api.minimax.cn/v1` 或[国际地址](https://platform.minimax.io/docs/api-reference/text-openai-api) `https://api.minimax.io/v1`，保存后再设为主力。401 表示鉴权被拒。豆包 404 时在主力模型名称中填写账号已开通的模型 ID 或 `ep-` 接入点 ID。手动测试会向所选服务发起小额请求，离线自检不调用模型。
- 模型预设和显示的能力不保证账号已开通。服务拒绝请求时会提示原因，切换配置后清除旧结果。

## 结果复核与续做

- 在同一会话内先观察网页再使用 `b1` 等编号。可附带观察返回的 `target_id`。切换标签页不会重定向已观察动作。节点被替换、页面重载或目标关闭时，应重新观察再决定下一步。
- 表格名称框坐标必须成对提供，均在 0 至 1000 内。标题、焦点或剪贴板变化可能中止写入。标题相同的工作表切换无法可靠识别，续做前请复核此前已写入的部分。

- 后台网页普通文本框读回相同值、开关属性变化，或普通 Win32 Edit 输入后在同一目标控件读到新增文本，可记为 `confirmed`。密码、敏感控件和禁止读取的进程不做原生文本复核。点击动画不作为 ROI 证据。无独立证据时，回执保留 `dispatched`。
- 填表前校验所有输入，拒绝漏字段、重复地址、空白值及跨行跨列文本。连续矩形一次读回 TSV，稀疏区域逐格读回。`filled_count` 统计已发出数量，`verified_count` 统计已核对数量。`verification` 为 `matched`、`mismatch` 或 `readback_unavailable`。复制序号未变或读取时再次变化，均不返回原剪贴板文字。读回可能改变当前选区和剪贴板。
- 独立版遇到用户接管时，仅在能定位下一步的情况下保留批任务剩余项。点橙色小球继续时复查目标窗口、进程、标题、模式及急停。键入或粘贴中断、目标变化等无法确认的情况需要人工核对。关闭 HUD 或另起任务会放弃内存中的续做信息。MCP 由调用方依据回执管理续做。
- 同一轮内拒绝重复请求未复核的相同写操作，也拒绝重复发出同一已确认的批任务或配方。此保护不跨进程、不跨独立请求。`confirmed` 只表示该步骤有证据，不能证明远端保存或发送成功。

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
