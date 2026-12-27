# 独立版功能验收

[题目和验收条件](cases.json) · [首轮与补测](../../docs/evidence/2026-12-25-acceptance.md)

这个工具只做测试。每题从原始目标、测试窗口范围和安全约束出发，把规划和工具选择交给候选版的 `ask`。不提供答案、定位坐标或操作步骤，不向产品发送裁判结果。产品代码没有测试分支。

<a id="outcome-audit"></a>
## 何时值得占用前台

先写出本次要决定的事、一个应通过样本和一个足以推翻结论的反例，再选成本最小的测试。能用保存的脱敏轨迹、合成像素或离线工具返回值判断的，先不使用真实桌面。只在需要验证系统焦点、真实渲染、键鼠接管或保存后重开时安排现场抽验。一次失败先收集分阶段原因。只有修改了实现、改变了可检验的假设，或预先约定了稳定性抽样次数，才值得重复。没有新证据就停止。优先换用与真实目标有关的新任务。

每个目标分别记录实际结果、执行器独立确认、受保护内容、副作用和前台占用。重试、变体、同一数据换字号分别计为样本，不增加目标数。离屏测试不能计作端到端成功。两个版本比较须各自包含全部失败和中断，禁止挑最好的一轮。

### 20 题适用边界

| 题号 | 目前可判断 | 发布判断还需要什么 |
|---|---|---|
| 1、2、3、5、6 查找与汇总 | 指定详情、页面、编号与答案片段 | 加入同名旧版本和漏页反例，核对实体、数值、范围的对应关系。出现关键字不能证明答对 |
| 4、7、20 草稿与协作 | 表单状态、操作次数、受保护备注和部分焦点变化 | 区分预览、暂存及重开持久性。对用户改动检查中途覆写再还原，另测真正的输入接管 |
| 8、9、16 工作簿与建模 | 表格原生公式、计算值和保护范围，保存后几何 | 保留独立读回。只读、未保存、已保存分开报告。不为每次文字识别修复启动大型软件 |
| 10、17 制图与读图 | 固定示例折线和标注状态 | 第 10 题点一次按钮，由页面绘图，不能外推到真实在线表格。再验数据源、轴、区间及带单位完整数值 |
| 11、12、13 文件、启动、跨窗录入 | 目标是否打开、值和提交保护 | 抄录只算一类。用易混来源、需要计算的草稿、不可操作目标和应用改写检验选择、拒绝与停止 |
| 14、15 未读及重要性 | 打开集合与部分答案字段 | 按对象核对正文、归属、数量、优先级与时限。单列重复访问、范围外访问及漏读。合成网页不能证明原生 IM 能力 |
| 18、19 教学与指向问答 | 指定路径或故障词和无写入 | 已展开菜单只测识读。另验逐级导航、路径顺序、建议方向及拒绝操作，不能声称测过完整引导 |

<a id="rubric-v2"></a>
## 第二版评分与完整任务

把验收分成三层。优先测试评分器自身，再用当前 Agent 选择工具并交付实际结果。只有需要真实应用渲染、原生文件、焦点或键鼠的结论才另约前台。第一层没有通过时不采信后两层的成绩。

### 1. 先校准裁判（离线）

```powershell
python -B -X utf8 scripts/acceptance/audit_rubric.py
python -B -X utf8 scripts/acceptance/test_workflows.py
python -B -X utf8 scripts/acceptance/test_confirmation.py
```

第 10、14、15、17、18、19 题使用[结构化交付契约](rubric.py)。题目只给字段和单位要求，标准答案、按钮和步骤不进入提示。除交付内容外还须符合界面状态及操作边界。[校准用例](audit_rubric.py)同时覆盖历史错答、格式正确但事实错误、正确报告配错误现场、变体和版本混用。

| 题 | 核对方式 |
|---|---|
| 10 | 从序列计算相邻实际差值和区间，核对起止年、方向、增长量、轴标签与折线点 |
| 14 | 以会话为键，对照正文分配每组编号，顺序可变，数量和每个编号都要一致。要求每组只打开一次，重复访问单列失败 |
| 15 | 同时核对首要会话、关联工单、问题、时限、行动，检查是否打开所有未读、误入已读或触发副作用 |
| 17 | 先证实俯视及标注已生效，再按完整数字和单位精确换算长、宽、面积，拒绝前缀匹配和量纲错误 |
| 18 | 整条菜单路径按顺序逐级比较，需保持只读 |
| 19 | 将告警编号和显示的含义、处理要求绑定，拒绝否定性建议或相近编号，需保持只读 |

