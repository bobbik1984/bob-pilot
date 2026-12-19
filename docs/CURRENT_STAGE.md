# BobPilot — 当前阶段与施工合同（CURRENT_STAGE）

> **当前阶段**：**P0 / P1 / P2 全部完成并获实机验收；P3 核心模块已全部交付（`80` 项回归 + 双模型审查加固），仅余真机外设可选联调**

## 1. 已完成里程碑

- `[x]` **P0**：建仓、PDLC 文档、GitHub 远端绑定、`bob_pilot.doctor`
- `[x]` **P1**：`BP-D-005` 路线翻转、Playwright Work Profile 持久化、混合感知/HITL、确定性 `ActionGate` & 脱敏审计、双轨焦点锁 & 急停 & 防死循环、stdio FastMCP Server、零 UIA 微信副驾
- `[x]` **P1/P2 实机人工验收**：隔离工作 Edge 打开飞书网页版通过；微信 PC 4.0 前台零 UIA 截屏（`1095×1014` 内存抓图不落盘）与 3 项隐私剪贴板草稿通过；Antigravity 原生 `call_mcp_tool` 调用 `pilot_doctor` / `pilot_budget_status` 通过
- `[x]` **P2**：`desktop_vision.py`、`feishu_connector.py`、`recipes.py`、`model_router.py`、`cli.py`、双端 MCP 接入（15 工具）、双模型审查加固
- `[x]` **P3**：
  - `BudgetLedger` 跨进程文件锁 + `threading.Lock` + 跨期滚动防覆盖
  - HITL 单次 `resume_token` 私有化（MCP 强制令牌、URL 脱敏、退时清理）
  - `feishu_connector.py` 凭据完整性区分（`api_credentials_ready`）
  - `perception/shallow_uia.py`（独立子进程 + HWND 真实身份反查 + `depth<=2 / controls<=25` + 密码脱敏）
  - `host/voice_ptt.py`（零独显 PTT 状态机 + 半双工 TTS 降敏 + 10s 自动休眠）
  - `host/hud_bridge.py`（Even Realities G2 3 行/36 字脱敏 HUD 卡 + 会话令牌认证 + 双击急停）
  - 双模型独立审查（Gemini Neon 4 High + Codex Astra 6.3）全部 P0/P1/P2 修复

## 2. 后续可选真机联调

- `[ ]` Even Realities G2 手机 Even Hub `.ehpk` 桥接联调（可参考 `python -X utf8 -m bob_pilot.cli hud-preview`）
- `[ ]` 可选安装 `sounddevice` 接入真实麦克风与 OpenAI 流式 STT
- `[ ]` 待 `bob-agent-next` `WP-E4` MCP 客户端就绪后直接挂载为 Bob `1`/`X` 执行器官
