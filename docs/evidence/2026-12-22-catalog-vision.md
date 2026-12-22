# 视觉目录和手动刷新验收

2026-12-22，在现有工作区使用 `scripts/build-rs.ps1 -Offline -CandidateOnly -CandidateTag vision`。仅生成 `dist/bob-pilot-vision-preview.exe`，2,743,296 字节，SHA-256 `6f5ea50500b640cd8b8953f99d2a3122ef5b173b76c7178539e9c7857cf57280`。未更换正式版，未重启 HUD 或 MCP。

- Rust 离线测试 138 通过，1 项付费测试跳过。含刷新接口认证、有效缓存强制重取、损坏保留、失败退避旁路、本地优先与视觉三态。构建与测试无编译警告。
- 隔离回环测试通过。匿名请求、失败保护、来源隔离、慢响应约 3.82 秒回退、MCP 自检 28 工具。
- 公开目录按 13 家、30 条线路计，25 条原厂与 5 条转接。29 条支持图片输入，1 条明确不支持。2 条原生 Messages 仅保留元数据。候选版可用列表为 28 条。两个旧候选版也能解析全部 30 条。
- 公开目录与源站 SHA-256 均为 `35f366a47854dab5c047bcf0177d97ac2c38284fed0640a79d0ed988c562c62b`。临时状态目录执行 `catalog --refresh` 返回 updated，复读缓存成功。核对 117 个显式思考参数和 Terra 的 Responses 路由。
- `node scripts/check-thinking-ui.cjs <models.json>` 使用模拟 DOM 检查 289 次档位和预览、分组、筛选、重复点击与失败恢复。未验证实际 WebView2 布局，未新增付费视觉实测，未发送桌面截图。厂商公开能力与账号实测分开记录。


## 正式分发验证

经确认后运行 `scripts/build-rs.ps1 -Offline`。正式版、稳定安装和视觉候选版三份 EXE 与上方 SHA-256 一致，未终止已有 HUD 或 MCP。离线单测 138 项通过、1 项跳过，隔离回归 12/12 组通过。稳定路径隔离运行 MCP 自检 28 工具、doctor、HUD 400 毫秒冒烟，均退出 0。实际订阅首次刷新失败并保留旧缓存，再次刷新成功，复读缓存确认 30 条及 Terra 的视觉能力。

`dist/bob-pilot-0.2.0-windows-x64.zip` 仅含 `bob-pilot/bin/bob-pilot.exe` 和 `bob-pilot/models.json`。快照由注册表导出，已比对公开版本哈希。隔离解压到临时用户目录后，catalog 返回 local、30 条记录、28 条兼容线路，MCP 自检和 doctor 通过。空白用户目录单独运行 EXE 返回 builtin、12 条预设。分发包 SHA-256 为 `9f1be0c791100b96f439f0f3ce0ab9c178788e23e6a9b9f4d0f3a020e11c5746`。本次未上传二进制或推送源码。