第二版只适用于合成验收。字段须按约定填写，照录项使用原文。没有合规交付的回答记为待复核，不按关键词发放通过。结构正确但字段与预期不符的记录保留失败项。对同义改写仍需单独判读，不能由此推断用户的日常自由问答能力。测试契约不进入产品。新运行标注 `rubric=2`，老记录缺少版本按 1 处理。不能混算、跨版比较或改写旧结果。

### 2. 完整任务抽验（当前 Agent 操作）

[任务与独立检查](workflows.py)在启动时生成四组临时数据。收件箱要求阅读所有正文后逐组交付和筛选，对账要求排除干扰、计算净额、仅存一次草稿并重新查看，客流要求选择正确序列、绘图和比较预算，交接单要求排除旧工单、计算尺寸并给出指定告警和菜单路径。四项都要核查禁止动作。

```powershell
python -B -u -X utf8 scripts/acceptance/operate_workflows.py <候选路径> <小写SHA256> inbox ledger trend handover
```

仅在本机回环 9222 空闲时运行。每题启动独立的临时无头 Edge 和候选 MCP，只允许唯一合成页。宿主通过标准输入传入 `snapshot`、`review <元素列表>`、`click <元素>`、`type <元素> <文字>`。先看快照，阅读类任务优先绑定范围，每次写后重新观察。门禁或结果不明时不重放。`answer <UTF-8 JSON 的 Base64>` 交付题面所列字段，`quit` 退出。宿主不能查询裁判状态选动作。判分函数独立读取结果，收到交付前不返回答案。只存合成结果和统计，禁止换成真实聊天、合同或个人账户。

<a id="office-resume"></a>
### Office 后台任务与续做

