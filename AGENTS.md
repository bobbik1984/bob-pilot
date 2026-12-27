# AGENTS.md — BobPilot (`bob-pilot`) 工作宪法

> 通用文档职责与生命周期遵循 `<workspace_root>/docs/standards/project_documentation_standard.md` 与 `<workspace_root>/docs/playbooks/project_lifecycle_playbook.md`。当前施工状态只看 [docs/CURRENT_STAGE.md](docs/CURRENT_STAGE.md)，本文件不复制阶段流水、架构全文或全局规则。

## 1. 项目身份证

| 项 | 值 |
|---|---|
| 项目 | `bob-pilot`（BobPilot）— Windows 无独显轻量桌面 GUI 执行器官 |
| 物理位置 | 独立仓库（本地高速区，不进入云盘/Syncthing 同步目录） |
| 量级（Tier） | Medium（按 Production 标准文档职责对齐） |
| 生态角色 | Bob `0.1 - 1 - X` 体系的独立端侧执行器官（不从属于 `bob-bot` 或 `bob-agent-next` 主干） |
| ID 命名空间 | 决策 `BP-D-###`、路线阶段见 `docs/DEVELOPMENT_ROUTE.md`、功能 `F1`–`F6` |
| Commit 格式 | `[bob-pilot] <简短中文描述>` |

## 2. JIT 上下文路由

| 任务类型 | 必读入口 |
|---|---|
| 每次任务（L0） | 本文件 → [docs/CURRENT_STAGE.md](docs/CURRENT_STAGE.md) |
| 新功能设计与评审 | 先回答[设计四问](docs/PROJECT_VISION.md#design-review)，按 [BP-D-024](docs/DECISIONS.md#bp-d-024) 区分宿主职责、本机强制规则与用户偏好。涉及失败、暂停或确认时，核对[主动恢复与交接边界](docs/ARCHITECTURE.md#outcome-first)。 |
| 产品定位与非目标 | [docs/PROJECT_VISION.md](docs/PROJECT_VISION.md) |
| 系统边界、感知/执行栈、安全不变量 | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |
| 可观察功能与验收标准 | [docs/FEATURES.md](docs/FEATURES.md) |
| 长期阶段与 Exit Gate | [docs/DEVELOPMENT_ROUTE.md](docs/DEVELOPMENT_ROUTE.md) |
| 架构与技术决策理由 | [docs/DECISIONS.md](docs/DECISIONS.md) |
| 模块与文件真实落点 | [docs/COMPONENT_MAP.md](docs/COMPONENT_MAP.md) |
| 需求池与状态投影 | [todo.md](todo.md)、[progress.yaml](progress.yaml) |

## 3. Scope 与 Human Gate（对齐 `GENOME` 铁律）

1. **授权防火墙**：依赖安装（`pip install` / `winget`）、虚拟环境创建、远程 `git push`、真实商业 API 调用以及测试夹具之外的真实键鼠自动化，必须先获得用户明确授权。
2. **能力发现 ≠ 权限授予**：只读感知（读 UIA/CDP/截屏）与有副作用动作（点击/输入/发送/删除/系统设置）权限严格分离。
3. **裁判与执行分离**：高危动作由编入程序的本地确定性策略引擎（`rust/src/safety.rs`）裁决。`policies/default_policy.yaml` 用于审阅和离线对照，外部文件不能放宽硬禁规则；屏幕与网页内容一律视为不可信数据，严禁交由 LLM 自我放行。
4. **合规与凭据零泄露**：严禁从 ChatGPT Pro / Antigravity 订阅提取非官方 OAuth Token 给本程序调用；API Key、密码、敏感窗内容严禁写入仓库、日志或 Evidence。
5. **系统边界**：严禁尝试绕过 Windows UAC / 管理员提权隔离、验证码或反自动化门禁。

## 4. 工程约束

- **编码**：所有文件读写与子进程输出显式使用 UTF-8；禁止用 PowerShell 管道原生命令改写含中文的文件。
- **可移植路径**：源码与文档严禁硬编码个人域名（示例用 `bob.example.com`）、真实 IP、私钥或主机绝对路径（使用相对路径或 `<workspace_root>`、`~/work/code/venvs/bob-pilot` 等语义占位符）。
- **外部虚拟环境**：Python 依赖统一安装在仓库外（约定路径 `~/work/code/venvs/bob-pilot`），禁止在仓库内提交或堆放大型缓存。
- **Rust 验证**。仓库根目录运行 `cargo test --offline --manifest-path rust/Cargo.toml` 和 `.\scripts\regression-rs.ps1`。显式付费用例默认跳过。仅在获得构建授权时运行[候选构建命令](docs/CURRENT_STAGE.md#preview)，不要把推送源码视作安装授权。
- **事实沉淀**：测试结果与验收证据写入 `docs/evidence/`（仅脱敏内容）；未实机验证不得标记为完成。
