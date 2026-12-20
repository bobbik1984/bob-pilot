# P8.3b 本机验收记录

2026-12-21 · Windows · `main` 基线 `2e81939` · [BP-D-018](../DECISIONS.md) · [回执契约](../FEATURES.md)

| 检查 | 实测 |
|---|---|
| `rust/` 下运行 `cargo test --offline` | 66 通过，0 失败，0 忽略，0 编译警告。覆盖五档分类、ROI 复核、旧剪贴板、批执行计数、双入口拦截、密码控件、嵌套脱敏和能力探测。 |
| `.\scripts\build-rs.ps1 -Offline` | 退出 0，Release 编译 0 警告，2,264,064 字节。脚本轮换占用中的旧文件，构建前后的 3 个原 MCP 进程 PID 和启动时间均一致。 |
| `dist\bob-pilot.exe` 与 `%LOCALAPPDATA%\bob-pilot\bin\bob-pilot.exe` | 两份 SHA-256 均为 `70DDD996A118D24783AD12F6623DEDE992EEA905A968C05D641D5DF52DCE1F2A`。 |
| 稳定安装版 `mcp --self-test` | 退出 0，`tool_count=28`，`ok=true`，`safety_reset_blocked=true`。 |
| 稳定安装版 `doctor` | 退出 0，`ok=true`。工作 Edge 未就绪，UIA 平台可用，当前进程未提权，转写通道为 `openai`。返回 UAC、锁屏、微信、飞书和 WSL 边界。 |
| 稳定安装版 `connect --json` | 退出 0，工具数 28。DSH 示例展开后的命令路径与稳定安装路径相同，参数仅 `mcp`。 |
| 稳定安装版 `hud --smoke-exit-ms 1800` | 退出 0，实测约 1.92 秒。 |
| 隔离状态目录的 `dist` 版 stdio | `initialize` 与 `tools/list` 正常，28 个工具。无效网页元素、URL、表格地址和空批次均为 `failed`，表格错误未泄露样例敏感文本。`observe` 和 `tutor` 各拦截 4 类请求，急停拦截后台快照，均为 `not_executed`。进程正常退出。 |

本次验证覆盖离线测试、发布二进制、真实 stdio 协议及 HUD 启停。未在用户的工作表中实际填值，未操作真实密码框或外部网页，未发起付费转写或模型调用。在线旧会话继续运行原映像，新进程加载同步后的二进制。
