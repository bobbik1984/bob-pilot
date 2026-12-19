# BobPilot — 功能与验收标准（FEATURES）

> 只定义用户可观察能力与客观验收标准；阶段归属见 [DEVELOPMENT_ROUTE.md](DEVELOPMENT_ROUTE.md)。

| ID | 功能域 | 核心能力 | 可验证验收标准 |
|---|---|---|---|
| **F1** | Windows 环境探针与坐标基线 | DPIv2 声明、虚拟桌面与多屏负坐标探测、Edge/Chrome 与 CLI/依赖检查 | `python -X utf8 -m bob_pilot.doctor` 退出码 0；多屏缩放坐标映射误差 `< 2px` |
| **F2** | 确定性安全与隐私底盘 | 四级 YAML `ActionGate`（fail-closed）、预算硬熔断账本、脱敏 JSONL 审计、双轨焦点锁、急停 | 30+ 越权/Prompt Injection/微信飞书红线用例 100% 拦截；急停 `< 200ms` 阻断；失焦零误输；秘密/密码脱敏 0 泄露 |
| **F3** | Web 原生主干（Work Profile + 混合感知） | 专用持久化 Profile、AXTree/SoM 压缩（`< 2k tokens/页`）、按需 ROI、滑动窗口旧图清理、HITL 挂起/Resume | 跨重启 Cookie 复用且双 Profile 零串号；搜索/提取/翻页/填草稿/下载本地 E2E 全通；遇密码框/CAPTCHA/`red` 动作自动挂起 |
| **F4** | 本地 Desktop MCP Server | stdio 传输（不暴露公网端口）统一封装策略检查、急停、浏览器操控、微信只读副驾与审计读取 | 全工具经 `ActionGate` 校验与审计；可直接挂接 Antigravity 与 Codex CLI |
| **F5** | 微信 PC 4.0 零 UIA 副驾 & 飞书双轨 | 微信进程外窗口矩形捕获（内存抓图不落盘）+ 隐私标记剪贴板草稿；飞书走官方 API/CLI 或网页版 | 源码 AST 验证零 UIA/零 Hook/零自动发送；实测前台微信 0 崩溃、0 自动退出 |
| **F6** | 通用桌面视觉、配方重放与 Even G2 延伸 | DXGI Dirty Rects + WinRT OCR + ROI/SoM、配方 `$0` 重放、PTT 语音、Even G2 HUD 审批桥接 | 1080p ROI OCR P95 `≤ 500ms`；空闲 `RAM < 180MB`、`CPU < 2%`；HUD 可接收审批摘要并放行/急停 |
