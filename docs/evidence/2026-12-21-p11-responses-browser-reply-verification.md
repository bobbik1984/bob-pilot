# P11 Responses API、视觉目录校正、浏览器硬约束与回复卡圆角验证

2026-12-21 · Windows · `dist/bob-pilot.exe` v0.2.0

## 产物信息

- Release LTO 单二进制：`2,644,992` bytes（`2.52 MB`），零编译警告。
- `dist\bob-pilot.exe` 与 `C:\Users\xm_bo\AppData\Local\bob-pilot\bin\bob-pilot.exe` SHA-256 一致：
  `C6349BD5E0F236182E96A41165450D97DDA21930A18D9440B38CF2170F72B5BB`
- 热替换期间未强杀在线 MCP / HUD 会话（`bob-pilot.exe.old.20261221212123`）。

## 改动摘要（`BP-D-023`）

1. **OpenAI Responses API 正式接入**：新增 `rust/src/brain/responses.rs` 并接入 `brain.rs`，OpenAI `gpt-6*` 系列（`gpt-6.1-terra` / `gpt-6.2-sol` / `gpt-6.3-astra`）自动走 `/v1/responses`（`store: false`、扁平工具定义、`input_image`、`function_call` / `function_call_output`、`reasoning.effort`、截断检测与 `usage` 归一化），连通性探测同样走 `/responses`。
2. **模型目录视觉能力校正（保留隐私默认）**：`MiniMax-M4` 与 `qwen3.8-flash` 在 `curated_model_catalog()` 中改为 `vision: true`（1M 上下文）；既有已保存 `"supports_vision": false` 的配置保持原值，不静默发送截图。同步更新工作区全局 SSOT `unified_model_registry.json`（补录 `gpt-6.1-terra` + 标注 `responses`，并为 `MiniMax-M4`、`qwen3.8-flash` 补充 `"vision"`）。
3. **`browser_mode` 执行层硬约束 + 设置 UI**：`ActionGate::check_browser_mode` 统一接入 `brain.rs` 与 `mcp.rs`，`user_edge` 模式下硬拦截 `web_bg_*` / `recipe_replay`（返回 `denied_browser_mode` + `execution_status: "not_executed"`）；`cdp_edge`/`isolated` 硬拦截 `browser_open_url`；`build_system_prompt` 动态反映策略；高级设置「安全与权限」页新增「浏览器策略」分段控件。
4. **HUD 回复卡双层亚像素 SDF 圆角 + 失败原因直显**：`render_reply_card` 改为预乘 BGRA + 外轮廓 SDF 抗锯齿透明圆角，新增 `paint_reply_card_layered`（`UpdateLayeredWindow(ULW_ALPHA)` + GDI 文字绘制后严格在圆角内恢复 `alpha=255`），移除 `apply_win11_round` 与 `LWA_ALPHA` 冲突；扩展 `connection_hint` 覆盖 WinHTTP `12007`/`12029`/`12030`/`12175` 与中断错误，并在 `incomplete_after_tool_error` / `max_turns_reached` 中附带脱敏简短失败原因。

## 离线验证结果

| 检查项 | 结果 |
|---|---|
| `cargo test --manifest-path rust/Cargo.toml --offline` | **125 passed, 0 failed, 1 ignored**（0 warnings） |
| `scripts/build-rs.ps1 -Offline` | 通过（`2.52 MB`，双份 SHA-256 一致） |
| `scripts/regression-rs.ps1` | **12/12 组通过**（`paid_api_calls: 0`） |
| `dist/bob-pilot.exe mcp --self-test` | `ok: true`, `tool_count: 28`, `doctor_ok: true`, `safety_reset_blocked: true` |
| `dist/bob-pilot.exe doctor` | `ok: true`, `winrt_ocr: ready (zh-Hans-CN)`, `cdp_work_edge_ready: true` |
| `dist/bob-pilot.exe hud --smoke-exit-ms 400` | exit `0` |

## 边界说明

- 本次全部验证为离线单元测试、夹具回归与本机冒烟；未发起新的付费外部模型调用。
- `gpt-6.1-terra` / `gpt-6.2-sol` 连续多步工具调用与视觉定位的线上 Responses 端到端实测，以及不同 DPI 下回复卡最终观感，留待用户实机确认。
