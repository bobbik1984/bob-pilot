# P2 自主冲刺与双端 MCP 接入验证证据（2026-12-19）

> 范围：`bob-pilot` MCP 正式接入 Antigravity 与 Codex CLI、P2 依赖安装（`imagehash` / `dxcam` / `mss`）、P1 遗留加固、通用桌面视觉兜底、飞书双轨、`$0` 配方重放、多池路由、友好 CLI 以及双模型（Gemini Neon 4 High + Codex Astra 6.3）独立审查修复。

## 1. 环境与 MCP 双端接入验证

- Python：`3.13.7`；新装依赖：`imagehash 5.0.3`、`PyWavelets 1.10.0`、`dxcam 0.3.0`、`mss 10.2.0`。
- 本轮外部商业 API 消耗：**`$0.00`**。
- **Antigravity MCP**：已写入配置并保留既有 `google-colab`，JSON 解析校验通过，工具组：`['google-colab', 'bob-pilot']`。
- **Codex CLI MCP**：已写入配置并保留既有 `node_repl` 与 `google_colab`，Python `tomllib` 解析校验通过，工具组：`['node_repl', 'google_colab', 'bob_pilot']`。
- 变更前均已备份原配置文件至会话 scratch 备份目录。
- **真实子进程 stdio JSON-RPC 握手验证**：`test_real_mcp_stdio_handshake_and_tools_list` 通过（`initialize` + `notifications/initialized` + `tools/list` 完整返回全部 **15 个 MCP 工具**）。

## 2. 双模型独立审查与已修问题

- **Gemini Neon 4 High**（Antigravity 原生子代理 `6a982384-732b-48cf-a841-2748ead39eea`）
- **Codex Astra 6.3**（`codex-cli` 会话 `01a28e57-276d-7873-a2a7-f0015d02faa6`）

已一次性修复全部 P0/P1 高危发现：
1. **P0** `desktop_vision.py`：WinRT OCR 临时路径改为通过环境变量 `$env:BOB_OCR_IMAGE_PATH` 传入，彻底消除 PowerShell 命令注入；清理临时文件捕获 `PermissionError`。
2. **P0** `policy.py`：修复 `_check_im_guardrails` 误拦 `feishu_api` / 飞书网页版的 bug，收紧飞书桌面端禁用范围，并移除 WeChat `channel != "clipboard"` 豁免。
3. **P0/P1** `server.py` & `wechat_copilot.py`：`wechat_capture_readonly` 对空/不可验证进程名 fail-closed，且要求微信位于前台防遮挡抓拍；`desktop_capture_diff` 抓屏前先校验真实前台窗口提权与隐私黑名单。
4. **P1** `safety.py` & `wechat_copilot.py`：全部 Win32 调用切换 `ctypes.WinDLL(..., use_last_error=True)` 与显式 `wintypes.HANDLE` 防 64 位截断；进程/提权探测失败一律 fail-closed。
5. **P1** `policy.py` & `model_router.py`：`BudgetLedger` 强化 `isfinite >= 0` 与必填字段校验、损坏后禁止 `record_spend` 覆写、使用唯一临时文件原子替换；路由器在账本损坏时 fail-closed；`probe_openai_models` 固定官方 `base_url`、加超时并脱敏报错。
6. **P1** `recipes.py`：`save()` / `load()` 统一校验敏感词/URL Scheme/Origin；重放时强制 `http(s)` 与 `recipe.origin` 匹配、URL 参数编码、缺参报错、唯一精确标签匹配，且不再重置 `loop_breaker`。
7. **P1** `server.py`：`browser_open` 在 `PAUSED_FOR_HUMAN` 时拒绝重开绕过；`recipe_replay` 在浏览器未打开时返回结构化错误并记审计。
8. **P1** `cli.py`：`BobPilotMcpService()` 改为懒加载（保证 `doctor` 零依赖）；`wechat-check` 统一走受控服务方法。

## 3. 未验范围（待人类实机体验与 P3 决策）

- 真实个人网页后台登录态复用与验证码 HITL 接力实测
- 真实微信 PC 4.0 前台窗口运行 `wechat-check` 实测
- 如需接入真实按量 OpenAI 视觉 API，需由用户显式提供 Key 执行只读 `/v1/models` 核对
- `dxcam` 多显示器差异归并与 `BudgetLedger` 跨进程文件锁、MCP `hitl_resume` 人工令牌列为 P3 加固项
