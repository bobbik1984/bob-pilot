# BobPilot — 系统架构与不变量（ARCHITECTURE）

> 修订：2026-12-19（按 `BP-D-005` 路线翻转更新为 **Web 原生优先 + 零 UIA 微信只读副驾 + 通用视觉兜底**）

## 1. 总体分层架构

```mermaid
flowchart TD
    Trigger["触发入口 (Desktop MCP stdio / CLI / 未来热键语音 & Even G2)"] --> Safety["安全底盘 (KillSwitch 急停 / 双轨 FocusLock / 确定性 ActionGate)"]
    Safety --> WebCore["P1 主干 (60%): Playwright Work Profile + 压缩 AXTree/SoM + 按需 ROI + HITL 挂起/Resume"]
    Safety --> IM["P1 安全副驾: 微信 PC 4.0 进程外只读截屏(零 UIA) + 隐私剪贴板草稿"]
    Safety --> Feishu["飞书双轨: 官方 OpenAPI/CLI 主轨 + 网页版辅轨 (禁桌面 GUI 点击)"]
    Safety --> Vision["P2 兜底 (30%): 通用屏幕 DXGI Dirty Rects + WinRT OCR + ROI/SoM"]
    Safety --> ShallowUIA["P3 辅助 (10%): 浅层单点 UIA 查询 (禁整树遍历 / 禁微信飞书)"]

    WebCore & IM & Vision & ShallowUIA --> Runtime["Runtime 状态机 (滑动窗口旧图剥离 / 状态指纹防死循环 / 配方重放)"]
    Runtime --> Router["Router 多池路由与预算守卫 (OpenAI $100 API, 日软限/月降级/硬熔断)"]
    Runtime --> Audit["Audit JSONL (敏感凭据与密码脱敏落盘)"]
    HUD["Even G2 HUD 桥接接口 (P3 可选 WS)"] <--> Safety
```

## 2. 感知与执行优先级（Web-First）

| 优先级 | 通道 | 适用对象 | 设计要点 |
|---|---|---|---|
| **P1 主干（60%）** | Playwright / CDP 专用 Work Profile | Edge / Chrome / 飞书网页版 / 无 API 后台 | 使用独立持久化目录（`launch_persistent_context`），不触碰日常 Cookie；默认抽精简交互树 + SoM 标号（`< 2k tokens/页`），按需局部裁图；遇登录/验证码/高危动作自动 `PAUSED_FOR_HUMAN` 挂起并支持一键 `Resume` |
| **P1 安全副驾** | 进程外可见窗口截屏 + 隐私剪贴板 | 微信 PC 4.0 等强风控 IM | **零 UIA、零注入、零后台轮询、零模拟发送**；内存抓图不默认落盘；草稿写入剪贴板并附带“排除历史记录与云同步”标记，由人手 `Ctrl+V` 并回车发送 |
| **P2 兜底（30%）** | DXGI Dirty Rects + WinRT CPU OCR + ROI/SoM | 陌生桌面软件 / 自绘界面 / Canvas | 仅处理变化区域；降低分辨率与局部裁切真正降视觉 Token；滑动窗口仅保留最近 1–2 张截图 |
| **P3 辅助（10%）** | 浅层单点 UIA 查询 | 极少数需要窗口边界或单控件定位的传统软件 | 禁止整树深度遍历；严禁用于微信/飞书 |

> Office（Word / PPT / Excel）明确移出 GUI 点击路线，直接由文件/代码 Agent 处理。

## 3. 双轨焦点锁、急停与防死循环

1. **双轨焦点锁（物理隔离，不混用）**：
   - `WebFocusLock`：绑定 `(context_id, page_id, expected_origin)`，任何页签漂移或跨域跳转即抛 `FocusLostError`。
   - `DesktopFocusLock`：绑定 `(expected_hwnd, expected_pid, expected_process_name)`，动作前 10ms 复核 `GetForegroundWindow()`，被弹窗抢焦点立即挂起。
2. **全局急停（Kill Switch）**：内存原子标志 `< 1ms` 生效（硬门槛 `< 200ms`），支持双击 `Esc` 状态机触发；一旦置位，立即拒绝一切新动作。
3. **状态指纹防死循环（Loop Breaker）**：基于 `(target_id, dom_or_ui_hash, roi_hash)` 计算指纹；同状态同动作连续失败 2 次提示 `ESCALATE`，第 3 次硬停（`HALT_STUCK`），并检测 `A → B → A` 震荡循环（`HALT_ABA_CYCLE`）。
4. **滑动窗口上下文**：永远只保留系统规则 + 任务目标 + 历史纯文本摘要 + 最近 1–2 张截图，避免多步任务 Token 平方级爆炸。

## 4. 确定性 Action Gate 与隐私脱敏（`policies/default_policy.yaml`）

- **核心铁律**：MCP 只是工具协议，不是安全边界；所有通道必须统一经 `ActionGate` 裁决。屏幕与网页内容一律视作不可信数据（`untrusted_source=True` 或企图携带策略覆盖键直接硬拒绝）。
- **四级风险策略（fail-closed，未知动作一律拒绝）**：
  - `green`：自动放行并记脱敏审计日志；
  - `yellow`：放行并提示可撤销/可打断；
  - `red`：必须显式绑定人工确认（`human_confirmed=True`），否则挂起；
  - `forbidden`：**即使人工传确认也硬拒绝**（含 `payment_confirm`、`credential_entry`、`password_change`、`uac_bypass`、`cookie_theft`、`wechat_uia_traverse`、`wechat_hook`、`wechat_bg_poll`、`wechat_auto_send`、`feishu_desktop_click`）。
- **隐私脱敏**：密码框（`input[type="password"]` / `IsPassword=True`）强制替换为 `[REDACTED_PASSWORD]`；黑名单进程/标题（1Password/KeePass/网银/`.env`/支付页等）硬拒绝采集；审计 JSONL 自动脱敏 API Key / Bearer / password 字段。

## 5. Windows 工程不变量

- 进程启动声明 `PROCESS_PER_MONITOR_DPI_AWARE_V2`（`-4`），统一物理像素与虚拟桌面负坐标。
- 遇到 UAC / 管理员提权窗口立即暂停交人工接管。
- 剪贴板写入回复草稿时同时设置 Windows 隐私格式（`ExcludeClipboardContentFromMonitorProcessing`、`CanIncludeInClipboardHistory=0`、`CanUploadClipboardDataToCloud=0`）。

## 6. 三池额度合规分工

- **OpenAI 每月赠送 `$100` API**：运行时视觉与分层决策主力（日软限 `$2.8`、月 `$80` 降级、`$95` 硬熔断）。
- **Antigravity Ultra 100 / ChatGPT Pro 100（Codex CLI）**：仅通过官方客户端与标准本地 stdio MCP Server 协作，零 OAuth 抽取。
