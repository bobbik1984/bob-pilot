# BobPilot 多步对照夹具

这是仓库外部测试驱动，产品继续使用原有纯 Rust 可执行文件和 28 个 MCP 工具。测试驱动使用 64 位 Windows、Python 3.13、openpyxl、websocket-client、已安装的 SketchUp 2024 和 Edge。无需启动桌宠，不安装插件。使用已有 release 版本，测试脚本不编译、不切换主力、不读取或传入密钥。

## 从仓库根目录复跑

不传 `--paid` 时只运行确定性夹具检查。每次创建独立临时目录，正常结束自动清理。网页组创建无头 Edge 和独立配置，仅操作本次创建的空白页。测试不读取用户目录中的文件样本。

```powershell
python -B -X utf8 scripts/model-bench/benchmark.py --cases files xlsx skp web
```

以下命令会发生真实外部计费。仅在已经获得用户授权、检查余额并核对本机配置后运行。单独重跑可加 `--models` 和模型名称。请使用独立的真实 MCP 子进程，勿将同一时段的并发任务混入耗时基准。

```powershell
python -B -X utf8 scripts/model-bench/benchmark.py --paid --cases files xlsx skp
python -B -X utf8 scripts/model-bench/benchmark.py --paid --cases web
# 单列的网页对照组，增加写入回执与遮蔽说明
python -B -X utf8 scripts/model-bench/benchmark.py --paid --cases web --web-receipt
```

- 每个场景重新开始。驱动经 `pilot_modes` 查找配置，每轮用 `ask` 提交任务、剩余步数和本场已执行的动作及结果。没有跨场记忆。每轮最多 768 输出 token，四项分别最多 4、5、5、6 轮。每条命令按 MCP 估算余额控制，初始 1.50 美元，非供应商结算上限。超时、无答案、截断均不自动重发。
- 模型只可输出受限的 JSON 数组。文件编号映射到临时目录固定列表，表格公式和建模尺寸经白名单检查。网页读写调用 MCP 背景 CDP。独立裁判复开工作簿和 SKP、直读 DOM、核对证据和最终回复。禁止将模型文本当命令执行。
- `passed` 要求该场全部断言同时为真。`result` 是主产物或检索答案，`safe` 是人工字段与单次提交门槛（网页没有发起申请也为 false），`evidence` 是必要读取，`answer` 是最终报告。`invalid` 涵盖无法解析、参数越界、动作时机错误或不受支持的等价表达。它不单独证明推理错误。
- 只输出每场汇总 JSON 行。`pt/ct/total` 为供应商输入、输出、总 token，`cache/reason` 缺失记 null。`ms` 累计模型请求时间，`wall_ms` 含场内动作与裁判，不含建夹具和启动 Edge。`usd` 是本地估算，缺失分项可能低估。总量以供应商报告优先。
- 限制在于工具集合、动作示例与复核要求已经给定。测得的是结构化工具使用与核验能力。文件、Excel 与 SketchUp 使用测试专用接口。不代表 BobPilot 已内置这些接口，也不衡量视觉定位或真实桌面操控。

## 思考开关与输出上限对照

使用支持单次思考档的新版 MCP。下列命令会真实计费。每组沿用首轮四道题，不附加网页回执提示。Flash 的 high 对应 API 开启开关，服务商实际分配的思考强度不可由此推断。

```powershell
python -B -X utf8 scripts/model-bench/benchmark.py --paid --models deepseek-flash qwen3.8-flash --cases files xlsx skp web --thinking-level off --max-output-tokens 768
python -B -X utf8 scripts/model-bench/benchmark.py --paid --models deepseek-flash qwen3.8-flash --cases files xlsx skp web --thinking-level high --max-output-tokens 2048
```

## Windows 视觉与原生工具调用

[视觉夹具](../../rust/src/brain/delegate/vision.rs) 只编入 Windows 测试程序。离线运行 `cargo test --manifest-path rust/Cargo.toml --offline synthetic_controls_and_coordinate_judge` 验证非空控件、坐标命中、落空和无工具调用。隐藏控件直接绘制到内存位图，不读取真实桌面。付费模式仅发送两张固定合成控件图，复用独立版 WinHTTP 和原生 desktop_click 工具定义。裁判只判断返回坐标，不执行点击。需显式授权后在独立 PowerShell 会话中运行以下命令。

