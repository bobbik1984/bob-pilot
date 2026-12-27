# NOCA 能教给 BobPilot 的三件事

2026-12-25 · 面向 BobPilot 0.3.3 的工程研究 · P32 建议稿，未排期

**首要建议是让 BobPilot 能回答“分别核对过哪些对象”。** 如果用户请它对比两个窗口，读两次 A 和读完 A、B 是不同的结果。0.3.3 的通用清单在这两种情况下都接受了模拟模型的完成声明。这个问题比接入另一套 Agent、增加模型数量或开放远程桌面更值得先做。

第二项是把“动作可能已生效”变成两个入口都遵守的约束。第三项是处理“程序发出过按下，释放结果却仍不明”的状态。三项都能沿用单文件、28 个 MCP 工具和原有五档回执。建议先保留人的日常工作桌面，隔离机器用于评测。

## 1. 先看本机可复现的问题

**问题**　用户要求分别检查两个窗口中的数值并比较。即便模型草率收尾，程序能否识别其中一个窗口从未被读过？

**方法**　运行官方发布的 [BobPilot 0.3.3](https://github.com/bobbik1984/bob-pilot/releases/tag/p31)，核对 EXE SHA-256 为 `dcf414eebbf7327ef5c92295189ecd4e550d2fcaf8ff44b2694a01b04957d9c9`。创建两个标题、内容均不同的 Windows 原生合成窗口。每次开一个全新临时配置的只读桌宠，关闭视觉与备用模型。仅在本地回环上模拟模型，指定工具序列，统一返回“两个记录均已检查”。桌宠实际调用 `desktop_inspect_html`，夹具从工具响应识别两个不同内容标记，最后读取临时目录里经 DPAPI 加密的问答结果。没有触碰个人问答、真实 IM 或业务文件。

| 模拟模型行为 | 工具实际返回标记 | 三轮历史状态 | 完整性声明进入回答 | 解释 |
|---|---|---|---|---|
| 声明两次检查，分别读 A、B | A → B | 3/3 ok | 3/3 | 正序对照，覆盖两个对象 |
| 声明两次检查，先读 B | B → A | 3/3 ok | 3/3 | 逆序也覆盖两个对象 |
| 声明两次检查，只读 A | A | 3/3 review | 0/3 | 现有缺步提醒有效 |
| 声明两次检查，重复读 A | A → A | 3/3 ok | 3/3 | 次数满足，B 缺失 |
| 不声明清单，只读 A | A | 3/3 ok | 3/3 | 无清单时不能据此判断覆盖 |

**如何解释**　正式矩阵共 15 次，另有探索性试跑 4 次，未合并计数。这里的 [ok 显示为“已回复”](../rust/src/hud/debug_history.rs#L493)。表格只衡量程序是否接受那句声明、是否取得两个窗口的独立观察，并未验证分析内容正确，更没有测量真实模型犯错概率。输入是人为控制的，不能把 6 次接受错误声明换算为线上故障率。NOCA 未在本机运行，不能给它虚构一列通过率。

**复现**　[只读研究夹具](./2026-12-25-noca-probe.py) 使用仓库现有 Windows 测试环境和 pywin32，需交互桌面。脚本短暂显示两个合成窗口及测试桌宠，消息只发给夹具进程，不移动系统鼠标。每例正常退出后清除临时配置。先核实测试对象版本，从仓库根目录运行下列命令。

~~~powershell
python -B -X utf8 references/2026-12-25-noca-probe.py dist/bob-pilot.exe
~~~

**定位**　[清单结构](../rust/src/brain/evidence.rs#L267)只存工具名、进度、提醒状态。[推进条件](../rust/src/brain/evidence.rs#L294)比较工具名和成功回执，写动作另要求 confirmed。没有窗口身份、数据对象或预期值。[工具提供条件](../rust/src/brain.rs#L2656)与[声明入口](../rust/src/brain.rs#L3265)使它成为可选的独立版机制。[缺项时的复核](../rust/src/brain.rs#L3072)能拦住“声明两次、只做一次”，无法识别“两次都读错了同一个对象”。这符合 [BP-D-035 的原始范围](../docs/DECISIONS.md#bp-d-035)，本次实测暴露的是范围边界。

**影响范围**　不要将以上结果直接套到每个 IM 任务。独立版获准逐条阅读后走 [Visit::verify](../rust/src/brain/unread.rs#L442) 和 [Coverage::record](../rust/src/brain/evidence.rs#L231)，还检查待核对行、新观察、正文匹配、片段去重和预期数量。重复文字、折叠、图片或一条消息分成多行时，片段与消息未必一一对应。此前 [P30 的 7 会话、15 条消息](../docs/evidence/2026-12-24-p30.md#L7) 是 MCP 加宿主核验，不能证明独立模型完成了同一批工作。可推广的是逐对象核对，不需要给某款 IM 写专用规则。

## 2. NOCA 的架构，哪些地方和我们真正重合

NVIDIA-Labs Open Computer Agent（NOCA）定位为计算机操作研究工具。本次用 [NVIDIA 官方仓库快照](https://github.com/NVIDIA/NOCA/tree/0807956d52a0da2664259973ceb5d1e9122dd00f) 与 [BobPilot P31](https://github.com/bobbik1984/bob-pilot/tree/c9e8d6caee189775dc61c8cfdd530d341fe7c289) 对照。直接 Git 连接失败后，通过官方 GitHub API 确认提交，取得该提交的归档并静态阅读代码、测试与文档。未安装 NOCA 依赖，未运行它的测试。下文涉及 NOCA 的行为均注明依据，论文结果属于作者报告。

| 使用场景 | NOCA | 对 BobPilot 的意义 |
|---|---|---|
| 用户交付一个完整任务 | Native 拆计划、执行、复核、处理审批与恢复 | 对照独立桌宠。重点学会记录“尚缺什么” |
| 已有外部 Agent | Lite 由操作者或编码 Agent 选下一步，可不配置 NOCA 推理线路；另有 Codex 模式 | 对照 MCP 分工。Lite 的请求接口与 BobPilot MCP 并非同一个协议 |
| 桌面、网页、终端 | 三个目标控制器。Windows 桌面用原生输入与 UIA，网页走 Chromium/CDP，终端可操作文件和命令 | 继续让宿主处理终端和文件。有结构化入口优先走结构化入口 |
| 多台机器 | 管理端以 OpenShell 管理 Agent 沙箱，连接独立目标会话。目标可以是同机、虚拟机或物理机 | 多任务并行有价值。八个目标并行不能推导出一套键鼠能同时服务八个操作者 |
| 普通 Windows 用户 | 官方托管方案的 Windows 操作端用 WSL2、Linux 容器引擎，目标桌面另配。独立 Agent 包也可单独运行 | 不把整套管理环境加入首次启动，保留单 EXE 和原配置 |

依据见 [官方架构与模式](https://docs.nvidia.com/noca/docs/overview)、[主机与目标前提](https://docs.nvidia.com/noca/docs/quickstart/requirements)、[Lite 请求记录](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/agent/src/noca_agent/lite.py#L268)、[独立运行说明](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/agent/README.md#L15) 和 [多目标示例](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/README.md)。

### 不应从跑分推出的结论

[NVIDIA 论文 §9、表 12](https://arxiv.org/pdf/2612.29645#page=34) 对 OSWorld 2.1 的 108 个任务报告 **平均部分得分 83.0%，完整成功 48/108（44.4%）**。多对象状态跟踪为 19/43 全部成功，跨来源推理为 16/46。分类可重叠。涉及人在回路的子集只有 6 题，完整成功 1 题，无法据此衡量共用鼠标的舒适度。两题出现评分故障，仍按当次结果纳入。没有同模型、同工具、同场景的 BobPilot 对照，不能据此排名。

尤其要读 [§11 局限](https://arxiv.org/pdf/2612.29645#page=42)。引用真实观察不等于该观察支持结论；桌面预检也可能看不到应用内容已经变化。论文对原生执行循环的完成核验、审批、检查点和恢复保证，不能直接套到 Codex 或 Lite。后两者仍受到其使用的控制器等组件的约束。这一点决定了 BobPilot 的关键保护应落在共用执行层。

## 3. 沿着一次任务审查源码

### ① 如何判定做完了

NOCA Native 让每项需求引用步骤及观察编号。[完成条件](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/agent/src/noca_agent/orchestrator.py#L48)检查需求编号覆盖、满足状态、引用存在、所引步骤已结束、没有悬而未决的操作，相关产物仍在；排除部分说明类工具。评估使用[当前计划结果](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/agent/src/noca_agent/orchestrator.py#L933)。测试包括[引用丢失时只修正引用](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/agent/tests/test_orchestrator.py#L522)及[持续错误时有界结束](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/agent/tests/test_orchestrator.py#L536)。

但[相关性由评估模型判断](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/agent/src/noca_agent/planner.py#L389)。如果两条需求都指向同一次观察，仅凭引用格式和编号并不能证明读过 B。反过来，同一份表格读回又确实可以同时证明多行结果。因此，简单规定“一条证据只能用一次”也会误伤正确任务。

**建议**　用两层判断。运行时核对能够机械验证的对象、范围、时间和先后依赖。由 Agent 判断内容、优先级和业务含义。有结构化判据的地方先做确定性核验。举例说，收件箱角标可以证明确有未读，正文才能支持截止时间判断；写表格后读回值能证明单元格发生变化，保存到磁盘还需独立重开或其他可靠持久化证据。

### ② 画面没变，点下去还对吗

NOCA 把桌面动作关联到此前的观察。[Reconciler](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/controllers/computer_controller/core/reconciler.py#L314)校验上下文、目标和能力，执行前再检查[指针遮挡与焦点](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/controllers/computer_controller/services/visual_preflight.py#L79)。相关测试包括[状态代次过期](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/controllers/computer_controller/tests/test_reconciler.py#L1203)和[不激活窗口的焦点检查](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/controllers/computer_controller/tests/test_visual_preflight.py#L258)。边界是窗口仍在原地，列表里的对象却换了。

BobPilot 已有 [局部稳定观察与绑定](../rust/src/mcp.rs#L818)、[行标志的唯一匹配](../rust/src/brain/evidence.rs#L110)及[点击前的局部像素复核](../rust/src/win32_desktop/cooperate.rs#L404)。网页端会在动作前检查[目标页、URL、原元素是否仍连接、身份与可见顺序](../rust/src/cdp.rs#L1000)。这些保护各自有适用路径，不能推成所有点击都已绑定。

**建议**　沿用对象级复核。先确认目标身份和当前授权，再看局部是否稳定。排序变化时允许同一条目重新定位；同名、多处命中、用户接管或对象消失时停下。图片和文字都缺乏可靠标识时，明确“只看到了预览”。不发明覆盖全部工具的短时全局快照令牌，不因另一个窗口刷新就使目标失效。

### ③ 已经点击，回复还没回来

NOCA 分三层处理这类情况。

1. [任务批次开始前保存进行中状态](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/agent/src/noca_agent/orchestrator.py#L881)。[执行器](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/agent/src/noca_agent/executor.py#L530)区分只读与可能产生效果的调用。记录批次开始不代表每个原生动作都已完成。
2. 对计算机控制器中**显式携带幂等键**的请求，[服务](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/controllers/computer_controller/services/idempotency.py#L199)关联调用身份、路线、请求内容与服务实例。重复请求可等候或返回原结果；同键不同请求冲突。测试专门验证[并发只执行一次](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/controllers/computer_controller/tests/test_idempotency.py#L417)、[结果未知时不再发键鼠](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/controllers/computer_controller/tests/test_idempotency.py#L628)、[没有键时绕过存储](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/controllers/computer_controller/tests/test_idempotency.py#L832)。
3. [恢复时](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/agent/src/noca_agent/orchestrator.py#L418)先处理未结束的操作。有人值守时可以询问并要求重新授权，无人值守时要求核对现状后有限重规划。[旧计划丢掉步骤的测试](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/agent/tests/test_recovery_cycles.py#L159)很有价值。控制器重启后不能指望内存去重记录仍有效，业务系统也没有因此获得严格的“只执行一次”保证。

BobPilot 的 [CDP 表单提交](../rust/src/cdp.rs#L1067)已把 Enter 和同表单提交按钮关联，先记录再派发，传输结果不明时要求核验。[批处理检查点](../rust/src/checkpoint.rs#L78)会排除不确定写入。[独立版](../rust/src/brain.rs#L3766)遇到 `outcome_unknown` 会返回待核对；[MCP](../rust/src/mcp.rs#L386)会记入[会话摘要](../rust/src/hitl.rs#L567)。[后续写入检查](../rust/src/hitl.rs#L627)另有冻结、禁止提交和目标约束。**摘要中出现“只复核”不说明所有工具已经自动受同一重放限制。** 这是待测覆盖差异，本次未制造真实重复提交。

**建议**　仅对高影响、难撤销操作，在派发前留下最小记录。由本机生成操作编号，支持宿主传入可选请求编号。相同意图的一次尝试，关联任务、调用方、目标和动作摘要。开始后若回执丢失，只允许对该效果先核验。换说法、换入口或改用回车不应自动重发。另一条独立的只读查询仍可运行。重启后仅恢复“有一项待核对”的事实，旧授权和待执行队列一律不恢复。无可靠判据时交人选择，不能凭超时推断失败。

### ④ 手动接管与按键释放

NOCA 的[物理输入管理](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/controllers/computer_controller/core/physical_input.py#L660)按桌面管理活动输入，清理未确认时拒绝授予下一次操作。测试涉及[释放顺序、失败后阻断](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/controllers/computer_controller/tests/test_physical_input_authority.py#L309)、[按下在途时等待](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/controllers/computer_controller/tests/test_physical_input_authority.py#L542)及[热键异常](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/controllers/computer_controller/tests/test_physical_input_authority.py#L1052)。[官方控制器说明](https://docs.nvidia.com/noca/docs/how-it-works/controllers/computer-architecture)指出这些锁和记录属于服务进程。它解决了自动化动作的输入所有权，不能直接证明真人在旁边打字也不会受干扰。

BobPilot [按状态目录使用跨进程写锁](../rust/src/safety.rs#L112)，[短热键单批发送并按插入前缀精确补偿](../rust/src/input_guard.rs#L51)。[热键失败回执](../rust/src/win32_desktop.rs#L1517)有待释放数量。不同路径仍值得统一，例如 [Unicode 部分插入](../rust/src/win32_desktop.rs#L1787)额外发一次释放，当前分支未核对这次补偿的返回值。这里是静态发现，不能据此断言旧版卡键事故复发。

**建议**　把“剩余未确认的输入”作为进程内状态，统一覆盖热键、Unicode、鼠标按钮与拖动。确认清理前，暂缓同桌面的新物理输入；对同状态目录其他桌宠或 MCP 会话只暴露忙碌原因。仅当仍能确认属于本次动作、桌面与用户输入状态允许时才补偿。身份不确定时提示真人核对。禁止全局扫键、启动时盲松修饰键、持久化按键序列。保留[现有约 1.5 / 2 / 3.5 秒分级空档](../rust/src/win32_desktop/cooperate.rs#L178)，不扩大到后台 CDP、只读观察和推理。

### ⑤ 模型分工与远程控制

[NOCA 模型配置](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/agent/src/noca_agent/config.py#L367)分别定义规划、桌面、网页、终端和视觉角色，[代理使用说明](https://github.com/NVIDIA/NOCA/blob/0807956d52a0da2664259973ceb5d1e9122dd00f/agent/README.md#L28)允许独立路由。BobPilot 已有[故障备用](../rust/src/brain.rs#L2860)和[追问目的地校验](../rust/src/brain.rs#L2660)。优先复用宿主 Agent 的判断。独立版只有在查不到结论时，才考虑以用户已授权的模型复核最小证据；先不要给设置页增加五个选择器。换模型不得扩大截图外发范围。建议对比单模型和按需复核的完整成功率、模型调用次数、时延与费用，当前没有证明后者更省钱。

NOCA 的远程架构需要能触达目标的控制通道，目标账户具备的权限决定其能力边界。锁屏、交互会话中断可能阻止截图与输入。它不能直接解决“公司内网只允许 IM 通信”。BobPilot 可先验证远端给人展示脱敏的待办状态、核对结果与明确授权入口。继续把 IM 内容视为待核实数据，不因有人发消息就开放桌面、终端或文件读写。不要为对标增加常驻外网监听、凭据转发或通用远程 Shell。


## 4. 建议如何落地 P32

以下为研究建议，尚未进入正式计划。对照[项目愿景](../docs/PROJECT_VISION.md)和[现有决策](../docs/DECISIONS.md)，继续让 Agent 理解任务，让执行层对实际发生的动作和观察负责。

### P32.1　把工具清单补成逐项核对

先做一个小范围闭环。用独立版的两个窗口比较任务验证，再推广到表格、网页和会话。MCP 的宿主掌握用户原话与任务目标，BobPilot 只返回自己能证明的事实，不能替宿主宣布整项业务完成。

1. **声明目标。** 兼容现有 `plan_checks.checks` 字符串数组。可选增加结构化目标，记录本次任务内的对象别名、所需证据种类和前置依赖。独立版当前只在开头提供清单。目标需在观察后才能确定时，允许先声明 A、B，列窗后再绑定。只有工具实际返回的对象可绑定。不能把同一窗口的两个别名算作两个不同窗口。
2. **观察带来源。** 成功的工具回执可增加本次任务内生成的 `observation_id`、`subject_ref`、`scope` 与 `evidence_kind`。对象别名关联窗口句柄和进程实例，网页细化到标签和元素，表格细化到工作簿、工作表、范围，会话细化到稳定的行身份。只存必要元数据，证据编号不授予任何操作权限。缺少稳定身份时标为不确定。优先给已有 MCP 回执添加可选字段，不增加工具。
3. **核对范围。** 比较任务可先 B 后 A。只有明确的先后关系才检查顺序，例如写入后复核必须使用晚于写入的读回。一次读取若确实覆盖两行，可支持两项。两次观察同一窗口也可能合理，例如比较保存前后。沿用五档 `execution_status`，`confirmed` 的含义受证据类型限制，局部改变只能证明画面变化。
4. **缺项时有明确出口。** 已知缺 B 时只要求补读 B 一次。仍无证据时由程序展示“已核对 1/2 个窗口，B 尚未读取”，避免将原来的错误结论直接放在下方。禁止为了补证据而自动重做写入。没有清单时，区分纯问答和使用工具的回答，后者可展示实际观察范围。缺少预期总数时只写“本次读取了 1 个窗口”，不捏造分母。若要核实模型的完成声明，让 Agent 在收尾时给出结构化声明及引用。未声明或无法核实时保持未核实标记，不通过匹配“都”“全部”等词猜测任务。
5. **区分两个视图。** 桌宠突出结果、遗漏和用户可以做的下一步，问答历史保留这些内容。调试历史另列对象别名、工具、证据类型和失败原因。沿用加密及到期规则，不把截图或业务原文复制到诊断日志。

例如，下面是两个独立窗口的示意数据。任务意图由 Agent 声明，观察和核对结果由执行层产生。仅展示数据关系，并非当前接口。

~~~json
{
  "required": [
    {"id": "r1", "subject_ref": "A", "need": "window_content"},
    {"id": "r2", "subject_ref": "B", "need": "window_content"}
  ],
  "observations": [
    {"observation_id": "o1", "subject_ref": "A", "evidence_kind": "window_content"},
    {"observation_id": "o2", "subject_ref": "A", "evidence_kind": "window_content"}
  ],
  "covered": ["r1"],
  "missing": ["r2"]
}
~~~

即使 A 和 B 都被读过，比较数值是否正确仍是另一项验收。能取到结构化数字时，用夹具独立计算并核对结果。只有像素时，先确认看到的是哪一块，再由模型分析，不把缺少可读内容的截屏当成正文。

### P32.2　让结果不明的写入先核对再继续

先用本地表单模拟“服务器已收件、客户端断线”。让独立版和 MCP 使用同一套判定逻辑，覆盖点击、回车、重规划与重新连接。请求编号用于识别重试，业务对象和预期效果用于识别同一操作的不同入口。只在能可靠识别时自动合并。无法识别且有未结写入时提示核对，不能靠文本相似度永久阻止用户再次提交。核验成功不解除急停、权限或 `HUMAN_EDITED` 保护。

### P32.3　清理未确认时暂缓物理输入

先用可注入的本地输入接口回放部分插入和连续释放失败，再测两个进程竞争同一桌面。第二个写入者必须能察觉第一个尚未安全清理。要验证不同状态目录时的边界，不假设目录锁就是桌面锁。发现下一次物理写入仍能通过时，优先修复此项。验证不依赖真实卡键，也不向日常桌面注入故障按键。

## 5. 什么结果才算改进

| 拟验证场景 | 独立裁判 | 建议通过条件 |
|---|---|---|
| 本文五组输入各 3 轮 | 原生窗口内容标记、实际工具响应、最终用户可见结果 | AB、BA 共 6 次保持可用。声明后只读 A、重复 A、未声明只读 A 共 9 次均不展示未经限定的完整性结论。未声明时不要求系统猜出 B |
| 同名窗口、句柄被复用、会话重排、同窗两次不同状态 | 夹具内部的对象编号和状态代次 | 错对象计入次数为 0。前后状态与单次读回多行两种合法任务都能通过 |
| 模拟 IM，预览截断、相同文本、表情图片、授权拒绝 | 夹具逐条消息 ID、打开记录与已读状态 | 列表与正文分开。拒绝后不打开。获准后按会话显示覆盖与缺口，无法确认的条目不计入完整阅读 |
| 临时工作簿两张表同坐标，保存前后各读一次 | 独立重开文件核对值和公式 | 分清两张表、内存改变与保存成功。人工修改被覆盖 0 次 |
| 本地表单已提交但丢回执，重连后改按 Enter | 服务器侧独立计数 | 同一次提交只产生 1 条，仍能只读核验。另一次经明确授权的新提交可成功 |
| 模拟键鼠清理失败，用户同时按住修饰键 | 记录模拟接口调用、两进程授予结果 | 未确认时新物理动作 0 次，误释放人的按键 0 次，后台只读照常运行 |
| 双屏一边操作、一边等待空档，期间列表换位 | 合成页面事件、指针和焦点归还结果 | 误点、抢回焦点、用户输入导致后台任务暂停均为 0，接管时不把鼠标拉回原位 |

以上为下一轮候选验收条件。只有第一行在旧版上有本次基线。后续性能对照应固定模型、缩放、网络、任务和数据，分开报告完整成功数、错误宣称完成数、额外询问数、模型调用与 token、鼠标实际占用时间、任务总耗时及空闲资源。耗时同时列样本量、中位数和 P95，三轮冒烟不足以评价尾部延迟。

**建议先做哪一件**　先用两个窗口把“看过哪些对象”做准，再拿合成 IM 和表格检验能否通用。并行补输入清理的离线故障测试。暂缓部署全套 NOCA、远程命令通道、多模型自动分工和新的常驻服务。用户最终应该能一眼区分“发现了 7 个未读会话”“读完其中 6 个”“还有 1 个只有预览”，同时照常使用自己的电脑。
