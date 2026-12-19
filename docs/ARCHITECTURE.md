# BobPilot — 系统架构与不变量（ARCHITECTURE）

> 修订：2026-12-19（立项架构基线）

## 1. 总体分层架构

```mermaid
flowchart TD
    Trigger["触发入口 (热键命令栏 / PTT 语音 / MCP 调用 / 未来 Even G2)"] --> Host["Host 宿主层 (托盘 / 急停钩子 / 鼠标让出 / 悬浮条)"]
    Host --> Perception["四级混合感知层"]

    Perception --> L0["L0: Playwright / CDP (5-50ms, 0 视觉 Token)"]
    Perception --> L1["L1: 独立 UIA Worker 子进程 (10-100ms, DPIv2 + CacheRequest)"]
    Perception --> L2["L2: DXGI Dirty Rects (dxcam) + WinRT CPU OCR (30-200ms)"]
    Perception --> L3["L3: ROI 局部裁切 + Set-of-Mark (SoM) 编号"]

    L0 & L1 & L2 & L3 --> Runtime["Runtime 状态机 (滑动窗口 / 状态指纹防死循环 / 配方重放)"]
    Runtime --> Router["Router 多池路由与预算守卫 (Luna -> Terra, 硬熔断)"]
    Router --> Gate["Security 确定性 Action Gate (YAML 策略 + 脱敏遮罩)"]
    Gate --> Exec["Executor 执行层 (CDP/UIA 语义优先 > SendInput 复核点击)"]
    Exec --> Verify["动作后校验 (150-250ms 局部差分 + UIA 状态复核)"]
    Verify -->|"偏离预期/卡死"| Runtime

    MCP["Desktop MCP Server (仅 127.0.0.1)"] <--> Gate
    HUD["Even G2 HUD 桥接接口 (可选 WS)"] <--> Gate
```

## 2. 四级感知与执行栈

| 优先级 | 通道 | 适用对象 | 设计要点 | 目标延迟 |
|---|---|---|---|---:|
| **L0** | Playwright / CDP | Edge / Chrome / 受控 Web 会话 | 独立浏览器 Profile（可置于第二虚拟桌面减少抢前台），DOM 编号直操作 | 5–50 ms |
| **L1** | Windows UIA（独立子进程） | Office、资源管理器、原生 Win32/WPF 软件 | 使用 `CacheRequest` 批量读取；独立 Worker 进程防止老旧软件卡死主进程，超时即杀并重建 | 10–100 ms |
| **L2** | DXGI + WinRT OCR | 微信、Electron 弱 UIA 界面、自绘控件 | 使用 `dxcam` 获取变化区域（Dirty Rects），未变化不推理；Windows 自带 CPU OCR 零独显开销 | 30–200 ms |
| **L3** | ROI 裁切 + SoM 标号 | 未知复杂视觉、画布、弱控件区域 | 仅裁切目标窗口或变化 ROI（缩小分辨率真正降视觉 Token），叠加编号框让模型返回 `target_id` | 0.5–3 s |

## 3. 决策循环与成本控制机制

1. **滑动窗口上下文**：对话上下文中仅保留“系统规则 + 任务目标 + 历史纯文本动作摘要 + 最近 1–2 张截图”；一旦步骤验证成功，立即剥离旧图避免 Token 平方级膨胀。
2. **受控流式与步间刹车**：支持单行原子指令解析（如 `CLICK 12` / `TYPE "..."`），或一次规划 3–5 步短批次；**每步执行后必须执行 150–250ms 轻量校验**（窗口句柄 + 局部像素差分 + UIA 状态），一旦偏离预期立即截断后续指令并重规划。
3. **状态指纹防死循环**：以 `HWND + 规范化 UIA 树哈希 + ROI 感知哈希` 计算状态指纹（忽略时钟、光标、微动画）；同状态同动作连续失败 2 次自动升级策略（语义 → 坐标/SoM → 强模型），第 3 次或检测到 `A → B → A` 循环立即熔断并交回人类。
4. **配方（Recipe）沉淀**：高频成功流程脱敏保存为参数化本地配方，后续直接本地确定性重放（`$0` 模型调用）。

