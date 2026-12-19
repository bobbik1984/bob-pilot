# BobPilot (`bob-pilot`)

> 面向普通无独显 Windows 10/11 PC 的轻量桌面 GUI 执行器官（Bob `0.1 - 1 - X` 生态伴生独立仓库）。
>
> Lightweight Windows Desktop GUI Execution Organ for CPU/iGPU-only PCs — Structure-first (`CDP` / `UIA`), pixel-on-demand (`DXGI` / `OCR` / `SoM`), deterministic human gates, and standard local Desktop MCP Server.

## 定位

- **独立可用（当下）**：作为标准本地 `127.0.0.1` Desktop MCP Server 与低成本 OpenAI API 分层运行时，立即供 Antigravity 与 Codex CLI 合规调用，避免烧毁 ChatGPT Pro / Codex 共享周额度。
- **生态延伸（未来）**：遵循 Bob `GENOME` 软骨协议，不侵入 `bob-bot`（`0.1`）云端轻装仓，也不污染 `bob-agent-next`（`1`）纯 Rust 脑干主干；待主干 MCP 客户端就绪后无缝挂载为 Bob `1` / `X` 的端侧“手脚”，并通过轻量 WebSocket 桥接 Even Realities G2 智能眼镜 HUD。

## 快速开始

在仓库根目录执行（PowerShell）：

```powershell
$env:PYTHONPATH = "src"

# 0. 启动独立可视化桌面窗口（可在设置里填 OpenAI / Gemini / DeepSeek API Key）
.\scripts\launch-ui.ps1
# 或：python -X utf8 -m bob_pilot.cli ui

# 1. 环境自检（零第三方依赖）
python -X utf8 -m bob_pilot.cli doctor

# 2. 打开隔离专用工作浏览器登录一次（不碰你日常 Edge，Cookie 自动持久化）
python -X utf8 -m bob_pilot.cli browser-open --profile work --url https://example.com

# 3. 微信 PC 4.0 零 UIA 只读检测与隐私剪贴板草稿
python -X utf8 -m bob_pilot.cli wechat-check --stage-draft "收到，我稍后核对一下。"

# 4. 其他状态命令
python -X utf8 -m bob_pilot.cli feishu-status
python -X utf8 -m bob_pilot.cli recipe-list
python -X utf8 -m bob_pilot.cli budget-status

# 5. 全量回归测试（含真实 Edge E2E 与 MCP stdio 握手）
python -X utf8 -m unittest discover -s tests -v
```

### MCP 服务（已接入 Antigravity & Codex CLI）

启动命令（stdio 传输，无公网端口）：

```powershell
$env:PYTHONPATH = "src"
python -X utf8 -m bob_pilot.mcp_server.server
```

## 文档导航

- 工作宪法：[AGENTS.md](AGENTS.md)
- 当前阶段与施工合同：[docs/CURRENT_STAGE.md](docs/CURRENT_STAGE.md)
- 愿景与定位：[docs/PROJECT_VISION.md](docs/PROJECT_VISION.md)
- 架构与安全不变量：[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- 功能与验收：[docs/FEATURES.md](docs/FEATURES.md)
- 长期路线图：[docs/DEVELOPMENT_ROUTE.md](docs/DEVELOPMENT_ROUTE.md)
- 关键决策记录：[docs/DECISIONS.md](docs/DECISIONS.md)
- 代码与模块地图：[docs/COMPONENT_MAP.md](docs/COMPONENT_MAP.md)
