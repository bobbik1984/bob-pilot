# BobPilot 桌面协作研究 · 隔离验证记录

2026-12-20 · [返回分析报告](../../references/2026-12-20-bobpilot-competitive-analysis.md) · 仅作研究证据，不变更产品验收状态。

## 1. 范围和可重复条件

- 固定提交 `993ad68851e4998a0c3c3080f2c164f450ad3adf`。提取该提交中的 `src/`、`policies/`、`tests/` 至外置临时目录。运行时屏蔽字节码写入。所有状态、账户替身、浏览器资料与日志均为临时测试数据。
- Windows，Python 3.13.7，Playwright 1.58.0，浏览器报告 159.0.4402.55，Pillow 10.4.0，ImageHash 5.0.3，SciPy 1.17.1。无真实按键、鼠标、个人账号或桌面抓取，无外部模型请求。试验使用本机回环测试页。
- 研究期间主分支由 `d990b20` 更新至 `993ad68`。前者的独立 77 测试和探索性样本不累计计数。下列结果取后者。首次沙箱内浏览器组停在 Python `socket._fallback_socketpair`，设 50 秒栈追踪定位到 Playwright 创建 asyncio 事件循环。结束阻塞的测试后，获准在沙箱外使用同一提交、本机回环和隔离浏览器重跑。
- 复现时从指定提交的干净副本根目录运行，下列两段 Python 分别用 UTF-8 放在外置临时文件，按 `python -B -X utf8 <脚本路径>` 执行。无需真实密钥。不要改为生产浏览器或真实站点。

```powershell
$env:PYTHONPATH = 'src;tests'
python -B -X utf8 -m unittest test_action_gate test_safety_and_loops test_mcp_server test_agent_loop test_desktop_actuator test_model_router test_brain_store test_recipes.RecipeTests.test_store_rejects_password_and_secrets -q
python -B -X utf8 -m unittest -v test_recipes.RecipeTests.test_store_roundtrip_and_real_edge_replay test_web_e2e_local
```

第一组 85 例全部通过，1.849 秒。第二组 4 例全部通过，14.389 秒，覆盖配方回放、会话隔离、滚动后新标签页正文、表单与人工接管等。这是定向回归，未运行全部套件。耗时包含框架工作，不代表产品响应速度。

## 2. 本机网页实验

在 [既有网页夹具](../../tests/test_web_e2e_local.py) 的草稿页面先准备初始状态，随后切换模式并通过服务方法请求填写。直接读回 textarea 和页面状态。没有点击提交，没有通过真实模型或 HUD 发出操作。

| 模式 | 服务返回 | 草稿变为指定字符串 | 页面状态 |
|---|---|---|---|
| 只看 | ok | 是 | DRAFT |
| 指引 | ok | 是 | DRAFT |
| 协作 | ok | 是 | DRAFT |
| 代办 | ok | 是 | DRAFT |

在同一服务内把 Web 任务起始时间向前拨 181 秒，复用浏览器打开本地搜索页得到 `denied / task time limit reached (182.4s > 180.0s)`。显式调用 `start_new_task()` 后相同请求得到 `ok / navigated`。这是时钟模拟，未实测用户等待三分钟、重新发起对话的完整界面链路。

```python
from pathlib import Path
from tempfile import TemporaryDirectory
from test_web_e2e_local import _FixtureHandler
import faulthandler, threading, http.server
from bob_pilot.mcp_server.server import BobPilotMcpService
faulthandler.dump_traceback_later(75,exit=True)
with TemporaryDirectory() as tmp, http.server.ThreadingHTTPServer(('127.0.0.1',0),_FixtureHandler) as httpd:
    threading.Thread(target=httpd.serve_forever,daemon=True).start()
    root = 'http://127.0.0.1:'+str(httpd.server_port)
    svc = BobPilotMcpService(state_root=Path(tmp))
    try:
        svc.session.open("fixture",background=True)
        print("engine",svc.session.page.context.browser.version)
        for mode in ('observe','tutor','copilot','auto'):
            svc.set_modes(control_mode='copilot')
            snap=svc.web_executor.goto(root+'/form').data['snapshot']
            target=next(item for item in snap['elements'] if item['tag']=='textarea')
            svc.set_modes(control_mode=mode)
            res=svc.browser_act(action='type_som',som_id=target['som_id'],text='demo-'+mode)
            print(mode,res['status'],svc.session.page.locator('textarea').input_value()=='demo-'+mode,
                  svc.session.page.locator('#status').inner_text())
        svc.set_modes(control_mode='copilot')
        svc.web_executor.task_state.started_at-=181
        res=svc.browser_open(profile_name="fixture",url=root+'/search',background=True)
        print("aged",res.get('status'),res.get('message'))
        svc.web_executor.start_new_task()
        res=svc.browser_open(profile_name="fixture",url=root+'/search',background=True)
        print("fresh",res.get('status'),res.get('message'))
    finally:
        svc.session.close()
        httpd.shutdown()
```