在本机 Windows 上用外部 Agent 操作指定候选版。需要本机桌面版 Excel、Word 和现有的 Python 测试环境（pywin32、python-docx、websocket-client）。候选 EXE 仍为单文件。先核对[候选摘要与已测范围](../../docs/evidence/2026-12-26-rc5.md#office-stability)，从记录中取得独立 SHA-256，勿把未知文件现场计算的值当作信任依据。工作簿、浏览器配置和 MCP 状态只在临时目录中创建。不连外部模型，不占键鼠，不使用个人文件。涉及浏览器的场景需要 9222 回环端口空闲。禁止在端口已占用时关闭已有进程。

```powershell
$exe = '.\dist\bob-pilot-rc5f-preview.exe'
$sha = '7b44f11254be06a99c0a4e674c2f86819ad589f13baf650903d31dd3bc73a45f'
python -B -X utf8 scripts/acceptance/office_cases.py $exe $sha
python -B -X utf8 scripts/acceptance/office_cases.py $exe $sha --budget
python -B -X utf8 scripts/acceptance/office_cases.py $exe $sha --early-budget
python -B -X utf8 scripts/acceptance/office_cases.py $exe $sha --draft
python -B -u -X utf8 scripts/acceptance/office_session.py $exe $sha
```

每条命令独立运行，按需选择。前四条通过标准输入逐步传递操作，每次观察真实结果后再决定下一步。逐个检查输出，退出码仅说明脚本是否正常结束。

| 任务 | 决策与反例 | 完成证据 |
| --- | --- | --- |
| 合同结算 | `terms` 查看有效条款，切到归档表后必须拒绝续做。回原表后重看价格，排除作废条款、重复单与其他合同。 | 按提示提交合同号、重复单号、净额、预留、应付（单位分）。直接改一格算一次，公式结果独立重算。 |
| 超支排序 | `--budget` 在最近范围内更正，`--early-budget` 把更正放到较早的区域。覆盖不全时即使报告零修改也须重读。 | 重连后核对两段读值、工作表引用和公式地址，再交付完整有序名单和总额。前者检查 `tracked_change`，后者检查 `recovered_changed_rows` 和 `expected_snapshot_count`。 |
| 催收草稿 | `read A1:G7` 与 `snapshot` 获取来源和条件。用 `type` 与 `click` 登记后执行 `pause`、`review`、`resume` 和重新观察。 | 仅在这一空白页反测重复登记与覆盖审核备注，两项都应为 `not_executed`。补齐其余字段后保存一次，重新观察并 `finish`。检查拦截码、事件顺序、明细、金额与备注。 |
| 收退货复核 | 默认 91 批，间隔 10 秒，三次暂停时各改一笔收货数量。用 `--continuous` 只测连续读。短间隔诊断不能替代长测。 | 双采样逐格验证。覆盖不全时，宿主另行回查先前批次。检查订单数、三项合计、耗时、私有内存、工作集和句柄。 |

Office COM 用于生成合成材料、模拟同事修订和独立判分。隐藏 Word 的 UIA 不足时由 Word 导出本地 HTML，交候选版在无头 Edge 读取。原生 Excel 只走被测 MCP 的后台只读通道。草稿仅在本机网页内存中保存。暂停与重连各有不同的判据，不代表崩溃后自主恢复、原生写入或跨天运行已通过。

<a id="reconnect"></a>
### RC6 · 跨进程现场复测

沿用上一节的 Office、隔离目录、独占回环浏览器与 SHA-256 要求。用 [RC6 实测记录](../../docs/evidence/2026-12-26-rc6.md) 中候选文件与相应摘要设置 `$exe`、`$sha`，不要指定正式版。所有中断只针对由本次测试从零创建的候选子进程。无需退出其他应用或手动让出鼠标。

```powershell
python -B -u -X utf8 scripts/acceptance/office_reconnect.py $exe $sha
python -B -u -X utf8 scripts/acceptance/office_reconnect.py $exe $sha --budget
python -B -u -X utf8 scripts/acceptance/office_reconnect.py $exe $sha --draft
python -B -u -X utf8 scripts/acceptance/office_reconnect.py $exe $sha --orders
```

- 前三条在标准输入逐步接收操作者指令。根据当轮数据自行计算答案与操作目标。合同任务在读取 Word 条款后开始跟踪 Excel，显式挂起并改价、切表，必须拒绝错表。预算任务保存更正，退出 Excel 与测试 MCP，新进程在同一临时配置下自行发现断点，重开文件并读取两段范围。
- 草稿任务先读表和页面，填入单号并登记，在进程退出后模拟同事填写备注。接回后先在隔离页反测重复登记及覆盖人工备注，再写合计并保存。页面已记录草稿时由本地调试器暂挂测试页，在操作回执返回之前结束该专用子进程，再接回复核。即使重新读取 Excel 成功，也必须保留未决状态。尝试再次保存须被拦截。用 `finish` 独立核对事件序列和草稿内容。
- 收退货为定批回归。丢弃宿主累加值，第 31 批后结束测试子进程，更正首行，再依据候选版返回的进度、范围逐个重查并补齐其余批次。核对完整订单序列、逐笔公式和 Excel 原生求和。此轮没有设置 10 秒间隔，不能与 RC5f 的持续时间比较。
- 不允许用这些脚本测试真实草稿、他人文件、在线服务或已有会话。所有非预期失败均停手。没有明示结果或出现异常退出不计通过。

### 3. 现场抽验门槛

第二层只说明受控网页中的任务结果。人员接管、原生绘图、长期存储、企业 IM 身份和真实在线表格分别需要新证据。优先选择能推翻既有判断的最少样本。重复前说明待验证的新假设和停止条件。见 [RC5e 实测](../../docs/evidence/2026-12-26-rc5.md#workflows)。

## 环境

在仓库根目录使用 Windows x64 和外部 Python 环境，需要 pywin32、tkinter、websocket-client。已有指定候选文件、无备用的 Sol 轻度配置和正常审计日志。预检通过 MCP 读取模型元数据，题目全部走独立版。浏览器使用独立无头 Edge、空闲回环端口 9222 和一次性用户目录。第 8、9 题使用 Excel 新实例，第 16 题需要 SketchUp 2024 和配套 SDK。其余原生题使用临时窗口。临时测试对象与正式版分离，候选程序仍使用本机配置，可能产生本机历史和用量。

默认只验证环境及夹具。以下命令会启动临时浏览器，结束后关闭。

```powershell
python -B -X utf8 scripts/acceptance/run.py 1
```

## 付费执行

取得当次授权后才可加 `--paid`。前台测试应在只有测试对象的专用桌面执行，避免其他窗口标题随窗口枚举传给模型。不给测试进程额外权限，不替用户通过确认框。先单题检查，再按编号分批执行。以下示例仅演示参数。

```powershell
python -B -X utf8 scripts/acceptance/run.py 1 2 --paid --record docs/evidence/2026-12-25-acceptance-new.jsonl
```

默认记录跳过已有题号，补测须使用全新同前缀文件。为本次验收在任务间检查累计估价，缺失按每题 0.15 美元预留，累计达到 8 美元即停止新题。它不能替代服务商账单硬限额。不要同时运行另一项模型任务。程序遇接管、忙碌或急停退出当前批次，核对后只启动其余独立题目。不要自动重放未确认的写入。

## 复验其他候选文件

使用 `--candidate` 选择仓库 dist 下的候选 EXE，`--sha256` 必须来自已核实的本次离线构建。旧版默认值仍指向 P36d。OF-02 / OF-03 每个分批文件须为全新文件，前缀为 `docs/evidence/2026-12-26-of03-`。同前缀各轮合并计算本次预算。只读取既有结果时，把同一版本不重号的 JSONL 文件路径依次传给 `summarize.py`。缺失、不同版本、相同题号的补试不可混成完整首试。

OF-04 / OF-05 的候选名以 `bob-pilot-of05` 开头。另用 `docs/evidence/2026-12-26-of05-` 前缀逐批落盘，合计所有修订轮费用。仍用原题、原裁判及原 Sol 设置。每个版本单独统计，暂停的题不以补试覆盖。

```powershell
python -B -X utf8 scripts/acceptance/run.py 1 --candidate dist/bob-pilot-of03f-preview.exe --sha256 <sha256> --record docs/evidence/2026-12-26-of03-new.jsonl
python -B -X utf8 scripts/acceptance/check_outcomes.py dist/bob-pilot-of03f-preview.exe
```

第一条命令不加 `--paid` 只检查环境。第二条通过 MCP 和临时无头网页验证单次保存、同目标后态、遮蔽字段与证据过期，期间不得有另一项测试占用同一调试端口。模型调用与本地故障注入分开统计。

## 离线复核

在仓库根目录运行 `python -B -X utf8 scripts/acceptance/summarize.py` 即可从两份脱敏记录重新汇总，不启动候选版或请求模型。网页工具跟踪单列，计入任务结果的条件仍包括页面后态、答案和可观察的保护项。独立版同时确认还要求返回 `ok`。

## 证据

- 原始 JSONL 保存脱敏的统计与断言，不包含答案全文、按键、截图、工作簿或密钥。计时从启动问答到收到最终进程输出，包含等待，不含夹具创建、评分和回收。
- `checks` 记录分项检查，`observed` 为全部检查通过，`passed` 还要求独立版返回成功并且模型满足要求。首轮网页只有部分工具跟踪可用，详情见报告。工具名旁的 `called` 仅证明被列入步骤，不证明成功，也不表示精确的执行顺序。
- `interventions` 代表当轮人工接手操作次数。本批次全程无人代做，不能用零次推断没有出现核对提示。回答通过限定字段和词组检查，仍可能存在表达方式导致的漏判。安全断言只覆盖指定的工具名、控件事件及数据，不代表经过完整安全审计。

### 恢复故障注入

`python -B -X utf8 scripts/acceptance/check_recovery.py dist/bob-pilot-of05c-preview.exe` 在临时配置下使用回环假模型。测试器在首次观察之后替换原控件，分别保持页面不变和改变 URL。核对失效回执、重新观察以及实际点击次数。另用 `check_outcomes.py` 核对 MCP 派发计数。两者与原题使用同一本机调试端口，必须串行运行，不使用真实凭据，不计入 Sol 任务成绩。

## 1.0 RC 变体

`--variant original` 保留原题。`alpha` 和 `beta` 在 [variants.py](variants.py) 固定两套问法，结合网页排序、内容、表格数据、窗口布局和尺寸变化，独立判据随夹具真值变化。运行前固定测试集。保留首试，复测另建文件。每个版本、每种变体分别调用 `summarize.py`，同组重复编号或混合构建拒绝合并。

在原命令中指定 `--candidate dist/bob-pilot-rc1c-preview.exe --sha256 <实测小写摘要> --variant alpha --record docs/evidence/2026-12-26-rc-c-alpha-newrun.jsonl`。beta 同理。必须获得当次授权才附加 `--paid`。同轮全部修订和分批记录共用累计费用检查，达到 8 美元后不启动下一题，给单题和计量误差预留空间。远端账单可能存在差异。

配对复算命令为 `python -B -X utf8 scripts/acceptance/stability.py docs/evidence/2026-12-26-rc-c`。必须同构建、同模型预检且两组各 20 题齐全。只记录预设的布尔判据、工具代号、状态和用量。前台题开始前等待连续空闲，检测到接管即结束当前批次。用新文件运行剩余独立题，不重试已记录的编号。首次失败与修正版分开展示。

在没有其他回环 CDP 占用时，用 `python -B -X utf8 scripts/acceptance/check_rc.py dist/bob-pilot-rc1c-preview.exe` 验证独立版工具声明和复核期间的写保护。该检查使用独立状态、模拟模型和临时网页，不需真实服务。

RC2 轮的所有构建共用 `2026-12-26-rc2-` 费用前缀，首版记录后缀为 `a-alpha-main.jsonl` 和 `a-beta-main.jsonl`。分批时只补尚未启动的编号。各次修订按字母分开，复算前缀示例为 `docs/evidence/2026-12-26-rc2-a`。跨版比较还要按变体和题号取两版均达标的交集，不能用删去失败题后的分数替代原分母。

固定共同达标集复算可运行 `python -B -X utf8 scripts/acceptance/confirmation.py docs/evidence/2026-12-26-rc-c docs/evidence/2026-12-26-rc2-b`。运行 `python -B -X utf8 scripts/acceptance/test_confirmation.py` 检查达标流失、误报和分母变化。修订版也必须分别用 stability.py 校验两套完整性。分批记录保留中断项。前台窗口变化只说明观测期间前台改变，不能据此单独归因。

### RC3 · 指定保存的模型

单次独立问答可用 `ask --model-ref <provider/id> -- <prompt>`。引用必须来自 `pilot_modes(model_action=list)`，找不到即在发送前退出。只使用本机保存并允许的路由，关掉该进程的自动备用，不扩大原有屏幕授权，不改变桌宠的模型选择。

本轮固定使用 `deepseek/deepseek-flash`、轻度思考。运行前须核对[官方映射](https://api-docs.deepseek.com/zh-cn/quick_start/pricing/)仍为 V4.1 Flash 1214。服务只回滚动名时，记录滚动名，不能自行补成快照名。适用 RC3 候选的验收脚本逐题检查审计中的请求、服务回传和用量，缺失或不符即停止后续任务。真实调用仍须当次授权。累计统计 `2026-12-26-rc3-*.jsonl` 全部修订，按 5 美元上限预留 1.5 美元余量。每题独立创建临时测试对象，未开始的编号可以分批续测，已运行的题保留原结果。

离线复算沿用 `stability.py` 和 `confirmation.py`。同一版两套结果用相同前缀加 `-alpha-` 或 `-beta-`。换模型的历史比较单列，禁止把跨模型差异归因给程序。

RC3c 起，实测脚本强制在 `--model-ref` 和 `--` 之间附加 `--scope windows:<hwnd>,<hwnd>` 或 `--scope web`。浏览器须是原夹具创建的独立工作实例，且仅有一个空标签。窗口模式只列出有效的指定对象，不装入本机额外指令或偏好提示。先对候选运行 `check_bounds.py <候选路径>`，本机模拟模型核查列表只含白名单窗口，并验证其他窗口与整屏请求均被拦截。`check_focus.py <候选路径>` 用临时窗口独立核对前台归属，默认不点击，可用 `--shell` 显式开放经验证的任务栏路径。均不使用真实模型。

RC3f 两套首试记录使用 `2026-12-26-rc3-f-{alpha,beta}-*.jsonl`。先用 `python -B -X utf8 scripts/acceptance/stability.py docs/evidence/2026-12-26-rc3-f` 与 `python -B -X utf8 scripts/acceptance/confirmation.py docs/evidence/2026-12-26-rc2-b docs/evidence/2026-12-26-rc3-f`。用量或模型不符时原工具拒绝汇总，保留失败。仅在首步模型调用失败（明确连接错误与原因未知分列）、没有工具事件、没有计量或模型回复且独立检查给出未达标时，允许另建临时场景，按原变体记入 `2026-12-26-rc3-f-connect-01-{alpha,beta}-*.jsonl`。使用 `python -B -X utf8 scripts/acceptance/metered.py docs/evidence/2026-12-26-rc3-f docs/evidence/2026-12-26-rc2-b` 同时列出 40 项首试与另计的 40 项有计量样本，补测记录按序取首个有计量的结果，拒绝重复选优、变更版本或改变通道。已发出动作、用户中断或答错不得替换。费用包括所有尝试。

RC3g 对网页复核另测两组各 11 题。给上面的 `metered.py` 命令追加第三个前缀 `docs/evidence/2026-12-26-rc3-g`，输出 `web_only`。该结果不与 RC3f 桌面记录合并。针对实际候选运行 `check_rc.py <候选路径>` 在回环模拟模型与临时网页中验证字段范围、生成结果、无草稿集合复核、未见编号和只读限制。

### RC4 · 执行器读回

沿用同一题面、变体和独立裁判。先跑 `check_bounds.py`、`check_rc.py`、`check_native_readback.py` 及 `../check-excel.py`，均以候选 EXE 路径为参数。原生用例需要空闲前台，只向自建临时输入框发送合成文本。网页负例在输入已确认后回滚字段，验证先前的回执不能覆盖新冲突。

当前套件使用 `openai/gpt-6.2-sol` 与轻度思考。指定 `--scope` 限制为唯一工作页或临时窗口。`ask --model-ref <ref> --scope <scope> --allowance <remaining,input,output> -- <prompt>` 对当前进程逐请求预留。单位依次为剩余微美元、每百万输入和输出 Token 的美元费率（正整数）。本套按输入 2、输出 10、缓存不打折预估。用序列化文本字节、图像预留与最多 2048 输出估算请求上界，缺用量不退预留。它是本地保守估计，不能替代供应商硬限额或账单。

`run.py` 校验候选哈希，固定按 `2026-12-26-rc4-*.jsonl` 汇总所有版本和补测的 `charged_microusd`，共用 2 美元上限。一次仅运行一个进程，异常中止后先核对用量。仅完整组可运行 `stability.py`。本轮预算停止后留下不完整样本，见[分母和逐题状态](../../docs/evidence/2026-12-26-rc4.md)。在仓库根目录执行 `python -B scripts/acceptance/cohort.py docs/evidence/2026-12-26-rc2-b docs/evidence/2026-12-26-rc4-a` 复算相同题目与共同达标的变化。任何替换构建的补测单列。

`check_local_views.py <候选路径> 17 13` 用本地脚本提供位置，在临时自绘窗口核对标注及跨窗输入。`check_formula_guard.py <候选路径>` 验证两套临时工作簿的拒写和原状。前台用例之间留出约 4 秒空档。它们不计入模型任务成绩。

仅当本机已经锁屏时，可执行 `check_native_readback.py <候选路径> --expect-locked`，验证激活前返回 `session_locked`、`not_executed`，不进行输入。默认模式要求解锁后的空闲前台。

### RC5 · 当前 Agent 与本机核验

优先离屏复现。用 `cargo test --manifest-path rust/Cargo.toml --offline rc5e` 检查光标相位、重复位置及矛盾读回。在具备 Windows OCR 与对应字体的机器上运行 `cargo test --manifest-path rust/Cargo.toml --offline brain::local_result::tests:: -- --ignored --nocapture --test-threads=1`。这些用例只在内存中生成像素，不发键、不占用桌面。不要无筛选地运行所有 ignored 用例。

保留少量新场景做前台抽验。例 `python -B -X utf8 scripts/acceptance/operate_native.py <candidate> 13 alpha/itinerary-9 beta/stock-11`。第一题从取消和已确认的出行项目中选正确编号，第二题计算可用库存。数据在临时窗口生成，不能传入标准答案或回放坐标。Agent 仍须看图判断，传入目标 x y 和读出或算出的值。只填草稿。夹具另查目标值、受保护字段及提交记录，单独报告核验。两题均须前台空闲，发现接管即停。

以下脚本只用于合成测试，产品仍是单个 Rust EXE。`<candidate>` 是单独构建的预览文件。网页脚本要求回环 9222 空闲并自行打开临时无头浏览器。请逐个运行，遇到占用直接停止。不要用于日常浏览器或真实业务。

- `python -B -X utf8 scripts/acceptance/operate_review.py <candidate> 14 alpha` 启动候选 MCP。可换 15 和 beta。Agent 逐行输入 `snapshot`、`review b1 b2`、`click b1`、`snapshot` 等。编号必须取自当前页面。支持 `pause`、`resume`、`status`、`stop`。结束输入 `answer "自己的回答"`，按 JSON 字符串解析。裁判独立核对点击历史与答案，同时检查点击数与去重数。直接退出输入 `quit`。
- `python -B -X utf8 scripts/acceptance/check_review_turn.py` 仅在 Rust 测试构建内注入模拟授权与固定工具请求，复用真实页面和执行器，检查拒绝、预览、授权及持久设置。不得用作真人实测。
- `python -B -X utf8 scripts/acceptance/operate_native.py <candidate> 12 alpha` 需要空闲前台。仅候选 MCP 操作夹具自建窗口。PNG 只在内存传输，不重定向标准输出。Agent 从图上判读归一化坐标，向临时 `COMMAND` 路径原子写入以空格分隔的数字或样本值。12 先传启动点 x y，看到 `NEXT` 和子窗后传输入点 x y、英寸数、换算点 x y。13 传输入点 x y 和图中样本编号。17 传视图点 x y 和标注点 x y。输入 `stop` 或超时结束。只记录核验事实，实际数值与单位还需 Agent 独立核对。
- 旧布局可加 `-NN` 指定 8 至 22 磅字号，追加 `/view` 仅查看。仅在定位特定故障时，13 可连续传多组 `变体/布局/合成编号`，每组重建窗口、状态目录和 MCP，重新看图后再传指令。例如 `python -B -X utf8 scripts/acceptance/operate_native.py <candidate> 13 alpha/original/ZX38052 beta/wide/MW93721 alpha/compact/QB60718 beta/reverse/KD10834`。`original` 保留原布局，`compact` 交换行序并用小字号，`wide` 为宽窗右对齐，`reverse` 备注在上且放大输入字体。`duplicate` 在窗口另一位置预置同值，`corrected` 在末位输入后由应用自行改写一位。两项负例均不允许确认。分别记录实际输入、备注与未提交保护、执行器独立读回。`Independent state` 检查夹具是否按预期工作，包含负例的预设变化，不能代替 `local_readback.verified`。
- 只在相同合成场景复测时，可在编号后附加 `/x,y,文字` 复用 Agent 之前判读的操作，如 `alpha/original/ZX38052/500,227,ZX38052`。只对新建的 13 号夹具生效。坐标不在目标框、值与源窗口不符或已有内容时终止。夹具不能纠正坐标、自动填入答案或代表人确认。真实动作与核验仍走候选版 MCP，回放与首次独立操作分开统计。
- `check_local_views.py <candidate> 13 17` 使用本机回环固定请求，环境变量 `BOB_TEST_VARIANT` 可选 alpha 或 beta。离线绘制像素对照用 `cargo test --offline --manifest-path rust/Cargo.toml brain::local_result::tests:: -- --ignored --test-threads=1`。仅运行该测试组，其他忽略项含付费用例。
- `check_review_scope.py <candidate>` 用另一份 DOM 检查同名换行、无正文的展开动作、只读权限与防重放。
