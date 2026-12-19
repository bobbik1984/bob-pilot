# P4 可视化桌面前端与 BYOK 多大脑验证证据（2026-12-19）

> 范围：`bob-pilot` 独立可视化桌面 UI、BYOK 多服务商大脑配置（OpenAI / Gemini / DeepSeek / 自定义兼容）、微信多模态回传与内存框选裁图、独立 ReAct 工具循环、DeepSeek Harness / PC `bob-agent` 插件指南。

## 1. 核心验证

- **全量回归**：`PYTHONPATH=src python -X utf8 -m unittest discover -s tests -v`（92 项，含本地 HTTP `127.0.0.1` UI 服务端、DNS Rebinding `Host` 头拒绝、BYOK 切服务商清旧 Key、ReAct 循环、微信零 UIA AST 与裁图防穿越/防保留名/防覆盖、真实 Edge E2E、MCP stdio 16 工具握手）。
- **外部商业 API 消耗**：**`$0.00`**。

## 2. 独立安全审查与已修问题

- **Gemini Neon 4 High**（Antigravity 原生子代理 `94b796f6-4939-4356-940c-8ef499ff7105`）：完成并全部修复。
- **Codex Astra 6.3**（本轮 P4 `codex-cli` 只读审查在 300s 超时，诚实记录；P1–P3 三轮审查均已完成）。

已修复关键问题：
1. **P0** `ui/server.py`：增加严格 `Host` 头白名单（防 DNS Rebinding 窃取 session token）、`Origin` 校验与 CSP 响应头。
2. **P1** `router/brain_store.py`：切换 `provider` 或 `base_url` Origin 且未提供新 Key 时自动清空旧 Key 防外泄；远程自定义 URL 强制 `https://`；异常信息显式擦除 `cfg.api_key`（覆盖非 `sk-` 密钥如 Gemini `AIza*`）。
3. **P1** `ui/static/index.html`：发送后立即重置 `lastWechatMeta`，杜绝后续无关聊天静默重复上传微信截图。
4. **P1** `runtime/agent_loop.py`：每轮模型调用前复核 `kill_switch`、遇到 `emergency_stopped` 立即停机、捕获工具参数类型转换异常。
5. **P1** `perception/wechat_copilot.py`：`save_crop_safely` 拒绝 Windows 保留设备名（`CON/NUL/COM1-9` 等），改为 `"xb"` 独占创建防静默覆盖。
6. **P2** `mcp_server/server.py`：`wechat_capture_readonly` 收紧前台校验为严格 `fg.hwnd == rect.hwnd` 且校验 `fg.pid == rect.pid`。

## 3. 未验范围（待用户实机打开体验）

- 用户双击 `.\scripts\launch-ui.ps1` 或运行 `python -X utf8 -m bob_pilot.cli ui` 并在「设置 / 大脑」填入真实 API Key 实测自由对话与微信多模态识图。
- 在 DeepSeek Harness 或 PC `bob-agent` 中加载 `plugins/deepseek-harness/mcp-snippet.json` 实测联动。
