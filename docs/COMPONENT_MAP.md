# BobPilot — 模块与代码地图（COMPONENT_MAP）

> 逻辑架构见 [ARCHITECTURE.md](ARCHITECTURE.md)；本表仅反映真实文件落点与实现状态。

| 路径 | 职责 | 当前状态 |
|---|---|---|
| `src/bob_pilot/__init__.py` | 包版本入口 | `implemented` |
| `src/bob_pilot/doctor.py` | 零依赖 Windows 环境探针（DPIv2、虚拟桌面多屏坐标、CLI 与可选库检查） | `implemented` |
| `src/bob_pilot/host/__init__.py` | 托盘、热键命令栏、低级钩子急停、鼠标让出、状态悬浮条 | `stub` (P1/P4) |
| `src/bob_pilot/perception/__init__.py` | L0 CDP/Playwright、L1 独立 UIA Worker、L2 DXGI/OCR、L3 ROI/SoM | `stub` (P1/P2) |
| `src/bob_pilot/executor/__init__.py` | 语义动作优先、焦点锁、物理点击前 `ElementFromPoint` 校验 | `stub` (P1) |
| `src/bob_pilot/runtime/__init__.py` | 决策状态机、滑动窗口旧图清理、状态指纹防死循环、动作后校验、配方重放 | `stub` (P2/P4) |
| `src/bob_pilot/router/__init__.py` | OpenAI 分层模型路由与预算硬熔断账本 | `stub` (P2) |
| `src/bob_pilot/security/__init__.py` | 确定性 YAML Action Gate、密码框与敏感窗隐私脱敏 | `stub` (P3) |
| `src/bob_pilot/mcp_server/__init__.py` | 仅监听 `127.0.0.1` 的受控 Desktop MCP Server | `stub` (P3) |
| `policies/default_policy.yaml` | 默认预算、四级风险动作策略与隐私黑名单配置 | `implemented` |
| `tests/test_doctor.py` | `doctor` 探针单元测试（`unittest` 零依赖） | `implemented` |
| `docs/evidence/` | 脱敏测试与验收证据目录 | `ready` |
