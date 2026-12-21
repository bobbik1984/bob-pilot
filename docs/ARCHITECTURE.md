# BobPilot — 系统架构与不变量（ARCHITECTURE）

> 修订：2026-12-21（按 `BP-D-021` 补充人机协同分层、防覆写对账、弹窗接力与热键/控制台安全不变量；核心路由延续 `BP-D-005`）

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

## 3.5 人机协同状态机、防覆写对账与弹窗接力（`BP-D-021`）

1. **通道隔离原则（后台真并行，前台才礼让）**：
   - 后台通道（隔离/CDP 网页、只读感知、API 请求、模型推理中）不占用用户物理光标、键盘与前台焦点，**绝不因用户动鼠标或打字而中断/暂停**。
   - 仅当执行器即将或正在注入**前台共享物理键鼠**时，才启用冲突礼让与焦点保护。
2. **三档人机控制状态**：

   | 状态 | 触发条件 | 队列与断点行为 | 恢复方式 |
   |---|---|---|---|
   | **`Yield`（临时礼让 / 软暂停）** | 前台物理写入瞬间检测到用户有效输入（点击/按键/明显位移） | 立即松开当前按住的键/按钮，保留任务上下文与进度，不丢记忆 | 未切窗且停手约 1–2 秒可礼貌接上；持续操作或切窗则转入 `Paused` |
   | **`Paused`（主动暂停）** | 用户点「暂停」、说“等一下”、或长时接管电脑（小球变橙色） | **冻结并丢弃未执行的旧物理动作队列**，拍轻量“暂停锚点”，保留目标与已验证进度 | 点橙球 / 发“继续”或实时纠偏；恢复首步必先只读对账 |
   | **`Stopped`（彻底停止 / Kill）** | 用户点「停止」、按 `Esc`、或触发全局急停 | 立即中止任务并清空待执行队列 | 不会自动恢复，需重新下达新任务 |

3. **双快照对账与 `HUMAN_EDITED` 写保护锁**：
   - 暂停瞬间采集轻量本地锚点（零大模型调用）：网页表单值哈希（密码框仅记空/非空）、L1 表格 TSV 区域快照、L2 UIA/局部区域哈希及已确认步骤列表。
   - 恢复后的第一步强制执行只读重看并与暂停锚点做确定性 Diff，识别出用户新增或修改的字段/单元格。
   - 凡被 Diff 标记为人工编辑的目标，在本次任务剩余生命周期内贴上 **`HUMAN_EDITED`** 保护锁：批任务（`sheet_fill_cells` / `desktop_batch`）自动跳过已填/已改项；单步写入（`desktop_type` / `web_bg_type`）默认拒绝覆盖，仅在用户显式指定覆盖时放行；同步将变更摘要喂给模型。
4. **弹窗/验证挂起（`WAITING_FOR_HUMAN`）与 L0 轻唤醒接力**：
   - 遇到登录页、验证码、模态确认或必填项报错时，任务不报错退出，而是封存主线断点（原窗口/标签页、阻塞前最后步骤、总目标）并进入 `WAITING_FOR_HUMAN`。
   - 后台运行零 Token **L0 本地哨兵**监测解除条件（模态弹窗关闭且焦点回主窗、URL 回跳原业务域、必填项已补齐）。条件满足且用户停手约 1.5 秒后：
     - **默认档（轻唤醒）**：小球柔和提示“已检测到处理完成，点我/按快捷键继续”，绝不突袭抢鼠标；
     - **可选档（自动接续）**：熟悉流程可开 2 秒轻倒计时后自动接上，倒计时内动鼠标立即退回手动。
   - 接回主线后必须先观察当前状态是否已被用户顺手推进或提交，**严禁机械重放阻塞前的点击/提交动作**。
   - **隐私红线**：密码框、验证码与敏感窗口只监测状态跃迁（空→非空、关闭、跳转），向模型仅回传 `human_step_completed: true`，绝不读回或外发明文。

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
- **前台热键与控制台隔离不变量（`BP-D-021`，已通过本地隔离验证）**：
  - `hud` 模式必须脱离共享控制台（`FreeConsole()` / `SetConsoleCtrlHandler` 且启动脚本用独立进程拉起），防止 `Ctrl+C` 或关终端触发 `CTRL_C_EVENT` / `CTRL_CLOSE_EVENT` 终止进程并导致修饰键残留；
  - 短组合键按下与逆序释放合并入同批 `SendInput`，按实际返回数量补偿释放确实按下且未释放的键，失败即停禁止自动重放；
  - `desktop_hotkey` 强制校验目标窗口不得属于自身 `bob-pilot.exe` 进程或宿主控制台，并将 `alt+space` 列入保护避免误隐藏自身 HUD；
  - 正常退出前先阻止新动作、触发取消并等待在途输入片段完成释放清理；
  - 在 `main()` 注册 `std::panic::set_hook` 写入极简崩溃面包屑（覆盖 `panic = "abort"`），Win32 回调内统一使用 `try_borrow_mut()` 避免 `RefCell` 重入；
  - 非视觉模型（`vision: false`）禁止无 `hwnd` 的盲发快捷键。

## 6. 三池额度合规分工

- **OpenAI 每月赠送 `$100` API**：运行时视觉与分层决策主力（日软限 `$2.8`、月 `$80` 降级、`$95` 硬熔断）。
- **Antigravity Ultra 100 / ChatGPT Pro 100（Codex CLI）**：仅通过官方客户端与标准本地 stdio MCP Server 协作，零 OAuth 抽取。
