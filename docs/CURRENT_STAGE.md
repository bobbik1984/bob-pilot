# BobPilot — 当前阶段与施工合同（CURRENT_STAGE）

> **当前阶段**：**P0 — 立项与环境基线（Bootstrap）**
> **下一步队列**：P1 — 确定性手脚（需用户确认依赖安装授权与首批目标软件清单）

## 1. P0 已完成基线项

- `[x]` 建立独立仓库 `bob-pilot` 骨架与 PDLC 标准文档体系（`AGENTS.md`、`docs/*`、`todo.md`、`progress.yaml`）
- `[x]` 建立初始确定性安全策略与预算配置文件 [policies/default_policy.yaml](../policies/default_policy.yaml)
- `[x]` 完成零第三方依赖 Windows 环境探针 `src/bob_pilot/doctor.py`（DPIv2、虚拟桌面负坐标、CLI 与可选依赖检测）及单元测试 `tests/test_doctor.py`
- `[x]` 初始化本地 `main` 分支并登记至工作区 `project_registry.yaml`

## 2. P0 待用户拍板 / 待验证项（进入 P1 前）

- `[ ]` **GitHub 远端绑定**：本机未安装 `gh` CLI，待用户选择手动建库绑定 `origin` 或授权安装 `gh` 后推送
- `[ ]` **外部虚拟环境与 P1 依赖授权**：确认是否在 `~/work/code/venvs/bob-pilot` 创建 venv 并安装 `uiautomation`、`playwright`、`pyyaml`、`mcp`
- `[ ]` **首批 5 个高频 Windows 目标软件清单**：确认优先适配与回归测试的 5 个桌面/网页软件
- `[ ]` **OpenAI `$100` API 账户核实**：授权后只读查询 `/v1/models` 与单价，固化实际可用模型名到 `router/` 配置
- `[ ]` **可选参考基准（1 天）**：按需试跑 Dive Makeup MCP 模式作为交互参照系

## 3. Scope、Human Gate 与停止条件

- **允许范围**：本仓库内的文档、策略配置、零依赖 Python 源码及离线单元测试。
- **禁止范围（未获当次明确授权前）**：运行 `pip install` / `winget`、创建外部 venv、推送 GitHub 远端、发起真实商业 LLM/API 请求、在真实办公窗口执行未受控键鼠点击、修改 `bob-bot` 或 `bob-agent-next` 源码。
- **停止条件**：如探针在 Windows 触发异常或策略校验失败，立即停止推进并保留现场报告。
- **回滚**：P0 均为新增本地文件与初始提交，删除本地仓库目录或回滚登记条目即可无损撤回。