## 4. Windows 工程不变量（强制）

- **DPI 与多屏坐标系**：进程启动必须声明 `PROCESS_PER_MONITOR_DPI_AWARE_V2`（`-4`），内部统一使用物理像素，并结合虚拟桌面原点（`SM_XVIRTUALSCREEN` / `SM_YVIRTUALSCREEN`）正确处理多屏负坐标。
- **UAC 与提权窗口**：检测到目标窗口完整性级别高于当前进程或遇到 UAC 桌面时，立即暂停并提示人工接管，严禁尝试绕过。
- **焦点锁校验**：物理 `click` / `type` 前 10ms 强制校验 `GetForegroundWindow()` 的 `HWND` 与 `PID`，被弹窗或通知抢焦点时立即挂起，绝不误输入。
- **人类优先急停**：挂载低级键鼠钩子（`WH_MOUSE_LL` / `WH_KEYBOARD_LL`），检测到用户主动移动鼠标或键入即自动让出；双击 `Esc` 触发全局紧急停止。
- **隐私脱敏与反注入**：
  - 截屏上传云端前对敏感窗口黑名单本地打黑遮罩；
  - UIA 树读取阶段同步过滤 `IsPassword=True` 控件文本值；
  - 屏幕文字与网页 DOM 严格标记为“不可信观察数据”，不得修改策略或放行授权。

## 5. 确定性 Action Gate（`policies/default_policy.yaml`）

| 级别 | 典型动作 | 裁决方式 |
|---|---|---|
| `green` | 浏览、读取、滚屏、聚焦窗口、提取摘要 | 自动放行并记审计日志 |
| `yellow` | 编辑输入框、填写草稿、新建本地文件、导航 | 轻量状态条提示，支持短窗打断/撤销 |
| `red` | 发送消息/邮件、表单最终提交、删除（优先回收站）、安装、改系统设置 | 强制挂起，推送目标截图/文字摘要，人工显式确认 |
| `forbidden` | 支付确认、输入密码/凭据、修改安全设置、绕过 UAC | 本地策略硬拦截，无绕过开关 |

## 6. 三池额度合规路由与预算守卫

| 额度池 | 角色定位 | 合规边界 |
|---|---|---|
| **OpenAI 每月赠送 `$100` API** | 桌面运行时唯一无人值守引擎（轻量视觉为主、强规划兜底、可选流式 STT） | 本地硬账本：日软限 `$2.8`、月 `$80` 降级、`$95` 硬熔断（留 `$5` 缓冲） |
| **Antigravity Ultra 100** | 架构研发与复杂跨文件/多模态编排主力 | 仅通过官方客户端及本地 `127.0.0.1` MCP Server 协作，零 OAuth 抽取 |
| **ChatGPT Pro 100（含 Codex CLI）** | 核心工程实现、对抗式审查与代码+UI 闭环验证 | 仅通过官方 `codex-cli` / 客户端及本地 MCP 协作，不消耗周额度跑高频点击 |

> 注：实际可用 API 模型清单与单价必须在 Phase 0 通过官方 `/v1/models` 探测核实后写入路由配置，避免硬编码过期型号。

## 7. 扩展接口边界

- **Desktop MCP Server（`127.0.0.1`）**：统一暴露受 Action Gate 保护的原子感知与执行工具，供 Antigravity、Codex CLI 及未来 Bob `1` / `X`（`bob-agent-next`）复用。
- **Even Realities G2 HUD 桥接（预留）**：通过轻量 WebSocket 推送 3 行纯文本审批摘要与执行进度（适配双目 640×350 绿字微 LED HUD），接收手机 Even Hub（`.ehpk`）转发的镜腿/R1 戒指确认、急停与 4-Mic 语音指令。
