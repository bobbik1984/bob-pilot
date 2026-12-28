# BobPilot — 当前阶段与施工合同（CURRENT_STAGE）

**正式版 [0.4.1 · 基于 RC6c](evidence/2026-12-28-rc6c.md#release-041)** · [GitHub Release](https://github.com/bobbik1984/bob-pilot/releases/tag/v0.4.1)。Windows x64 单 EXE，独立桌宠、WebView2 设置与 28 个 MCP 工具。见[长任务续做](FEATURES.md#durable-handoff)、[回看规则](FEATURES.md#桌宠回复回看)与[验证流程](#preview)。

<a id="rc6c"></a>
## RC6c · 只读问答提示（0.4.1，2026-12-28）

纯只读任务在部分内容可用时合并重复提示。短暂取帧错误须经同窗完整截图和实际视觉请求核实才能消除。保留未核实状态及权限、写入告警。见[问答回看规则](FEATURES.md#桌宠回复回看)和[离线与隔离窗口记录](evidence/2026-12-28-rc6c.md)。反馈来自另一台设备，原始会话未复现。

<a id="outcome-review"></a>
## 1.0 RC 收口 · OF-06 继续验收

暂停新增功能。历史基线 P36d 与 Sol 独立执行 [20 项任务](../scripts/acceptance/cases.json)，按[功能验收记录](evidence/2026-12-25-acceptance.md)分开核对任务结果、产品回执与保护边界。首轮 9 项达到结果条件，其中 1 项同时得到成功回执。1.0 完整验收仍未完成。外部 Agent 已在 RC5 参与定向核验，未运行同一构建的完整双轨对照。

### OF-01 · 主动性与安全边界审查（已完成静态审查）

按 [BP-D-039](DECISIONS.md#bp-d-039) 和[执行边界](ARCHITECTURE.md#outcome-first)核对两个入口、配方及本机接力，复算首轮和补测。[审查记录](evidence/2026-12-26-of-01.md)列出 9 类本机保护、9 类恢复条件、6 类 Agent 判断和 10 处需验证的实现问题。此次未改运行时，未重测产品。MCP 仅做源码审查。

### OF-02 / OF-03 · 派发事实和逐项核验（本机候选，2026-12-26）

独立版与 MCP 共用派发检查。保留五档回执和 28 个工具，单列局部读回、未决操作、归还和清理。配方逐步检查，外部调用不能扩大固定浏览器权限。独立版按对象、观察和动作引用复核，完成一组后允许追加检查，不再用同参成功消除旧错误。原生 Excel 读值不借用桌面写锁。见[执行边界](ARCHITECTURE.md#outcome-evidence)。

`dist/bob-pilot-of03f-preview.exe`，4,286,976 字节，SHA-256 `c964225fd5258b136c9451aad1ea2eb5ccac767067badbbb9db1cfc708358e1c`。仅生成候选，未安装、重启或发布。388 项离线测试通过，14 项默认忽略，38/38 组回归通过。临时 Excel、无头网页单次保存及断连复核通过。独立版 Sol 原题逐项复测，裁判达标 11/20，双方同时通过 9/20，产品报成功但未满足裁判 0/20。无外部 Agent 排名。[逐题证据和开发中各轮成本](evidence/2026-12-26-of02-03.md)按构建分列。

### OF-04 / OF-05 · 授权内恢复与 Agent 路径选择（本机候选，2026-12-26）

[本机实现边界](ARCHITECTURE.md#outcome-recovery)覆盖控件转图像、同页重看、非前台目标重新定位、按借用记录归还、模型重试和只读来源选择。用户接管、已派发或结果不明不自动追点。不得把桌面未读权限移交网页。

`dist/bob-pilot-of05c-preview.exe`，4,314,624 字节，SHA-256 `48d7965440fa7c5a436965584deb856206068ab3fc64dd9585813ada1b3c669b`。仅生成候选，未替换正式版。395 项离线测试通过，14 项默认跳过，40/40 组回归通过。独立版 Sol 原题首试结果为裁判达标 14/20，双方通过 8/20，程序成功但裁判缺项 0/20。见[逐题记录与费用](evidence/2026-12-26-of04-05.md)。

### OF-06 · 结果核验、任务连续性与稳定性验收（各轮记录）

[RC6b 跨进程续做](evidence/2026-12-26-rc6.md)通过四项后台办公复测。Agent 按需开启加密断点，重连先核对原对象、变化和未决动作。候选进程异常结束、Excel 重开、网页保存成功但回执丢失均已实测。系统休眠用挂起入口和时钟差模拟，未重启 Windows。离线 442 项通过，19 项默认忽略，回归 45/45，MCP 28 工具。候选 `dist/bob-pilot-rc6b-preview.exe`，4,601,856 字节。该候选随后用于 0.4.0 正式构建。该专项不替代完整套题或无人值守验收。

[RC5f 办公续做与稳定性](evidence/2026-12-26-rc5.md#office-stability)修复原生 Excel 重读被拦和晚段人工修改未被识别。只核对最近 256 格，超范围时明确要求宿主回查。隐藏 Excel、Word 本地导出和隔离浏览器用于结算、预算、催收草稿及收退货汇总。外部 Agent 主导，不调用外部 API。不能由此推断独立版、原生前台写入或异常退出后的自动恢复已通过。

`dist/bob-pilot-rc5f-preview.exe`，4,531,200 字节，SHA-256 `7b44f11254be06a99c0a4e674c2f86819ad589f13baf650903d31dd3bc73a45f`。437 项离线测试通过，19 项默认跳过，44/44 组回归通过。保留 RC5e 与正式版，未安装、重启或发布。

[RC5e 第二版验收](evidence/2026-12-26-rc5.md#workflows)修复六项评分误接收。四项完整合成任务经当前 Agent 操作候选 MCP 和独立判分，均符合本次要求。无外部 API，无桌面键鼠操作。新旧口径分开统计，[评分与场景说明](../scripts/acceptance/README.md#rubric-v2)列明覆盖范围。未重跑完整两套题或验证原生前台，仍处于候选阶段。

[RC5e 小字核验与评分审查](evidence/2026-12-26-rc5.md#rc5e)支持严格识别缩放光标和统一倍率下的双路复核。离屏 20 次字段观察全部确认，15 次错误值均拒绝。最终候选尚未做前台验收，不推算现场成功率。原 20 题评分器接受了六个故意写错的回答。历史数字保留原口径，发布结论需要按[验收分工](../scripts/acceptance/README.md#outcome-audit)补查对象归属、完整数值与语义。正式版不变。

[RC5d 自绘录入复测](evidence/2026-12-26-rc5.md)在 RC5c 现场发现跨窗口写对但漏确认。输入核验分开保留光标闪烁时的两种画面，新增自绘缩放、同值干扰和应用改写反例。相同五组正确录入的独立确认从 1/5 升至 4/5，两个反例均未误报。紧凑横排加测后合计仅 2/4 通过确认，后续排查见 RC5e。沿用原核验标准与前台礼让，不自动重放。正式版不变。

[RC5c 两项 P0 验收](evidence/2026-12-26-rc5.md)由当前 Agent 直接驱动本地候选 MCP，复测两种网页布局的未读正文与优先级。四题均经独立页面判定，10 个目标各打开一次。独立版另测取消、预览和一次授权。跨通道沿用[同一套范围与续做约束](ARCHITECTURE.md#rc-scoped-review)。自绘软件按真实前后帧、标签和文字分别核验，单列前台未完成项。本轮没有调用外部模型或修改正式安装。

[本机核验机制](ARCHITECTURE.md#rc-verification)由 Agent 选择对象、解释任务，执行器独立读取目标状态。优先 Win32 / UIA 控件、Excel 同表同址双读和网页原节点复核，原生冲突不能由视觉结果推翻。前台派发新增 Windows 会话锁定检查，未引入新的依赖包。

- [RC4 逐题实测及离线验证](evidence/2026-12-26-rc4.md)记录 Sol 两套 20 题。计划 40，发起 39，38 题有计量。按这 38 题同口径比较，RC2b → RC4 实际达标 28 → 29，确认 24 → 21，漏确认 4 → 8，两轮均无误报。未拿到用量的请求保留预留，已计量估算与预留合计 1.974206 美元，未发起 B9。
- 实测后调整引用提示、自绘局部文字与光标复核、预算异常处理和锁屏归因。`dist/bob-pilot-rc4e-preview.exe`（4,471,296 字节，SHA-256 `ed48f2998d057c48cbbc7525da8f8ad475c9d53483aa93a9c6a29e63ef022e82`）只作离线核验，未计入 Sol 成绩。保持 P31 正式版不变。
- 下轮重点是同构建两套实测，逐动作核对未决来源、局部视图和跨窗读取，验证公式支持范围及保存后的对象。保留独立判据、权限边界和防重放限制。对照 [RC3 操作稳定性](evidence/2026-12-26-rc3.md)、[RC2 结果确认](evidence/2026-12-26-rc2.md)和 [RC1 基线](evidence/2026-12-26-rc1.md)。

<a id="p36"></a>
## P36d 多对象可靠阅读 · 本机候选 · 2026-12-25

[BP-D-038](DECISIONS.md#bp-d-038) 对齐独立版与 MCP 的[阅读核验](ARCHITECTURE.md#p36)。用例覆盖目标移动和歧义、连续翻页、逐对象对账、受限续做、同帧缓存和增量图。保留正式版及 28 个 MCP 工具。网络恢复后仅用 Sol 复测，修正行中心偏差、列表方向、同前缀和识别误差。跨轮触达 5/5 个会话，完整核验 2/9 条。P36d 在恢复后实际打开了先前未定位的会话。跨页图形、截断卡片和焦点归还仍有缺口，真实阅读部分通过。见[记录与复现](evidence/2026-12-25-p36.md)。

<a id="p35"></a>
## P35f 本机候选 · 2026-12-25

全量未读按入口消息数与逐行正文证据分别对账，已增加受限的列表补查、跨页追加与多行临时聚焦。仅增独立版内部工具，保留原有 MCP 28 工具。该轮正式版为 0.3.3。[实现边界](ARCHITECTURE.md#p35) · [验证记录](evidence/2026-12-25-p35.md)

<a id="p34"></a>
## P34 本机候选 · 2026-12-25

同帧正文增强识别、短标题核验和重复观察复用已接入独立版。Agent 选择业务证据和阅读顺序，程序负责检查正文来源、重复性和缺口。原有 MCP 契约、个人配置和正式版不变。[核验规则](ARCHITECTURE.md#p34) · [候选验证与边界](evidence/2026-12-25-p34.md)

<a id="p33"></a>
## P33 本机候选 · 2026-12-25

[BP-D-037](DECISIONS.md#bp-d-037) 的六项改动已接入独立版。Agent 决定要看哪一项、滚动方向与何时总结。执行层分段计时，在已核验的正文内连续采集，按重叠区域裁图，并行编码和识别，压缩旧工具回合，在单个任务内复用连接。仅在用户选择自动且模型支持时调整阅读档位。普通 MCP 滚动仍为单次。

[对照、产物与缺口](evidence/2026-12-25-p33.md) · [实现边界](ARCHITECTURE.md#p33)。真实长会话已验证一次请求触发多次滚动，仍缺同一批消息从未读分界到末页的完整对照。未发布，保留 P32d 候选及 0.3.3 正式版。

<a id="p32"></a>
## P32 本机候选 · 2026-12-25

[BP-D-036](DECISIONS.md#bp-d-036) 三项已进入本机候选。Agent 决定核对什么，程序校验读取对象、阻止未决动作重放并隔离清理失败。试用包和 EXE 使用独立文件名，不更新正式安装或 GitHub。[实测与边界](evidence/2026-12-25-p32.md) · [验收与本机核对入口](FEATURES.md#p32) · [代码落点](COMPONENT_MAP.md)。

P32d 验收时正式版为 0.3.3。两处长标题目标均已在独立版实测打开。跨页阅读已有实测证据，但短消息、图片和中断后的证据衔接仍有缺口，整批逐条完整阅读尚未通过。见[本轮记录](evidence/2026-12-25-p32.md#p32d)。

P32c 仅本机候选。按应用记住未读阅读权限已实测跨进程、跨候选更新复用，撤销通过隔离测试。分批试读共核验 5 条，长标题悬停和正文证据仍有缺口，未通过全量阅读验收。见[验证记录](evidence/2026-12-25-p32.md#p32c)。

P32b 仅更新本机候选。已加纯移动礼让、未读临时切窗的任务栏备用路径及切窗被拒后的短时授权复用。现场复用仍待验证。独立版已用真实模型测试未读正文流程，完整筛选仍未验收。参见[逐轮结果和限制](evidence/2026-12-25-p32.md#p32b--独立版未读复测)。

上一版 [P30.2 · 0.3.2](evidence/2026-12-24-p30.md#release-032) 为升级与回退基线。旧版已截去的内容不能恢复。排障与导出仍在「高级设置 → 诊断与日志」。其他实机验证边界见 [P30 验收](#p30-任务可靠性验收)。

<details><summary>历史候选证据与各轮验证边界</summary>

此前 [P29](evidence/2026-12-24-p29.md)。300 项离线测试与 31 组回归通过。同屏分窗已核验，双物理屏待验。[P28h](evidence/2026-12-24-p28h.md)。当模型只输出预览时补取未读行提案，未取得有效位置不再接收自由文字作为成功结果。297 项离线测试、30/30 组回归与成品模拟对照通过，真实模型和反馈设备待验。[P28g](evidence/2026-12-24-p28g.md)。Agent 按完整请求判断是否需要正文，未读列表核对后经本机一次性选择继续。294 项离线测试、29/29 组回归与合成场景通过，真实模型和反馈设备待验。[P28f](evidence/2026-12-24-p28f.md)。未读概览收窄至被动查看，暂停后区分原因，仅在原窗口可复核时支持受限只读恢复。287 项测试、28/28 组回归及合成窗口验证通过，另一台电脑的现场待验。[P28e](evidence/2026-12-24-p28e.md)，单次费用只提醒，不再中断。282 项离线单测通过，27/27 组回归通过。[P28d](evidence/2026-12-24-p28d.md) 已验证整球呼吸、真实模型逐会话阅读与重启后只读追问，初始未读集合的完整覆盖仍未证明。P28d 通过 281 项离线测试与 26/26 组回归。此前 [P28](evidence/2026-12-24-p28.md) 中，桌宠本机加密记录对话 7 天、临时文字 2 小时、步骤和诊断 24 小时。右键查看历史，输入 `/history 关键词` 检索，使用 `#编号 问题` 只读追问。279 项离线测试通过，13 项默认忽略，25/25 组回归通过。[P27c](evidence/2026-12-24-p27c.md) 修复首次切窗在发出前暂停后被误判为重放的问题。宿主通过 BobPilot 实测最小化恢复、逐会话阅读与焦点归还，P27c 当时未验收独立模型自主阅读。[P27b](evidence/2026-12-24-p27b.md) 右键小球可回看本次运行的指令、回复、步骤与暂停原因。[P27](evidence/2026-12-24-p27.md) 支持可信 IM 接收与手动选区预览。签名投递经隔离实测，润工作只验证了任务栏观察，企业接入器尚未联调。[P26b](evidence/2026-12-24-p26b.md) 改进了空闲绘制与无边框工具窗取图。此前的 [P26](evidence/2026-12-23-p26.md) 承接 [P24](evidence/2026-12-23-p24.md) 的个人操作偏好，加入 P25 消息表情和 P26 零模型待命。已验证真实微信任务栏图标变化，未核实消息条数。保留默认浏览器和工作 Edge 两条通道。

</details>

- [单 EXE 启动和设置](evidence/2026-12-23-onboarding.md)。首次正常启动可自动生成基础 `models.json` 并引导连接模型。选择「稍后设置」后，重启直接进入桌宠。整个小球缓慢明暗变化表示待配置，点击小球或输入框提示即可继续。
- [外观修正](evidence/2026-12-23-console-frame.md)让高级设置的窗口边缘跟随主题，图标背景透明，箭头与左上圆点沿对角线对齐。
- [鼠标归位](evidence/2026-12-23-p22c.md)在连续物理操作后将指针还到原位，用户移动、暂停或停止时不抢回。
- [桌宠与登录接力](evidence/2026-12-23-p22b.md)支持截图录屏、最小化和任务栏恢复。登录拦截时可选择自行登录或尝试访客路径，继续前先复核原步骤。
- [双屏与宿主](evidence/2026-12-23-p22.md)覆盖双屏教学、公开表格筛选复原、账号可见模型、工具副作用提示与伴随屏只读状态。语音首字与连接可靠性未达标。
- [办公任务](evidence/2026-12-22-p21.md)包括窗口绑定的 Excel 对账、网页名称框批读、剪贴板保护、Responses 流式收尾和鼠标模式。

| 范围 | 已有证据 | 尚未完成 |
|---|---|---|
| 运行时目录 | [正式分发验证](evidence/2026-12-22-catalog-vision.md#正式分发验证)。单 EXE 可用内置模型，用户可另配本地文件或订阅。 | 目录声明不保证某个账号有使用权限。 |
| [AF-01](model-catalog-schema.md#af-01) | [宪章、指南、6 个只读资源、个人记录增改和撤销](evidence/2026-12-22-af01.md#af-01c)，宿主按 [MR-01](model-catalog-schema.md#mr-01) 检索和选型。 | [隔离宿主与个人目录复核已过](evidence/2026-12-22-p21.md)，Bob 主工程挂载另计。 |
| [P12.1 / P12.2](FEATURES.md#p12) | [单步指引与局部只读问答](evidence/2026-12-22-p12.md)。 | 双屏浮签与合成视觉问答见 P22，真实应用的局部范围待核。 |
| [P12.3 / P12d](FEATURES.md#p12) | [多步自动推进、菜单路径、鼠标单步协作](evidence/2026-12-22-p12d.md)。离线 181 项通过、3 项跳过，15/15 组回归。 | 双屏前台 UIA、换位、穿透、同名拒绝和取消已过。原生菜单联动已过，真人代点待验。 |
| **P20b** | [取帧压力、动态列表、表格、提交、协作和语音对照](evidence/2026-12-22-office-reliability.md)。 | 临时 Excel 切表与双屏已测，完整 HUD 交接、真人语音待确认。 |
| **P14c** | [图标、任务栏与交还复测](evidence/2026-12-22-p14.md#p14c)通过。单屏实测分组、自动回退、连续访问后交还及身份变化拒绝。 | 双屏切换与归还已测，自动隐藏任务栏和实际接管待核。 |
| **P12e** | [窗口控件超时与截图回退](evidence/2026-12-22-p12e.md)。离线 183 项通过、3 项跳过，16/16 组回归。 | 待用户在原应用复核可见范围与读取准确性。 |
| [P13.1–P13.3](FEATURES.md#p13) | [实时字幕、按住说话、指向提问与任务纠偏](evidence/2026-12-22-p13.md)。 | 待真实麦克风与在途任务接力。 |
| **P13b** | [预热与短时复用](evidence/2026-12-22-p13b.md)。离线单测 172 项通过，3 项默认跳过，回归 14/14 组。语音自动模式优先 GPT，任务模型不变。 | 联网主对照 36 次中 29 次拿到终稿，27 次同时命中指定路径。严格断言未通过，未实现稳定 500 ms 出字。 |

**下一步**　语音输入优化留作独立专项。Bob 连接器和 G2 伴随屏仍待联调，参见[接入建议](ARCHITECTURE.md#bob-g2)。按 [P20 实测缺口](#p14d)继续现场验收。完整规划见[提升路线与依赖](DEVELOPMENT_ROUTE.md#reliability-plan)，可观察判据见[验收标准](FEATURES.md#reliability-acceptance)。P10、P11、P12、P13 的剩余现场验收继续保留在[需求池](../todo.md)。本地中文识别尚未实测，正式版未打包离线模型。

**历史对照**　[八模型办公场景](evidence/2026-12-21-model-benchmark.md)、[十一模型对照](evidence/2026-12-21-fair-comparison.md)、[浏览器与 OCR 诊断](evidence/2026-12-21-browser-and-ocr.md)反映当时版本。P11 已引入 Responses 适配和浏览器策略硬约束。当前行为以[功能与验收](FEATURES.md)为准。

<a id="p14d"></a>
## P30 任务可靠性验收

[六项功能](FEATURES.md#p30-任务可靠性)按 [BP-D-035](DECISIONS.md#bp-d-035) 落地。宿主用候选版 MCP 逐个核对 7 个初始红标会话、15 条未读并排序。真实窗口归还未确认，修订后另用临时窗口复测。独立版真实模型自主覆盖仍待单独验证。经用户确认发布 P30，现场体验与离线验收分开记录。详见[脱敏验收](evidence/2026-12-24-p30.md)。

## P29 人机交替验收

沿用 P28h 的独立版和 28 工具契约。仅构建候选版。使用合成窗口核对跨窗空闲、输入保护、单次借用与归还、遮挡拒绝、定向滚动。不得操作真实会话、切换显示设置或替换正式版。若系统只提供一块活动显示区域，左右分窗与模拟跨屏分别记证据，物理双屏验收保留。

## P20 办公任务 · P14d 与 P15–P20

- P20b 发布时采用圆点候选 `dist/bob-pilot-p20b-dots-preview.exe`，复现候选时使用 `-CandidateOnly -CandidateTag p20b-dots`，保留原 P20b 和慢速候选。参见[圆点预览](assets/bob-pilot-click-dots.png)。
- 主线见[提升路线](DEVELOPMENT_ROUTE.md#reliability-plan)。先用 P14c 对照，再以 P14d 验证有界取帧，生成 P20 后以 P20a 复核，P20b 改用 [Logo 小箭头](assets/bob-pilot-cursor.png)。点击时引导动画不移动系统指针，仅在落点与安全归还时移动。候选保留独立文件名，禁止安装脚本误覆盖正式版。
- 执行层仅证明已观测的对象和结果。消息重要性由宿主或独立版模型判断。UIA 没有可信清单时不给百分比。表格读回不能证明保存，网页提交需独立回执。发生通信异常时禁止自动补发。
- [实测记录](evidence/2026-12-22-office-reliability.md)与[需求池](../todo.md)列出剩余验证。本轮只授权公开人口表、合成数据和临时 Excel。真人语音放在最后。切换服务器、安装、重启和推送均不在本次候选范围。

**验收与停止**　采用[共同验收规则](FEATURES.md#accept-bench)。离线部分保持 0 编译警告、0 测试失败、既有回归组全部通过及 28 个 MCP 工具。保留微信 PC 4.0 与飞书零 UIA、内存取帧、输入门禁和只读后台并行。真实桌面操作、付费请求和正式分发各按原授权范围执行。发生错误目标访问、接管后追加输入或崩溃立即停止相关用例，不重放，退回保留的 P14c 候选并停止问题路径。将实际结果追加至脱敏验收记录。缺少多屏或自动隐藏环境时，允许在隔离夹具推进 B 的只读部分，现场验收继续挂起。

## 1. 历史里程碑

下列记录保留当时的技术栈、工具数和测试数据。早期 Python 命令仅适用于历史原型。

<details>
<summary>展开 P0 至 P8.3b 的历史记录</summary>


- `[x]` **P0**：建仓、PDLC 文档、GitHub 远端、`bob_pilot.doctor`
- `[x]` **P1**：`BP-D-005` 路线翻转、Playwright Work Profile 持久化、混合感知/HITL、确定性 `ActionGate` & 脱敏审计、双轨焦点锁 & 急停 & 防死循环、stdio FastMCP Server、零 UIA 微信副驾（实机验收通过）
- `[x]` **P2**：桌面视觉兜底、飞书双轨、`$0` 配方重放、多池路由、CLI、Antigravity/Codex 双端 MCP 接入（实机验证通过）
- `[x]` **P3**：跨进程预算文件锁、HITL 私有单次令牌、飞书凭据完整性校验、隔离浅层 UIA、零独显 PTT 语音状态机、Even G2 3 行 HUD 桥接
- `[x]` **P4**：
  - `router/brain_store.py`（BYOK 多大脑：OpenAI / Gemini / DeepSeek / Custom，防切服务商泄密，2026-12 最新模型 SSOT 预设 + Gemini `thought_signature` & DeepSeek `reasoning_content` 透传）
  - `runtime/agent_loop.py`（独立有界 ReAct 工具循环，每步过门禁与急停）
  - `ui/server.py` + `ui/static/index.html`（`127.0.0.1` 防 DNS Rebinding 可视化桌面窗口，CSS Variables 明暗主题、中英双语、微信截图拖拽框选裁图、插件配置复制、实时进度气泡）
  - `pilot_wechat_capture_readonly` 多模态 `FastMCP Image` 回传 + `pilot_wechat_crop_image` 独占保存
  - `scripts/launch-ui.ps1` + `plugins/deepseek-harness/` 插件接入指南
- `[x]` **P5**：
  - `executor/visual_cursor.py`（网页 Skydive 风格贝塞尔光标拖尾、点击波纹、`target="_blank"` 新标签页接管、正文 `<article>` 优先提取）
  - `executor/desktop_actuator.py`（纯 Win32 Per-Monitor-V2 DPI 语义找窗、自动唤起、平滑贝塞尔移动 + 穿透点击光环 + 焦点锁 + 人类抢控/Esc 急停）
  - `BP-D-007` 策略放行微信只读 `desktop_view_click` 看大图与 `desktop_press_escape` 关闭（仍严禁微信 UIA 与自动发消息）
  - `desktop_list_windows` / `desktop_focus_window` / `desktop_capture_window` / `desktop_zoom_crop` / `desktop_view_click` / `desktop_scroll` / `desktop_press_escape` 7 个新工具接入 MCP 与独立循环
  - WinRT OCR 优先 `zh-Hans-CN` + 默认折叠展示；纯 DOM 安全 Markdown 渲染（零 `innerHTML`）
- `[x]` **P6 / P6.5**：
  - `ui/hud_window.py` + `ui/static/hud.html`（旋转斐波那契原子球桌宠、烟熏玻璃高对比度材质、2px Feather 图标、`#micBtn` 语音 PTT / 单击切换 + WebView2 原生回声消除 + 声波联动、`#modeBtn` 正交双轴模式浮层）
  - `executor/desktop_actuator.py`（纯 Win32 穿透点击光环 & Tutor 高亮指引、`DWMWA_EXTENDED_FRAME_BOUNDS` 精确边界、先点击后光环修复 UWP 悬停问题、通用鼠标右键/拖拽/Unicode 输入/安全快捷键）
  - `mcp_server/server.py` + `runtime/agent_loop.py`（新增 6 个通用桌面视觉工具、操作后自动附带验证截图与 `screen_changed`、旧截图滑窗压缩、连续无变化防死循环提示、SSE `/api/chat/stream` + `/api/chat/cancel`、`/api/voice/transcribe`）
  - `router/brain_store.py`（`gemini-4-helium` 预设、真实 Token 计费、Gemini/OpenAI 语音转写）
- `[x]` **P6.5.1 / P6.6**：
  - 极简双键唤醒式悬浮球 HUD（左 `■` 停止 / 右 `×` 关闭，22px 对称悬停浮现；静息柔和、悬停/输入高亮发光；双主题高反差自反转输入框 + 点云球逐点反差描边 + Win32 四周亮度自适应探测）
  - 右键自定义设置菜单（`打开设置 / 主面板`、`权限`、`资源`、`外观`、`语言`）+ 主面板 `/?settings=1` 自动展开设置抽屉并双向持久化同步
  - 后台无感网页模式（`background=True` 不抢前台焦点）+ 本机回环 CDP 挂载用户浏览器（`cdp_url`，新建专属标签页且断开时不关用户浏览器）
  - 本机鉴权操控/自检接口（`runtime.json` 句柄 + `POST /api/control/tool`）+ 可复用零成本可视化与多任务自检套件（`scripts/selftest_bobpilot.py`）
  - `router/brain_store.py`（新增 `gpt-6.1-terra` 预设 `$1/$5`、`reasoning_effort='none'` 工具调用兼容、以及按 `provider@origin` 隔离的多服务商 Key 槽位，切 OpenAI 保留 Gemini Key）
  - 已完成 `gpt-6.1-terra` 真机端到端 3 任务验收（后台无感读百度新闻、`Windows 设置 → 个性化 → 背景` 2 次点击直达、Tutor 模式不误点，总实耗 `$0.079`）
- `[x]` **P6.7（HUD 零卡死架构修复 + P0 信任与验证加固包，见 `BP-D-010`）**：
  - `ui/hud_window.py` + `ui/static/hud.html`：移除 `GetPixel` 阻塞采样与 `setInterval`/`mouseenter`/`focus` 亮度探测风暴，改用 `mss` 16×16 后台缓存非阻塞探测、`BeginInvoke` 安全属性写入、450ms 防抖几何落盘，并移除跨线程 `PermissionRequested` 绑定与原生 `title` 悬浮框
  - `host/safety.py` + `mcp_server/server.py`：`KillSwitch` 跨进程原子落盘同步；集中式 `_check_control_mode()` 全通道强制（封堵只看/指引写网页草稿与配方重放）；验证截图统一 `1600` 同尺度并新增目标 `48×48` ROI 像素差分（`roi_changed`）
  - `perception/desktop_vision.py`：复用单例 `dxcam` 消除重复实例日志噪声
  - `runtime/agent_loop.py`：新任务/空闲过期自动重置预算（严禁中途重置）、LLM 返回后二次取消校验、诚实完成契约（绝不把工具失败+空回复报为 `"已完成。"`）、单轮单写先观察后行动、连续 3 次无变化硬中止（`loop_halted`）及动态模式系统提示词
- `[x]` **P6.8（闭环竞品审计遗留项 + DeskDive 竞品归档，见 `BP-D-011`）**：
  - `host/safety.py` + `mcp_server/server.py`：新增跨进程 `DesktopWriterLock`（OS 非阻塞文件锁保护物理桌面写/焦/滚/按键）；新增 `get_resource_profile()` 驱动 `eco`/`balanced`/`live` 截图尺度、动作等待与历史保留（同尺度验证不变）
  - `router/brain_store.py` + `runtime/agent_loop.py`：`BrainClient` 传递 `task_state` 并回传 `budget_degraded` 软降级信号；独立对话接入 `recipe_list` / `recipe_replay`、`eco` 档按意图工具裁剪、6 轮纯文本短期历史与 HITL `continue_after_hitl()` 自动续跑
  - `ui/server.py` + `ui/static/hud.html`：新增 `POST /api/chat/reset`，HITL 恢复按钮传 `continue_task: true` 自动续跑并展示回复/步骤/审批卡
  - `references/2026-12-20-bobpilot-competitive-analysis.md`：补充归档 `lymvista/DeskDive`（MIT/Apache-2.0，纯 Rust 单二进制、Named Pipes + `runtime.lock`、Gemini 4 Live）
- `[x]` **P6.9（单胶囊极简 HUD + 零扩展双轨浏览器 + 微信三档开关，见 `BP-D-012`）**：
  - `ui/static/hud.html`：移除独立 `#workingBar`，进度与取消按钮合入主 `.input-dock`，打字自动切回发送并支持随时回车打断改口（单行不跳动）
  - `perception/browser_session.py` + `mcp_server/server.py` + `runtime/agent_loop.py`：新增 `browser_mode`（`auto` / `user_edge` / `cdp_edge` / `isolated`）与一键拉起无 `--enable-automation` 标记的原版 Edge 工作窗（`POST /api/actions/launch-clean-edge`），避免 Google 登录风控拦截
  - `security/policy.py` + `ui/server.py` + `ui/static/index.html`：新增 `wechat_mode`（`readonly` / `draft_assist` / `interactive_confirm`）三档开关并接入设置抽屉；UIA / Hook / 读库 / 后台轮询永久禁用
- `[x]` **P7 Phase 1（纯 Rust 单二进制 `bob-pilot.exe` v0.2.0，见 `BP-D-013`）**：
  - `rust/`（离线 LTO+strip 编译产物体积 **1.47 MB**，`1,538,560` bytes，零 Python/WebView2/Electron 依赖）
  - 原生 Win32 逐像素透明旋转斐波那契原子球 HUD（`hud.rs`，`UpdateLayeredWindow` + `Alt+Space` + 右键菜单切换模式/微信档位/急停/最小化/打开原版 Edge）
  - SID 锁定 Windows Named Pipe 单实例守护进程（`ipc.rs` + `runtime.lock`）+ 与 Python 完全互通的 `kill_switch.json` / `desktop_writer.lock` / `hud_prefs.json` / `audit.jsonl`（`state.rs` + `safety.rs`）
  - 纯 Win32 DPIv2 桌面执行与视觉引擎（`win32_desktop.rs`：截屏/ROI 局部差分/贝塞尔鼠标/Calm Guard/Unicode 打字/穿透光环与 Tutor 框/隐私剪贴板/无自动化标记 Edge 启动器）
  - 19 工具原生 stdio JSON-RPC 2.0 MCP Server（`mcp.rs`）+ 一键启动脚本 `scripts/launch-hud-rs.ps1`
- `[x]` **P7 Phase 2（防穿透拖拽 + 原生单胶囊对话界面 + WinHTTP BYOK 大脑，见 `BP-D-014`）**：
  - `rust/src/hud.rs`：圆球内部增加 `alpha=2` 圆形命中盘修复点间隙穿透，改用 `SetCapture` 联动拖拽 + 定时 `HWND_TOPMOST`；新增 Win11 圆角原生单胶囊输入框（`Enter` 发送/打断、`Esc` 取消/收起、`↑`/`■` 自动切换、Cue Banner 实时步骤）与自动防越界可滚动回复卡
  - `rust/src/brain.rs` + `rust/src/main.rs`：纯 WinHTTP HTTPS BYOK 客户端（复用 Windows 代理与 TLS 1.3，零 OpenSSL/tokio），复用 Python 的 `brain_config.json` 与 `budget_ledger.json`，完整实现有界 ReAct 桌面循环与 `bob-pilot ask`；LTO 发布版 **1.58 MB**（零警告）
  - `scripts/build-rs.ps1` + `scripts/launch-hud-rs.ps1`：Cargo 编译中间产物保留在本机配置的 `target-dir`，构建完成后自动同步单文件交付物至 `dist/bob-pilot.exe`（已 `.gitignore`），启动脚本优先运行 `dist/bob-pilot.exe`
- `[x]` **P8.1（`BP-D-015`：DeepSeek-1214 主力 + 缓存友好循环 + 日常浏览器复用 + 悬停极简桌宠 + 个人化）**：
  - `rust/src/brain.rs`：默认推荐 `deepseek-flash`（1214+，关闭长思考 `thinking.type="disabled"`，国内免代理直连）+ 可选授权兜底 `gpt-6.1-terra`（`allow_fallback=false` 默认不跨渠道切换）；缓存友好固定前缀 + 达到阈值分段摘要压缩；按缓存命中计费（`\$0.003/1M`）并审计记录实际返回 `reported_model` 与单任务限额（`25` 步 / `180s` / `\$0.20`）
  - `rust/src/win32_desktop.rs`：新增 `browser_open_url`（直接复用用户日常 Edge/Chrome 新开标签页，不传 `--user-data-dir` 与 `--enable-automation`）；隔离工作窗改为持久化 `edge_agent_profile`；新增 UIPI 管理员提权窗口检测（`is_window_elevated`）明确中文提示
  - `rust/src/state.rs`：`HudPrefs` 新增 `pin_input`（默认 `false`）与 `knowledge_registry`；自动生成并只读热加载 `%LOCALAPPDATA%\bob-pilot\AGENTS.md`；近期 6 轮会话经 `sanitize_text` 脱敏持久化至 `memory/recent_chat.json`；白名单环境变量 Key 引用（`env:VAR_NAME`，绝不私扫 `.env`）；纯 Rust 只读 `kb_lookup_projects`（屏蔽 `.env`/密钥/Cookie）
  - `rust/src/hud.rs`：输入框默认隐藏（仅留纯小球 0 遮挡），鼠标移到小球上不抢焦点平滑浮现（含过渡走廊 + 离开 1.2s 自动收起 + `Alt+Space` 键盘聚焦 + 右键「固定显示输入框」与「打开工作规范 (AGENTS.md)」）。P22b 按 BP-D-028 移除截屏排除
  - 单测：**27/27 通过**；Release LTO 单二进制 **1.64 MB**（`1,724,416` bytes）
- `[x]` **P8.1.5（互不干扰包：AI 专属光标 + 礼让暂停/橙球一键继续 + 纯 Rust 后台 CDP 网页桥）**：
  - `rust/src/win32_desktop.rs`：悬浮光标后续改为小箭头与八点反馈，P22b 允许录屏显示，操作完成后自动将物理光标归位至用户原处；新增 `wait_for_user_idle`（`GetLastInputInfo` ≥ 800ms 礼让等待，自动排除自身注入时间戳 `LAST_AGENT_INPUT_TICK`）
  - `rust/src/cdp.rs`（零新增 crate 依赖，纯 `std` + SHA-1 + RFC 6455）：仅限回环（`127.0.0.1`/`localhost`）连接持久化工作 Edge `edge_agent_profile`（`:9222`），自动拉起并执行后台 `web_bg_open` / `web_bg_snapshot` / `web_bg_click` / `web_bg_type`（零抢鼠标、零抢焦点，拦截高危点击与密码/支付输入框）
  - `rust/src/brain.rs` + `rust/src/safety.rs`：接入 4 个 `web_bg_*` 工具（`observe`/`tutor` 仅允许只读 `web_bg_snapshot`）；遇到 `paused_user_busy` / `human_takeover` / `focus_lost` 立即结构化暂停（`paused_for_user=true`）并写入明确继续上下文；清理未使用的 `compute_usage_cost_usd` 告警
  - `rust/src/hud.rs`：新增暖橙金色 `OrbState::Paused` 呼吸态与输入框提示，用户左键点击橙色小球（或右键菜单「▶ 继续暂停的任务」）即可一键接续刚才中断的任务
  - 单测：**36/36 通过（0 warnings）**；Release LTO 单二进制 **1.72 MB**（`1,803,776` bytes）
- `[x]` **P8.1.6（实时纠偏 + 线上表格极速通道 + 自描述防呆与一键初始化）**：
  - `rust/src/win32_desktop.rs`：新增 `encode_png_rgb` `Compression::Fast`（本地截屏编码提速 3–5×）；新增隐私保护 `read_clipboard_text`（自动脱敏、防敏感窗口、识别 TSV 行数）
  - `rust/src/brain.rs` + `rust/src/hud.rs`：接入 `steer_queue` 实时纠偏队列——任务运行中直接输入下一句回车，不杀线程不丢上下文，立刻跳过过期原计划动作并注入 `[用户实时纠偏]`；接入 `clipboard_read_text` 工具与线上表格（金山文档/飞书/腾讯文档/Google Sheets/Excel）`Ctrl+A → Ctrl+C → clipboard_read_text` 极速通道
  - `rust/src/mcp.rs` + `rust/src/cdp.rs` + `rust/src/main.rs`：新增 MCP `initialize.instructions` 协议级使用铁律、`pilot_clipboard_read_text`（工具总数 `23`）、错误 `hint` 自纠偏提示、`SKILL.md` 自动生成、以及 `bob-pilot init` 新机幂等初始化命令（自安装到 `%LOCALAPPDATA%\bob-pilot\bin\bob-pilot.exe` + 默认安全规则 + 区分零 Key MCP 模式与独立桌宠模式）
  - `rust/src/hud.rs`：右键菜单新增「复制给 AI 接入说明」；`scripts/build-rs.ps1` 构建自动同步稳定安装路径
  - 单测：**39/39 通过（0 warnings）**
- `[x]` **P8.1.7（Bob 风格纯 Rust 双标签右键菜单与模型/API 设置面板）**：
  - `rust/src/settings_panel.rs`：移除原生 Win32 `TrackPopupMenu`，改为与 `bob-bot/gateway/public/index.html` 明暗配色 Token 一致的纯软件 SDF 圆角弹出面板（零 WebView2、零新 crate），含「**快捷控制**」（继续暂停任务横幅、当前大脑卡片、权限/微信/资源分段选择器、3 个平滑 Toggle Switch、2×2 快捷操作格、急停与退出）和「**模型与 API**」（DeepSeek / OpenAI / Gemini / 自定义预设、模型 ID / Base URL / 密码掩码 API Key、一键引用 `env:` 环境变量、备用模型开关、立即生效保存按钮）
  - `rust/src/brain.rs`：新增 `save_brain_config_update` / `load_brain_config_view` / `load_provider_slot_hint`——按服务商独立槽位保存 Key，切换不丢旧 Key，UI 层绝不回传明文密钥
  - `rust/src/hud.rs`：通过无锁队列 + `WM_PANEL_CMD` 解耦面板与 `HUD_STATE`，彻底杜绝 `RefCell` 重入
  - 单测：**42/42 通过（0 warnings）**
- `[x]` **P8.1.8（纯 Rust 原生语音输入入口 + 无损热替换构建）**：
  - `rust/src/voice.rs`：零新增 crate，直调 `winmm.dll` 采集 16kHz 单声道 PCM16 音频，内置 RMS 静音自动断句（说话后停顿 1.4s 自动结束）；自动复用用户已配的 OpenAI Whisper / Gemini 音频槽位转写；若仅配 DeepSeek 或未配 Key，则自动零成本唤起 Windows 原生 `Win+H` 语音听写
  - `rust/src/hud.rs`：胶囊输入框发送键左侧新增对称 SDF 矢量麦克风按钮（待机/悬停/红灯聆听/蓝灯识别），转写完成后直接发送（任务运行中自动作为实时纠偏注入）
  - `scripts/build-rs.ps1`：改为 Windows 同目录无损热替换，严禁强杀在线 MCP 会话
  - 单测：**47/47 通过（0 warnings）**
- `[x]` **P8.2a + P8.2b（`BP-D-016`：L1 线上表格批读批填 + L2 纯 Rust UIA 伪 HTML + L3 放大镜 + MCP 延迟遥测）**：
  - **P8.2a（L1 快路）**：`rust/src/win32_desktop.rs` 新增 `is_valid_cell_ref` / `excel_col_label` / `summarize_tsv_table` / `paste_text_atomic` / `sheet_read_tsv`（可选 `Ctrl+G` 范围或 `Ctrl+A` → `Ctrl+C` → 隐私剪贴板读取 + 行列摘要 + `duration_ms`）、`sheet_fill_cells`（1–50 格逐格急停/取消/焦点校验 + 名称框或 `Ctrl+G` 跳格 + 原子粘贴回车）及 `desktop_batch`（1–12 步复合桌面批动作）；三者在 `observe`/`tutor` 模式下统一硬拦截。
  - **P8.2b（L2 UIA 伪 HTML + L3 放大镜）**：`rust/Cargo.toml` 启用本机离线缓存 `windows = "0.61.3"`（仅 `Win32_Foundation`/`Win32_System_Com`/`Win32_UI_Accessibility`）；新增 `rust/src/uia_html.rs`（工作线程 `CoInitializeEx` + `CUIAutomation` + `CreateCacheRequest` + `FindAllBuildCache` 上限 400 节点，500ms 硬超时 + 60s 慢窗口断路器，`quality_score < 0.35` 自动提示降级）；`is_uia_forbidden_process` 在调用任何 COM/UIA 前永久硬拦截 `weixin.exe`/`wechat.exe`/`wechatappex.exe`/`feishu.exe`/`lark.exe`；新增 L3 只读 `capture_zoom_crop_png`（`desktop_zoom_crop`）。
  - `rust/src/brain.rs` + `rust/src/mcp.rs`：接入 5 个新工具（MCP 工具总数 **`23 → 28`**），更新 `MCP_INSTRUCTIONS` 与 `build_system_prompt()`；MCP `tools/call` 记录 `mcp_tool_call`（含 `duration_ms` 与 `ok`，跳过 `pilot_audit_tail`）到 `AuditLogger`。
  - 单测：**50/50 通过（0 warnings）**；Release LTO 单二进制 **1.95 MB**（`2,046,464` bytes）
- `[x]` **P8.3a（`BP-D-017`：8 家服务商视觉/思考矩阵 + 内嵌极客 Advanced 控制台 + 极简右键菜单重构）**：
  - `rust/src/state.rs`：扩展白名单环境变量 `DASHSCOPE_API_KEY`/`ZHIPU_API_KEY`/`KIMI_API_KEY`/`MOONSHOT_API_KEY`/`DOUBAO_API_KEY`/`ARK_API_KEY`/`MINIMAX_API_KEY`（严禁私读 `.env`），新增 `save_agents_md` 与 `clear_recent_chat`。
  - `rust/src/brain.rs`：新增 8 家服务商 21 个主流模型 SSOT 目录（`curated_model_catalog`），按服务商准确映射 `thinking_level`（`preview_thinking_params`），接线 `max_steps`/`max_task_secs`/`max_task_usd`/`max_image_edge` 硬限额与纯文本模型截图跳过提示，新增 `load_console_brain_state` / `save_provider_key_slot` / `save_console_brain_config` / 用户触发式 `ping_model_connectivity`。
  - `rust/src/console.rs` + `rust/src/console.html` + `rust/src/main.rs`：零新增 crate 纯 Rust 回环 `127.0.0.1` 内嵌极客控制台（`Host` 校验 + 128-bit 随机 Token 鉴权），含 4 个标签页（模型与推理 / 安全与模式 / 规则与记忆 / 极客遥测与 MCP），新增 `bob-pilot.exe console` 命令。
  - `rust/src/settings_panel.rs` + `rust/src/hud.rs`：重构为 `256px` 宽单列极简右键菜单（移除 Win32 子 `EDIT` 控件与拥挤双标签），顶部显示当前模型/思考档与 `高级 ↗` 入口，后台线程打开高级控制台不阻塞 HUD。
  - 单测：**55/55 通过（0 warnings）**
- `[x]` **P8.3a.1（独立原生无边框窗口 + 纯黑白灰极简配色 + 白领中文文案 + 双层亚像素抗锯齿胶囊，`92d8d35`–`bd5901e`）**：
  - `rust/Cargo.toml` + `rust/src/console.rs` + `rust/src/main.rs`：嵌入离线缓存 `webview2-com 0.38.2` 于 `bob-pilot.exe` 自有原生 Win32 窗口（完全告别 Edge 同步弹窗），去原生边框并内置 `36px` 拖拽/缩放标题栏，默认 DPI 自适应 `960×840`；`bob-pilot.exe console` 随窗口关闭自动退出。
  - `rust/src/console.html` + `rust/src/settings_panel.rs`：全部切换为纯黑白灰极简配色与白领友好中文文案（原始 JSON 参数默认折叠、中文思考档位标签）。
  - `rust/src/hud.rs`：移除 `CreateRoundRectRgn` / `SetWindowRgn` 1-bit 硬裁切，输入框胶囊改为双层 `UpdateLayeredWindow(ULW_ALPHA)` 预乘 BGRA + 解析 SDF 亚像素抗锯齿 + 纯黑白灰统一配色。
  - 8 家服务商 API Key 槽位（DeepSeek / Qwen / Zhipu / Kimi / Doubao / MiniMax / OpenAI / Gemini）已在本机 `brain_config.json` 完成预填并保留备份。
  - 单测：**56/56 通过（0 warnings）**；Release LTO 单二进制 **`2.14 MB`（`2,245,632` bytes）**，`dist\bob-pilot.exe` 与 `%LOCALAPPDATA%\bob-pilot\bin\bob-pilot.exe` SHA-256 字节级一致；`mcp --self-test` 返回 `tool_count: 28`。

### [x] P8.3b 收口完成（`BP-D-018`）

2026-12-21 本机验收通过。离线单测 66/66，测试和 Release 编译均无警告，双份二进制哈希相同，原有 3 个 MCP 会话持续运行。`mcp --self-test`、`doctor`、`connect --json` 与 HUD 冒烟均退出 0，工具数 28。见[验收记录](evidence/2026-12-21-p8-3b-verification.md)和[回执约定](FEATURES.md)。

- [x] **`execution_status` 五档统一回执**：在桌面与后台 CDP 执行工具返回体中补充 `execution_status`（`confirmed` / `dispatched` / `partially_dispatched` / `not_executed` / `failed`），兼容保留既有 `ok` / `status` 字段。
- [x] **UIA 密码控件硬隐藏 + 批动作回执脱敏**：在 `rust/src/uia_html.rs` 缓存 `UIA_IsPasswordPropertyId` 并彻底隐藏密码框名称与值；`sheet_*` / `desktop_batch` 回执经 `sanitize_text` 脱敏。
- [x] **`pilot_doctor` 结构化能力矩阵**：输出 `cdp_work_edge_ready`、`uia_available`、`voice_backend`、`elevation_uipi` 及 `known_boundaries`（UAC、锁屏、WSL 等）。
- [x] **DSH 插件契约对齐**：更新 `plugins/deepseek-harness/mcp-snippet.json` 与 `plugins/deepseek-harness/README.md` 为纯 Rust `bob-pilot.exe mcp`（28 工具 + `connect --json` 自描述契约）。

> **硬红线**：后台 CDP/只读探测绝不因用户动鼠标中断；保留独立 HUD 与原生设置窗（双轨同核）；截屏零落盘；微信 PC 4.0 / 飞书永久禁 UIA；严禁强杀在线 MCP 会话（使用 `.\scripts\build-rs.ps1 -Offline` 无损热替换）。

</details>

## 2. 正式基线与历史验收

### 0.4.1（RC6c 转正）

[构建与校验记录](evidence/2026-12-28-rc6c.md#release-041)列出本次发布文件和回退方法。

### 0.4.0（RC6b 转正）

[构建与校验记录](evidence/2026-12-26-rc6.md#release-040)列出双文件 SHA-256、兼容性和回退方法。候选版的文件名供复现实验时参考，不要求在本机长期保留这些文件。

### P20b（正式版，2026-12-22）

- [x] 经用户确认，无损热同步、稳定路径自检及离线分发包验证通过。[构建指纹与未验范围](evidence/2026-12-22-office-reliability.md#p20b-release)

### 运行时模型目录（上版，2026-12-22）

- [x] 按 [models.json 1.0.0](model-catalog-schema.md) 加载本地文件与可选订阅。独立版、模型设置、连接检查及 MCP 委派共用目录。内置 8 家 12 款兜底，移除原先单独生成豆包快照的步骤。
- [x] 离线测试 134 通过、0 失败，跳过 1 项付费视觉测试。`scripts/build-rs.ps1 -Offline -CandidateOnly` 仅生成 `dist/bob-pilot-catalog-preview.exe`。隔离回环验证本地优先、匿名 GET、缓存命中、损坏回退、订阅来源隔离、慢请求 3.83 秒返回和 MCP 自检 28 工具通过。匿名订阅样本解析 13 家 29 款，未验证账号权限或付费推理。
- [x] 思考档位候选版使用 `scripts/build-rs.ps1 -Offline -CandidateOnly -CandidateTag thinking` 生成 `dist/bob-pilot-thinking-preview.exe`。按供应商、模型和协议校验主备、探测、委派及界面预览。抽取公开目录 13 家 29 条线路，旧候选版可解析，新候选版匿名订阅曾超时回退，重试成功，缓存复读通过。27 条支持的线路共校验 111 个显式档位，另两条原生 Messages 只记录能力。Rust 离线测试 136 项通过，1 项付费测试跳过。MCP 28 工具自检通过。`node scripts/check-thinking-ui.cjs <models.json>` 在模拟 DOM 中检查了 275 次档位选择与参数预览，未进行付费推理或在线窗口替换。
- [x] [视觉能力与目录刷新验证](evidence/2026-12-22-catalog-vision.md)已完成。新增独立候选版，验证 30 条公开线路、手动刷新、分组、未知状态与离线回退。当前测试脚本默认使用视觉候选版。
- [x] 经确认通过 `scripts/build-rs.ps1 -Offline` 无损同步正式版。稳定安装、dist 与视觉候选版哈希一致。离线分发包包含 EXE 和独立目录快照。本机保留订阅，已刷新至 30 条。现有进程不强制重启。[正式分发验证](evidence/2026-12-22-catalog-vision.md#正式分发验证)

### P8.3c 至 P9 首批

- [x] **HUD** 统一原生编辑框与胶囊的物理像素边界、底色和透明度。重新唤起前同步绘制。菜单提示 Windows 实际保护的窗口数量，本机为 2/4。
- [x] **P8.3c** 放大镜可选本机 WinRT OCR、中文包探测和流式进度。OpenAI、DeepSeek 在 `live` 档启用 SSE，工具参数收齐并验证后才进入执行阶段。
- [x] **P8.4** 普通文本和表格读回复核、剪贴板更新校验、阻止同轮重复写入，HUD 批任务按已发出数量续做，单步中途注入则停止。
- [x] **P8.5** 固定 10 组离线回归全部通过。完整测试 82/82，编译无警告，安装与发布程序哈希一致。
- [x] **P8.6** 纯 Rust 支持本地 v1 网页配方列举、校验与受控重放。已通过隔离 Edge 本机页面联调。
- **P9 首批** 语音中断、旧转写丢弃、多轮纠偏、同一轮增量画面和 CDP 响应提速。双向持续语音未开启。真实办公场景、外部模型与硬件联调单列验收，不计入离线通过率。

决策见 `BP-D-019`，使用入口和限制见[功能说明](FEATURES.md)，后续事项见[需求池](../todo.md)。

### 旧版 `e502845` 复现记录（下述问题已作本地修复）

- **正常显示已获用户确认。** 输入区与胶囊的色差已消失。跨屏缩放仍待验证。用户随后提供的截屏中，输入区域为 252×22 像素的矩形，采样颜色与外部背景一致。编辑宿主被系统排除，底板为编辑区留空，截屏完整性仍有问题。
- **麦克风交互待改进。** 用户在静音时再次点击麦克风希望取消，随后看见短暂的 WinHTTP 提示。旧版再次点击会结束采集，录音长度达到 4000 个采样点即可能进入转写，没有要求实际检测到说话。错误码未能从本地记录确认，调查期间没有重新发送转写请求。
- **普通网页输入复测发现目标可能错位。** 在隔离的本机 Edge 测试中，页面 A 和 B 都曾被观察，首个输入框均为 `b1`。最后观察 B，再切回 A，按 B 的编号输入，结果写入 A、B 保持为空，回执为 `confirmed`。本次仅操作测试页。普通网页动作与已绑定单个标签页的配方回放需分开验收。

### P9 本机复核（BP-D-020）

- [x] 截图保留输入文字，静音取消，桌宠单实例与设置窗口归属。实机检查同一窗口复用，混合 DPI 仍待跨屏手测。
- [x] 21 个预设共 79 种档位组合通过离线请求比对，四个反馈模型通过 WebView2 切换和本机模拟响应测试。未验证线上鉴权或开通状态。
- [x] 双标签页错写回归通过，表格目标和剪贴板变化保护、未完成任务回执通过离线用例。全量 91/91，固定回归 10/10 组，28 工具。

### P10 输入安全与人机协同（BP-D-021）

[事故审查](evidence/2026-12-21-hud-hotkey-incident.md) · [定稿决策](DECISIONS.md) · [本地验收记录](evidence/2026-12-21-p10-hitl-and-hotkey-verification.md)

- [x] Phase A 完成 HUD 控制台隔离、短组合键同批提交和按实际数量补偿、共享目标校验、正常退出收尾和最小 panic 日志。先通过 96 项测试及独立控制台对照。
- [x] Phase B 完成前台礼让、独立暂停与停止、继续前只读对账和人工编辑保护。后台 CDP 不检查本地用户空闲时间。完成等待接力、提示与可选倒计时。最终 106 项测试、12 组回归通过，28 个 MCP 工具。
- [ ] 用户实机终验。核对工作簿网格暴露能力、跨屏及权限切换、语音纠偏、提示和快捷键冲突。不可读的画布表格暂停后保守停写。该阶段未确认现场事故的实际组合键。

### P11 协议、视觉校正、浏览器硬约束与回复卡收口（BP-D-023）

[十一模型对照](evidence/2026-12-21-fair-comparison.md) · [浏览器与 OCR 排查](evidence/2026-12-21-browser-and-ocr.md) · [本地离线验证](evidence/2026-12-21-p11-responses-browser-reply-verification.md)

- [x] OpenAI `gpt-6*` 正式接入 `/v1/responses`（`rust/src/brain/responses.rs`），连通性探测同步切换 `/responses`。
- [x] `MiniMax-M4` / `qwen3.8-flash` 目录修正为 `vision: true`（保留旧配置纯文本默认）；工作区全局 `unified_model_registry.json` 同步校准。
- [x] `browser_mode` 执行层硬约束（`ActionGate::check_browser_mode`）+ 高级设置页「浏览器策略」分段控件。
- [x] HUD 回复卡双层亚像素 SDF 透明圆角 + WinHTTP 与工具失败脱敏原因直显。
- [x] 全量离线单测 **125/125**、固定回归 **12/12 组**、`mcp --self-test`（28 工具）、`doctor` 与 `hud` 冒烟全部通过；`dist\bob-pilot.exe` 与安装版热同步一致（`2.52 MB`，SHA-256 `C6349BD5E0F236182E96A41165450D97DDA21930A18D9440B38CF2170F72B5BB`）。
- [ ] 用户实机终验：`gpt-6.1-terra` / `gpt-6.2-sol` 线上 Responses 连续工具调用与回复卡不同 DPI 观感。

<a id="preview"></a>
## 3. 版本验证

### P32 候选验证

以下命令只生成候选。测试使用临时数据和本机合成输入。交互窗口测试依次运行，鼠标测试期间不要切入目标。真实模型、真实 IM 和正式同步不在本轮范围。

~~~powershell
cargo test --offline --manifest-path rust/Cargo.toml
.\scripts\regression-rs.ps1
.\scripts\build-rs.ps1 -Offline -CandidateOnly -CandidateTag p32
python -B -X utf8 scripts/pack-onboarding-trial.py --candidate p32
$exe = ".\dist\bob-pilot-p32-preview.exe"
python -B -X utf8 references/2026-12-25-noca-probe.py $exe --verify-p32
python -B -X utf8 scripts/check-p32.py $exe
python -B -X utf8 scripts/check-excel.py $exe
python -B -X utf8 scripts/check-p29.py $exe --p30 --p32
~~~

### P31 问答卡片与本地历史

在临时目录中解压上一版正式 ZIP，确认旧 EXE 与[发布记录](evidence/2026-12-24-p30.md#release-032)一致。测试时指针停在屏幕内部，临时小球会定位到指针下方。夹具只使用合成记录。正式构建会同步到用户安装目录，需有明确授权。

~~~powershell
.\scripts\build-rs.ps1 -Offline
python -B -X utf8 scripts/pack-onboarding-trial.py --release
python -B -X utf8 scripts/check-history-cards.py dist/bob-pilot.exe "$env:TEMP\bp-032\bob-pilot.exe"
python -B -X utf8 scripts/check-history-trial.py dist/bob-pilot.exe
python -B -X utf8 scripts/check-onboarding-trial.py --release
~~~

仅验证候选版时构建参数追加 `-CandidateOnly -CandidateTag p31`，打包与引导验证改用 `--candidate p31`，历史测试的第一个参数改用 `dist/bob-pilot-p31-preview.exe`。

### P23d 历史验证

P23d 使用以下命令构建候选和校验合成目标。最后一项在当前桌面短暂显示空白测试窗口，仅在允许切窗时手动运行。

~~~powershell
.\scripts\build-rs.ps1 -Offline -CandidateOnly -CandidateTag p23d
python -B -X utf8 scripts/pack-onboarding-trial.py --candidate p23d
python -B -X utf8 scripts/check-p23.py
python -B -X utf8 scripts/check-p23-focus.py
~~~

默认浏览器联测独立于回归。仅在明确允许打开测试标签时运行 `scripts/check-p23-search.py --open-test-tab`。仅隔离 BobPilot 状态，禁止重定向浏览器用户目录。日常 Edge 实测保留原窗并新增一个标签，原前台归还失败。单标签意图与归还核验的修正已打入 P24。详见 [P23d 记录](evidence/2026-12-23-p23.md#p23d)。

P23c 候选复现步骤如下。默认浏览器测试用 Windows 当前协议关联，不改变默认浏览器设置。

```powershell
.\scripts\build-rs.ps1 -Offline -CandidateOnly -CandidateTag p23c
python -B -X utf8 scripts/pack-onboarding-trial.py --candidate p23c
python -B -X utf8 scripts/check-onboarding-trial.py --candidate p23c
```

P23b 复现步骤如下。最后一项需本机已安装 Edge，只访问回环测试页，使用全新临时配置。

```powershell
.\scripts\build-rs.ps1 -Offline -CandidateOnly -CandidateTag p23b
python -B -X utf8 scripts/pack-onboarding-trial.py --candidate p23b
python -B -X utf8 scripts/check-onboarding-trial.py --candidate p23b
cargo test --manifest-path rust/Cargo.toml --offline edge_loopback_single_navigation -- --ignored --test-threads=1
```

P23a 保留旧候选文件，以下命令单独构建并验证菜单调整版。

```powershell
.\scripts\build-rs.ps1 -Offline -CandidateOnly -CandidateTag p23a
python -B -X utf8 scripts/pack-onboarding-trial.py --candidate p23a
python -B -X utf8 scripts/check-onboarding-trial.py --candidate p23a
```

P23 复现命令如下。只构建独立候选，不更新正式安装。P22d 正式版见[原始验证](evidence/2026-12-23-onboarding.md)。测试在临时目录打开独立桌宠，需要开发机有 pywin32 和 websocket-client。终端用户无需这些依赖。

```powershell
.\scripts\build-rs.ps1 -Offline -CandidateOnly -CandidateTag p23
python -B -X utf8 scripts/pack-onboarding-trial.py
python -B -X utf8 scripts/check-onboarding-trial.py
python -B -X utf8 scripts/check-p23-upgrade.py --previous <P22d-exe> --target dist/bob-pilot-p23-preview.exe
python -B -X utf8 scripts/check-p23.py
python -B -X utf8 scripts/check-p23.py --read-fixture
```

升级测试要求 dist 中保留原 P22d 正式 EXE，先核对 SHA-256，再在临时目录执行两次换版。取帧测试只读取夹具自己的两个窗口。[复测结果和边界](evidence/2026-12-23-p23.md)。

下列命令复现 P22c 发布前的候选。后续开发请另设候选标签，避免覆盖该验证文件。在仓库根目录执行。离线构建要求本机已缓存依赖。候选构建只生成单独命名的文件，跳过稳定路径同步。使用独立状态目录运行隔离检查，避免修改常用配置。

```powershell
cargo test --manifest-path rust/Cargo.toml --offline
.\scripts\regression-rs.ps1
.\scripts\build-rs.ps1 -Offline -CandidateOnly -CandidateTag p22c
$exe = '.\dist\bob-pilot-p22c-preview.exe'
$before = $env:BOB_PILOT_STATE_DIR
try {
    $env:BOB_PILOT_STATE_DIR = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
    .\scripts\check-icon.ps1 -Exe $exe
    & $exe guide
    & $exe capabilities --json
    & $exe doctor
    & $exe mcp --self-test
    & $exe hud --smoke-exit-ms 400
    python -B -X utf8 scripts/check-p12.py $exe
} finally {
    $env:BOB_PILOT_STATE_DIR = $before
}
```

经允许，可在交互桌面执行 `python -B -X utf8 scripts/check-p14.py dist/bob-pilot-p22c-preview.exe`。该开发夹具需要 Tk 与 Pillow，生成两扇临时窗口并通过候选 MCP 读图、切换与归还。另见[任务栏实测命令](evidence/2026-12-22-p14.md#p14c)，会实际移动鼠标并切换窗口。正式同步、在线付费验证和真实前台操作须另行授权。原有 HUD 和 MCP 进程无需为源码同步退出。

## P24 个人操作意图记忆

基于 P23d 工作区实现 P24.1–6。仅构建候选，保留正式版与已有用户配置。微信只读当前末句，Google 仅搜索该文字，每轮最多一个新标签。用户接管、隐私风险或不明确的写入立即停止。

[P24 候选验收、用量与复验命令](evidence/2026-12-23-p24.md)。256 项离线测试通过，21 组回归通过。两种真实微信问法均命中三项习惯，未发起搜索。公开模拟聊天通过日常 Edge 单标签检索和原窗口归还。长消息完整读取仍待验证。正式版保持 P22d。
