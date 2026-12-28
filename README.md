# BobPilot (`bob-pilot`)

> 面向普通无独显 Windows 10/11 PC 的轻量桌面 GUI 执行器官（Bob `0.1 - 1 - X` 生态伴生独立仓库）。
>
> Pure-Rust single-binary (`bob-pilot.exe`, zero Python/Node/OpenCV/Playwright runtime dependencies) with Structure-first (`CDP` / `UIA` / `TSV`), pixel-on-demand (`zoom_crop`), deterministic human gates, native WebView2 settings window, and **28-tool** stdio Desktop MCP Server.

## 当前源码与正式版

[下载 Windows x64 ZIP（含中文说明）](https://github.com/bobbik1984/bob-pilot/releases/download/v0.4.1/bob-pilot-0.4.1-windows-x64.zip) · [只下载 EXE](https://github.com/bobbik1984/bob-pilot/releases/download/v0.4.1/bob-pilot.exe) · [发布说明与文件校验](https://github.com/bobbik1984/bob-pilot/releases/tag/v0.4.1)

当前正式版 **[0.4.1（基于 RC6c）](docs/CHANGELOG.md#release-041)**。Windows x64 只需双击 `bob-pilot.exe`。首次运行自动生成基础模型目录，引导选择服务商、模型和自己的 API Key。选「稍后设置」后可以直接进入桌宠，整个小球缓慢明暗变化时，点小球即可继续设置。升级时从小球菜单正常退出旧桌宠，替换 EXE 后启动，沿用原配置。

0.4.1 精简了只读问答的提示。读到部分页面时直接显示回答，在标题标注「部分内容待核实」。权限拦截和写入风险仍会明确提示。

[长任务接续](docs/CHANGELOG.md#release-040)可按需开启。开始时输入 `/track 任务内容`，重开后用 `/recover` 查询，再用 `/recover 编号 当前目标` 选择任务。断点默认保存两小时，主动停止会清除断点。

桌宠用「思考中」「查看中」「分析中」「执行中」提示进度。任务结束后，鼠标移回小球，输入框与上一轮保存的回答一起展开，重启后也能回看。点卡片左右两侧的「较早」「较新」切换问答，点底部页码打开目录。

P30 在用户操作其他窗口时等待空档，再短暂借用鼠标，操作后尝试归还。动态列表会重新核对目标。查看未读消息时，打开会话可能标记已读，请确认授权范围。详见[任务核对与限制](docs/FEATURES.md#p30-任务可靠性)。

独立桌宠按设置使用模型，视觉任务可能向其发送相关画面。在本机加密保存对话 7 天、临时文字 2 小时、步骤 24 小时。

右键选择「问答历史」，按时间浏览或在本机搜索。排障和导出请打开「高级设置 → 诊断与日志」。[查看回看规则](docs/FEATURES.md#桌宠回复回看)。

[P22c.1](docs/evidence/2026-12-23-console-frame.md) 修正了高级设置暗色窗口的亮边，改用[透明底图标](docs/assets/bob-pilot-icon-transparent.png)，箭头与左上圆点对齐。

[P22c](docs/evidence/2026-12-23-p22c.md#p22c-release) 在操作结束后将鼠标还到接管前的位置。你接手移动过鼠标时，会保留新的位置。

[P22b](docs/evidence/2026-12-23-p22b.md)支持截图和录屏展示桌宠。悬停点左上角「−」收进任务栏，点任务栏图标还原。识别登录拦截后会暂停，选择「我来登录」或「不用登录」。处理完点小球、输入“继续”，也可以点麦克风说“继续”。

[P22](docs/evidence/2026-12-23-p22.md)增加双屏验收、账号模型核对与实验性单轮音频管道。用 `account-models openai` 或 `account-models deepseek` 主动查询已配置的官方账号。结果仅列本地目录命中项和总数，不能确认赠金抵扣。

本版整合 [P21 办公改进](docs/evidence/2026-12-22-p21.md)，包括桌面 Excel 续填、网页表格读回、鼠标模式和语音建连调整。

沿用 [P20b](docs/evidence/2026-12-22-office-reliability.md#p20b-release) 的慢速 [Logo 操作指针](docs/assets/bob-pilot-cursor.png)与[八点点击反馈](docs/assets/bob-pilot-click-dots.png)。支持[运行时模型目录](docs/model-catalog-schema.md)。本版包括 Agent 自助维护目录、[多步向导、单步协作与指向问答](docs/FEATURES.md#p12)、[按住说话、任务纠偏与连接复用](docs/FEATURES.md#p13)。语音自动模式优先 GPT，未配置时再查 Gemini。转写独立于主力模型，使用云端服务可能计费。语音输入后续单独优化，网络超时及真实麦克风等项目仍待验收。

## Agent First

只拿到一个 EXE 时，先运行 `--help`、`guide`、`constitution` 和 `capabilities --json`。宿主用自己的搜索能力核实模型，按 `catalog guide`、`catalog schema` 与 `catalog example` 生成一条记录。无需预装规则文件或下载全部模型。MCP 仍有 28 个工具，另提供 6 份只读资源。详见 [AF-01 操作与撤销](docs/model-catalog-schema.md#af-01) 和[验证记录](docs/evidence/2026-12-22-af01.md)。

## 定位

- **独立版（桌面悬浮球 HUD + 原生设置窗口）**：开箱即用的纯黑白灰斐波那契原子球桌宠（亚像素抗锯齿胶囊 + 原生语音输入）与无边框 `960×840` 原生 WebView2「高级设置」窗口（通过 [models.json](docs/model-catalog-schema.md) 读取本地或订阅模型，支持离线兜底）。
- **Agent 引用版（标准 stdio MCP Server）**：同一单二进制提供 `bob-pilot.exe mcp`（**28 工具**，无公网端口、无需配对码），可直接供 Antigravity、Codex CLI、Claude Code、Cursor、DeepSeek Harness 等自主接入调用。
- **生态延伸**：遵循 Bob `GENOME` 软骨协议，独立演进并保留未来挂载至 Bob `1` / `X` 与 Even Realities G2 智能眼镜 HUD 的能力。

## 快速开始（纯 Rust 单二进制主力版）

从源码生成正式版并同步到本机安装路径，在仓库根目录运行 `./scripts/build-rs.ps1 -Offline`。仅试用时请按[候选版步骤](docs/CURRENT_STAGE.md#preview)单独构建。候选与正式版默认共享用户配置，隔离验证时请使用独立状态目录。常规构建会同步安装路径。

设置窗口使用 Microsoft Edge WebView2 运行时。首次设置默认只读，发送截图需主动开启。密钥单独保存在本机，请勿填进聊天框或 `models.json`。保存时不自动测试连接，调用模型可能计费。

已有正式版 EXE 时，在文件所在目录执行以下 PowerShell 命令。只有决定安装或更新稳定路径时才执行 `init`。

```powershell
.\bob-pilot.exe doctor
.\bob-pilot.exe mcp --self-test
.\bob-pilot.exe connect --json
.\bob-pilot.exe hud
.\bob-pilot.exe console
```

在 HUD 输入 `/recipe list` 或运行 `bob-pilot.exe recipe list` 可以查看本地网页配方。使用方法、批任务续做、WinRT OCR 与实时模式见[功能说明](docs/FEATURES.md)。本机测试范围及限制见[验收记录](docs/evidence/2026-12-21-p8-followup-verification.md)。

普通 MCP 调用由宿主选择模型。经用户逐次授权后，宿主还可以通过 `pilot_modes` [查询独立版已配置的模型并委托一次文本推理](docs/FEATURES.md#外部-agent-复用独立版模型)。原有客户端正常重连后即可发现新参数。

### MCP 接入片段（Antigravity / Codex CLI）

```json
{
  "mcpServers": {
    "bob-pilot": {
      "command": "C:\\Users\\<USER>\\AppData\\Local\\bob-pilot\\bin\\bob-pilot.exe",
      "args": ["mcp"]
    }
  }
}
```

```toml
[mcp_servers.bob-pilot]
command = "C:\\Users\\<USER>\\AppData\\Local\\bob-pilot\\bin\\bob-pilot.exe"
args = ["mcp"]
```

### 历史 Python 原型（Legacy Reference）

仓库内保留早期 `src/bob_pilot/` Python 原型作为研究对照，不再作为主力安装或 MCP 入口：

```powershell
$env:PYTHONPATH = "src"
python -X utf8 -m bob_pilot.cli doctor
python -X utf8 -m unittest discover -s tests -v
```

## 文档导航

- 工作宪法：[AGENTS.md](AGENTS.md)
- Agent 自助接入规范：[AGENT_CONNECT.md](AGENT_CONNECT.md)
- 当前阶段与施工合同：[docs/CURRENT_STAGE.md](docs/CURRENT_STAGE.md)
- 愿景与定位：[docs/PROJECT_VISION.md](docs/PROJECT_VISION.md)
- 架构与安全不变量：[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- 功能与验收：[docs/FEATURES.md](docs/FEATURES.md)
- 长期路线图：[docs/DEVELOPMENT_ROUTE.md](docs/DEVELOPMENT_ROUTE.md)
- 关键决策记录：[docs/DECISIONS.md](docs/DECISIONS.md)
- 代码与模块地图：[docs/COMPONENT_MAP.md](docs/COMPONENT_MAP.md)