## 3. 控制、返回值和视觉判别实验

以下为模拟执行和合成数据。测试替换了工具分发和模型响应，检查主循环如何处理既定结果。真实键鼠、模型、图片内容均未参与。两个服务实例在同一进程内共用临时状态目录。

| 输入 | 观测结果 | 可支持的判断 |
|---|---|---|
| 同一模拟点击连续四轮返回画面不变 | 分发 4 次，末轮 ok | 主循环有提示，未按第 3 次强制中止该路径 |
| 工具返回 tool_error，随后模型无动作且正文为空 | ok，已完成。 | 返回层可误报完成 |
| 同一轮给出两个连续的模拟点击 | 分发 2 次 | 工具间没有强制模型重读界面的步骤 |
| 模拟模型生成最终回复时设取消事件 | 0 次执行，仍返回 ok | 存在过期完成回执，不能推断发生了额外输入 |
| 只看和指引各请求一次网页点击与填写 | 两种模式都各分发 1 次点击和 1 次填写 | 模拟分发层观察，实际填写另见第 2 节 |
| A 触发急停，B 独立构造 | A 为 True，B 为 False | 同目录不自动共享急停，未测真实跨进程时延 |
| 完整工具描述与假设只传三项浏览器工具和预算查询 | 21 项 6704 B，4 项 1035 B | 紧凑 JSON 的 UTF-8 字节数，不是计费 token 数或整轮流量 |

**图像实验。** 40 个固定种子生成不同长度的表格条带，1920×1080。每张各复制出完全不变、填入 10×10 黑色方块、仅右上角横幅变化、仅控件外框变色四种情况。使用项目缩放、感知哈希和汉明距离函数，以距离大于零判为发生变化。核对 `desktop_click` 路径前后长边 800 与 1600 像素。对照组前后均为 1600。另用原图 24×24 已知区域做字节比较和靶标中心色检查。

| 测量 | 完全不变 | 填入方块 | 仅横幅 | 仅外框 |
|---|---:|---:|---:|---:|
| 整图 800→1600 判变 | 7/40 | 6/40 | 40/40 | 未测 |
| 整图 1600→1600 判变 | 0/40 | 5/40 | 40/40 | 未测 |
| 局部原像素判变 | 0/40 | 40/40 | 0/40 | 40/40 |
| 仅合成靶标的中心已填色 | 0/40 | 40/40 | 0/40 | 0/40 |

中心色是本夹具特意设置的答案，不能拿它做通用控件识别。该实验没有界面动画、OCR、遮挡、缩放移动或真实应用语义，不能外推任务成功率。真实桌面的优先验证项是控件状态、页面内容或文件结果。