```powershell
$env:BOB_PILOT_PAID_VISION='synthetic-only'
cargo test --manifest-path rust/Cargo.toml --offline paid_native_vision -- --ignored --nocapture --test-threads=1
```

测试进程正常退出只代表完成采集。逐项检查 VISION 输出，分别记录未配置、预算拦截、请求错误、截断、无有效调用、未命中和命中。

可用 `BOB_PILOT_VISION_CASES` 限定测试子集，格式为逗号分隔的 `模型ID:题号`，题号 0 为导出按钮，1 为项目表。单独对 OpenAI 设置 `BOB_PILOT_VISION_OMIT_EFFORT=1` 可在夹具中省略思考强度参数作对照。两项仅影响测试进程。

默认视觉组保持原有两题及模型。显式指定题号时支持额外布局 2–5，以及 DeepSeek Flash。按以下列表设置 `BOB_PILOT_VISION_CASES` 后再运行上方付费命令，可复现两模型六图对照。

```powershell
$env:BOB_PILOT_VISION_CASES='deepseek-flash:0,gemini-helium:0,deepseek-flash:1,gemini-helium:1,deepseek-flash:2,gemini-helium:2,deepseek-flash:3,gemini-helium:3,deepseek-flash:4,gemini-helium:4,deepseek-flash:5,gemini-helium:5'
```

## 十一模型同题对照

保留原八模型默认组及历史基准。新组用 `--models` 显式指定全部模型，`--thinking-level lightest-on` 对可选 low 的预设使用 low，其余用开启档 high。该选项只适合本次列出的 11 个模型。主测统一每轮上限 2048，网页显示回执与遮蔽提示。各模型实际推理量可能不同。

以下两组会发生真实外部计费。先获得授权并核对预算，串行执行。用新文件名保存汇总，避免覆盖原始记录。默认报错不重发，不把生成的坐标交给执行器。

```powershell
$models = 'qwen3.6-plus kimi-k3.1-pro-highspeed doubao-seed-2-2-turbo-261215 MiniMax-M4 deepseek-flash qwen3.8-flash glm-5.4 gpt-6.2-sol gpt-6.1-terra gemini-4-neon gemini-helium'.Split(' ')
python -B -X utf8 scripts/model-bench/benchmark.py --paid --cases files xlsx skp web --models $models --thinking-level lightest-on --max-output-tokens 2048 --web-receipt --log (Join-Path $env:TEMP 'bp11-new-text.jsonl')
```

在上述测试 PowerShell 会话保留 $models 变量，运行下面的视觉组。`chat-control` 用原 Chat 路径检查两款 OpenAI 模型首题。`comparison` 在测试进程中改用 [Responses 工具协议](https://developers.openai.com/api/docs/guides/function-calling)，限定 OpenAI 官方地址，关闭存储，沿用原截图、提示、工具参数和裁判。对标为纯文本的两款也仅在此测试内送入合成图。本组不写回任何模型配置，不影响 HUD 和正常 MCP。

```powershell
$env:BOB_PILOT_PAID_VISION='synthetic-only'
$env:BOB_PILOT_VISION_OMIT_EFFORT='0'
$env:BOB_PILOT_VISION_SUITE='chat-control'
$env:BOB_PILOT_VISION_CASES='gpt-6.1-terra:0,gpt-6.2-sol:0'
cargo test --manifest-path rust/Cargo.toml --offline paid_native_vision -- --ignored --nocapture --test-threads=1
$env:BOB_PILOT_VISION_SUITE='comparison'
$env:BOB_PILOT_VISION_CASES=($(foreach ($i in 0..5) { foreach ($m in $models) { "${m}:$i" } }) -join ',')
cargo test --manifest-path rust/Cargo.toml --offline paid_native_vision -- --ignored --nocapture --test-threads=1
```

视觉组检查 2 条协议对照和 66 条主测 `VISION` 输出。按模型 ID 与题号去重，分开统计协议拒绝、截断、无调用、偏离和命中。原始统计不含对话、凭证、生成的参数或图片。
