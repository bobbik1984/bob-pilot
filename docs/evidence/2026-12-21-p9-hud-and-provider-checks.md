# P9 桌宠、设置与请求验证

2026-12-21，基线 `e502845`。所有客户端请求测试使用临时目录和回环服务，未请求任何真实模型，未把用户窗口或语音写入验收材料。

## 发布版

- `cargo test --offline` 通过 91/91，`scripts/regression-rs.ps1` 通过 10/10 组。指定离线脚本构建通过，测试与构建均无编译警告。安装版与 dist 的 SHA-256 均为 `D9FC5D564D28D1D931ED8FD8D0457781AC909EC469EB416384AA41F4A55EF623`。
- 安装版 `mcp --self-test`、`connect --json`、`doctor`、`hud --smoke-exit-ms 1800` 均退出 0，28 个工具。自检时默认工作 Edge 未就绪，后续用隔离 Edge 临时端口联调。正常重启桌宠后原有 5 个 MCP 进程仍在。
- 同一临时配置重复启动 HUD，第二个正常退出。经测试窗口菜单打开设置，`GW_OWNER` 为悬浮球，`WS_EX_TOOLWINDOW` 生效，未强制任务栏按钮，大小图标非空，再次打开仍是同一窗口。单独启动 `console` 有图标且无所属窗口。
- 默认 4 个 HUD 窗口的排除属性均为 0。纯色背景上向测试编辑框写入中英文样字，使用含分层窗口的内存 BitBlt 比对。313×28 编辑区上下内外四处红色通道均为 207，新增明显变暗像素 1042 个。手动开启隐身本机仅 2/4 窗口获系统排除。实际混合 DPI 双屏待验，负坐标和缩放变化已过合成测试。

## 模型连接

设置页使用同一份 Rust 参数矩阵。8 家供应商、21 个预设、79 个档位组合逐项比对连接测试、带工具对话和预览。另在空配置 WebView2 中切换下列四个预设并检查档位。用模拟凭据和本机 HTTP 接收器验证实际 WinHTTP 请求。

| 用户反馈 | 修复及回环结果 | 依据 |
|---|---|---|
| GLM-5.4 报 1210 | 旧 off 转 low，省去 disabled，提供 low/high/max/auto，模拟响应通过 | 用户提供的错误体和[智谱发布说明](https://docs.bigmodel.cn/cn/update/new-releases) |
| GPT-6.1 Terra 拒绝 max_tokens | 探测发 max_completion_tokens，模拟响应通过 | [OpenAI Chat Completions](https://developers.openai.com/api/reference/resources/chat/subresources/completions/methods/create) |
| MiniMax-M4 报 401 | 以服务和来源地址隔离凭据，保存所选端点。模拟 401 提示检查区域与凭据。避免额外发送不支持的关闭思考参数 | [MiniMax 思考控制](https://platform.minimax.io/docs/api-reference/text-openai-api) |
| 豆包旧简称报 404 | 方舟官方地址使用 `doubao-seed-2-1-turbo-260628`，自定义代理和 `ep-` 不改。模拟 404 指引核对权限或填写接入点 | [火山方舟模型清单](https://docs.volcengine.com/docs/ark/model-list?lang=zh) |

缺失匹配凭据时未产生请求。以上均不证明账号可用或已开通模型。旧 GLM 及 MiniMax 配置读取时归一化，未批量重写用户配置。MiniMax 仍沿用项目保守的纯文本设置。未在服务之间转移任何密钥。

## 其他回归

- 复现旧版本 A、B 两个标签页均有 `b1` 的场景。最后观察 B 再激活 A，输入仅到 B。目标 ID 错配、节点被替换、同址刷新、标签页关闭均返回 `target_changed` 与 `not_executed`。独立四步配方、拒绝敏感输入及只观察模式通过。
- 静音、单次短噪声、连续有效音量、取消和迟到转写用本地样本验证。WinHTTP 12002 按超时提示，未确认此前用户短暂看到的确切错误码。
- 表格测试覆盖窗口标题变化、剪贴板代次改变、坐标不成对、旧读回和中断续做。同一窗口标题不变时不能保证识别工作表切换。未实际改写工作簿，未验证真实麦克风、外部 SSE 与付费接口。