```python
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace as NS
from unittest.mock import Mock, patch
import json, random, statistics, threading
from PIL import Image, ImageDraw
from bob_pilot.mcp_server.server import BobPilotMcpService
from bob_pilot.runtime.agent_loop import StandaloneAgentLoop, _TOOL_SCHEMAS
from bob_pilot.perception.desktop_vision import downscale_image, _compute_phash_hex, hamming_distance_hex
from bob_pilot.security.policy import TaskBudgetState

web = [t for t in _TOOL_SCHEMAS if t['function']['name'].startswith('browser_') or t['function']['name']=='budget_status']
for tools in (_TOOL_SCHEMAS,web):
    print('schema count,bytes',len(tools),len(json.dumps(tools,ensure_ascii=False,separators=(',',':')).encode('utf-8')))
def call(i):
    return dict(id=str(i), name="desktop_click", arguments='{"x_norm":500,"y_norm":500}')

def trial(svc, responses, result, event=None):
    store = Mock()
    store.load.return_value = NS(api_key=True, provider='fixture', model='fixture')
    fake = Mock()
    fake.chat_with_tools.side_effect = responses
    loop = StandaloneAgentLoop(svc, store, brain_client=fake)
    with patch.object(loop, '_dispatch_tool', return_value=result) as action:
        ret = loop.run('fixture', cancel_event=event)
        print(action.call_count,ret['status'],ret['reply'][:35])

with TemporaryDirectory() as root:
    svc = BobPilotMcpService(state_root=Path(root))
    first = dict(ok=True,tool_calls=[call(1)])
    last = dict(ok=True,tool_calls=[],content='done')
    print('unchanged')
    trial(svc,[first]*4 + [last],dict(ok=True, screen_changed=False))
    print('failure followed by an empty model response')
    trial(svc,[first,dict(ok=True,tool_calls=[],content='')],dict(ok=False,status='tool_error'))
    print('two calls in one turn')
    trial(svc,[dict(ok=True,tool_calls=[call(1),call(2)]),last],dict(ok=True,screen_changed=True))
    cancelled = threading.Event()
    def during(*args,**kwargs):
        cancelled.set()
        return last
    print('cancel during final answer')
    trial(svc,during,{},cancelled)
    print('mode, web fill dispatch count, web click dispatch count')
    with patch.object(svc.web_executor,'type_som',return_value=NS(ok=True,status='fake',message='',data={})) as fill, patch.object(svc.web_executor,'click_som',return_value=NS(ok=True,status='fake',message='',data={})) as click:
        for mode in ('observe','tutor'):
            svc.set_modes(control_mode=mode)
            fill.reset_mock()
            click.reset_mock()
            svc.browser_act(action='type_som',som_id=1,text='demo')
            svc.browser_act(action='click_som',som_id=2)
            print(mode,fill.call_count,click.call_count)
    other = BobPilotMcpService(state_root=Path(root))
    svc.kill_switch.trigger('fixture')
    print('shared root, local stop, second stopped',svc.kill_switch.is_triggered, other.kill_switch.is_triggered)
    state=other.web_executor.task_state
    state.started_at-=181
    print('aged vs fresh at budget check',other.budget_ledger.check(0,task_state=state)[0],other.budget_ledger.check(0,task_state=TaskBudgetState())[0])

def ph(img,n):
    return _compute_phash_hex(downscale_image(img,n))

dist=[[] for _ in range(6)]
roi=[0,0,0,0]
filled=[0,0,0,0]
for seed in range(40):
    rng=random.Random(seed)
    image=Image.new('RGB',(1920,1080),'white')
    draw=ImageDraw.Draw(image)
    draw.rectangle((0,0,1919,79),fill=(90,105,120))
    for y in range(108,1050,37):
        for x in (35,380,780,1200):
            draw.rectangle((x,y,x+rng.randrange(45,325),y+11),fill=(130,140,155))
    draw.rectangle((1730,530,1745,545),outline='black',width=2)
    small=image.copy()
    ImageDraw.Draw(small).rectangle((1733,533,1742,542),fill='black')
    other=image.copy()
    ImageDraw.Draw(other).rectangle((1550,20,1900,65),fill='white')
    pre=ph(image,800)
    base=ph(image,1600)
    pairs=[(pre,base),(base,base)]
    for changed in (small,other):
        h=ph(changed,1600)
        pairs.extend([(pre,h),(base,h)])
    hover=image.copy()
    ImageDraw.Draw(hover).rectangle((1730,530,1745,545),outline=(35,95,170),width=2)
    box=(1726,526,1750,550)
    before=image.crop(box).tobytes()
    for i,after in enumerate((image,small,other,hover)):
        roi[i]+=int(before!=after.crop(box).tobytes())
        filled[i]+=int(after.getpixel((1737,537))==(0,0,0))
    for bucket,value in zip(dist,pairs):
        bucket.append(hamming_distance_hex(*value))
for label,bucket in zip(('same-800-1600','same-1600-1600','mark-800-1600','mark-1600-1600','banner-800-1600','banner-1600-1600'),dist):
    print(label,'positive',sum(v>0 for v in bucket),'of',len(bucket),'median',statistics.median(bucket),'max',max(bucket))
print('ROI changed (identical,mark,banner,hover)',roi)
print('synthetic center filled',filled)
```

## 4. 证据边界

本记录只对上述提交、入口和条件负责。未测竞争产品、真实模型成功率、线上费用、显卡利用率、用户日常登录状态、物理急停时延或连续五天办公表现。历史真机体验及费用单列在 [项目阶段文档](../CURRENT_STAGE.md) 和 [既有实机记录](2026-12-19-p1-p2-live-acceptance.md)。
