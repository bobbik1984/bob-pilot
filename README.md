# BobPilot (`bob-pilot`)

> 面向普通无独显 Windows 10/11 PC 的轻量桌面 GUI 执行器官（Bob `0.1 - 1 - X` 生态伴生独立仓库）。
>
> Pure-Rust single-binary (`bob-pilot.exe`, zero Python/Node/OpenCV/Playwright runtime dependencies) with Structure-first (`CDP` / `UIA` / `TSV`), pixel-on-demand (`zoom_crop`), deterministic human gates, native WebView2 settings window, and **28-tool** stdio Desktop MCP Server.

## 定位

- **独立版（桌面悬浮球 HUD + 原生设置窗口）**：开箱即用的纯黑白灰斐波那契原子球桌宠（亚像素抗锯齿胶囊 + 原生语音输入）与无边框 `960×840` 原生 WebView2「高级设置」窗口（内置 8 家主流服务商与 21 个视觉/结构化模型矩阵）。
- **Agent 引用版（标准 stdio MCP Server）**：同一单二进制提供 `bob-pilot.exe mcp`（**28 工具**，无公网端口、无需配对码），可直接供 Antigravity、Codex CLI、Claude Code、Cursor、DeepSeek Harness 等自主接入调用。
- **生态延伸**：遵循 Bob `GENOME` 软骨协议，独立演进并保留未来挂载至 Bob `1` / `X` 与 Even Realities G2 智能眼镜 HUD 的能力。

## 快速开始（纯 Rust 单二进制主力版）

在仓库根目录执行（PowerShell）：

```powershell
# 0. 编译并无损热同步单二进制到 dist\ 与 %LOCALAPPDATA%\bob-pilot\bin\（不会中断在线 MCP 会话）
.\scripts\build-rs.ps1 -Offline

# 1. 新电脑一键幂等初始化（安装稳定路径 + 生成 AGENTS.md / SKILL.md + 自检）
& "$env:LOCALAPPDATA\bob-pilot\bin\bob-pilot.exe" init

# 2. 启动独立桌面悬浮球 HUD（右键 →「高级设置与模型…」打开无边框设置窗）
.\scripts\launch-hud-rs.ps1

# 3. 单独打开「高级设置」窗口（管理 8 家模型密钥、思考深度、权限与用量）
& "$env:LOCALAPPDATA\bob-pilot\bin\bob-pilot.exe" console

# 4. 让任意 AI Agent 自主读取接入契约并完成 MCP 配置
& "$env:LOCALAPPDATA\bob-pilot\bin\bob-pilot.exe" connect --json

# 5. 运行 MCP 自检与 Rust 全量单元测试
& "$env:LOCALAPPDATA\bob-pilot\bin\bob-pilot.exe" mcp --self-test
cargo test --manifest-path .\rust\Cargo.toml --offline
.\scripts\regression-rs.ps1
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
