# DeepSeek Harness 与 PC bob-agent 接入 BobPilot

独立版与 MCP 引擎共用一个纯 Rust 单二进制文件。请在 Windows 本机运行，保留当前用户的交互式桌面。

## 独立版

在已构建的仓库根目录运行下面的脚本，启动桌宠 HUD。

```powershell
.\scripts\launch-hud-rs.ps1
```

使用已安装的程序运行 `bob-pilot.exe console`，即可打开原生 WebView2 高级设置窗口，管理模型与语音配置。两个入口均可独立使用，无需启动 MCP 宿主。

## MCP 引擎版

新机器首次安装时运行 `bob-pilot.exe init`。随后用 `connect --json` 查看当前二进制提供的 stdio 启动命令、工具清单及安全边界。

```powershell
.\dist\bob-pilot.exe init
$pilot = Join-Path $env:LOCALAPPDATA 'bob-pilot\bin\bob-pilot.exe'
& $pilot connect --json
& $pilot mcp --self-test
```

将 [mcp-snippet.json](mcp-snippet.json) 中的 `bob-pilot` 条目合并到宿主的 `mcpServers`，保留其他服务。如果宿主不展开 `%LOCALAPPDATA%`，请使用 `connect --json` 返回的实际可执行文件路径。宿主以 `bob-pilot.exe mcp` 启动 stdio 服务，共 28 个工具。

连接后先调用 `pilot_doctor` 读取 `capabilities`。工作 Edge 未就绪时，探测本身不会启动浏览器。宿主应读取动作结果的 `execution_status`，仅 `confirmed` 表示观测到独立证据。遇到 `partially_dispatched` 时先检查 `completed_steps` 或 `filled_count`，避免重复提交。详见[回执约定](../../docs/FEATURES.md)。

## 可选参数

`pilot_desktop_zoom_crop` 接受 `ocr=true`，返回局部图和本机识别结果。`pilot_browser_act` 增加 `recipe_list`、`recipe_validate` 和 `recipe_replay` 动作。调用前检查 `pilot_doctor.capabilities`，写操作后结合 `execution_status`、已完成数量及读回证据判断是否继续。参见[配方格式和回执约定](../../docs/FEATURES.md)。
