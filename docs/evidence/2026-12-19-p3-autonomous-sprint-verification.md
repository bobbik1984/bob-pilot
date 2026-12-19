# P3 自主冲刺验证证据（2026-12-19）

> 范围：`bob-pilot` P3 全部核心模块交付、Antigravity ↔ `bob-pilot` MCP 实时调用验证、双模型（Gemini Neon 4 High + Codex Astra 6.3）独立审查修复与全量回归。

## 1. 实时 Antigravity MCP 调用验证

- 通过 Antigravity 原生 `call_mcp_tool` 直接调用 `bob-pilot`：
  - `pilot_doctor`：返回 `os_name=Windows`、`3840x2160`、`dpi_v2_applied=true`、`msedge=true`、`chrome=true`、`dxcam=true`、`imagehash=true`、`mcp=true`。
  - `pilot_budget_status`：返回 `daily_spend_usd=0.0`、`monthly_spend_usd=0.0`、`corrupted=false`。
- 外部商业 API 累计消耗：**`$0.00`**。

## 2. 双模型独立审查与已修问题

- **Gemini Neon 4 High**（Antigravity 原生子代理 `ea311da2-b045-4455-8406-dda1aba55e75`）
- **Codex Astra 6.3**（`codex-cli` 会话 `01a28e68-6d05-7ec2-b9ef-c8eec0bbe9cc`）

已修复全部 P0/P1/P2 高危与关键缺陷：
1. **P0** `browser_session.py`：将 `resume_token` 从公开 `HitlPauseInfo` 移至私有 `_pending_resume_token`（杜绝 `_check_preconditions` 泄露给 MCP 调用方）；`hitl_pending.json` 原子写入并脱敏 URL，`open()`/`close()` 自动清理；`compare_digest` 统一 UTF-8 bytes。
2. **P0** `shallow_uia.py`：在独立子进程 `_run_worker` 内通过 Win32 反查真实 `HWND` 的进程名/标题/提权状态并独立过 `ActionGate`（fail-closed）；密码控件同步脱敏 `name`。
3. **P1** `policy.py`：`BudgetLedger` 加 `threading.Lock` + 跨进程文件锁；`record_spend()` 先 `_roll_periods()` 再 `_load()` 防止跨午夜/跨月覆盖；`check()` 重新加载最新余额并先验 `math.isfinite >= 0`。
4. **P1/P2** `hud_bridge.py`：`_safe_digest_eq` 编码 UTF-8 避免非 ASCII `TypeError`；急停状态下拒绝颁发审批卡/放行/入队语音，并清空在途队列。
5. **P2** `voice_ptt.py`：阻塞 STT 返回后复核 `kill_switch` 与 `_is_tts_playing`，丢弃过期转写结果。

## 3. 未验范围（仅余真机外设体验）

- 真实 Even Realities G2 智能眼镜 `.ehpk` 手机端配对联调
- 真实麦克风输入（可选安装 `sounddevice` + 显式配置 OpenAI STT Key）
- 挂载至 `bob-agent-next` 主干 `WP-E4` 纯 Rust MCP 客户端
