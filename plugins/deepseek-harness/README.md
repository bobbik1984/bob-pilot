# DeepSeek Harness / PC `bob-agent` 插件接入指南

`bob-pilot` 同时支持两种形态：

1. **独立桌面可视化前端（零依赖 Antigravity / Codex）**
   ```powershell
   .\scripts\launch-ui.ps1
   # 或：
   $env:PYTHONPATH="src"; python -X utf8 -m bob_pilot.cli ui
   ```
   打开后在右上角 **设置 / 大脑** 中选择 **OpenAI API / Google Gemini API / DeepSeek API / 任意兼容接口** 并填入 Key 即可独立使用。

2. **作为插件接入 DeepSeek Harness (`dsh`) / PC `bob-agent`**
   将同目录 [mcp-snippet.json](mcp-snippet.json) 中的 `bob-pilot` MCP 配置复制到你的 DSH 或 `bob-agent` MCP 设置中（替换 `<path-to-bob-pilot>` 为真实仓库路径），即可直接复用全部 16 个受控工具（含微信零 UIA 多模态截屏与内存裁图、工作浏览器持久化操作、确定性安全门禁与预算熔断）。
