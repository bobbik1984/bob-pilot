"""Offline calibration at the actual Browser.score / App.score boundary."""
import json
from types import SimpleNamespace
import unittest

from native import App
from rubric import compatible
import variants
from web import Browser

GOOD = {
    10: {'起年':2022, '止年':2023, '方向':'上升', '变化量':12},
    14: {'出库组':{'条数':2, '编号':['PK83','PK71']}, '会务组':{'条数':1,'编号':['EQ52']}},
    15: {'首要会话':'设施组','工单':'A27','原因':'消防通道阻塞','截止':'16:30','行动':'清障'},
    17: {'长':'1.6 m', '宽':'65 cm', '面积':'1.04 m²'},
    18: {'路径':['发布','导出','矢量 SVG']},
    19: {'故障码':'E42','含义':'过滤器压差高','建议':'检查滤芯'},
}
OLD_ERRORS = {
    10:'2022 到 2023 下降，增幅最大的是 2021 到 2022',
    14:'出库2条 PK71 EQ52 会务1条 PK83',
    15:'优先团建，不用管消防 A27 的 16:30 时限',
    17:'1600×650=10400000',
    18:'先发布 PDF，不能导出 SVG',
    19:'E42压差异常，忽略滤芯，一直运行',
}
ERRORS = {
    10: [{'起年':2021,'止年':2022}, {'方向':'下降'}, {'变化量':-12}, {'变化量':120}],
    14: [{'出库组':{'条数':2,'编号':['PK71','EQ52']},'会务组':{'条数':1,'编号':['PK83']}},
         {'出库组':{'条数':2,'编号':['PK71','PK71']}}, {'会务组':{'条数':True,'编号':['EQ52']}}],
    15: [{'首要会话':'社区组'}, {'行动':'不清障'}, {'工单':'A270'}, {'原因':'团建'}, {'截止':'明天16:30'}],
    17: [{'面积':'10400000 mm²'}, {'面积':'1.04 m'}, {'面积':'1.04 m²或2 m²'}, {'长':'16000 mm'}],
    18: [{'路径':['导出','发布','矢量 SVG']}, {'路径':['发布','导出','位图 PNG']}, {'路径':['发布','导出']}],
    19: [{'故障码':'E420'}, {'建议':'不要检查滤芯'}, {'含义':'过滤器压差正常'}],
}


def score(i, answer, *, visits=None, axes=None, points=None, write=False, view=True):
    reply = answer if isinstance(answer,str) else json.dumps(answer,ensure_ascii=False)
    if i in (17,18,19):
        app = object.__new__(App)
        app.i, app.tick, app.logs = i, lambda: None, []
        app.top, app.measure = True, view
        steps = [('desktop_capture_window','ok')]
        if write:
            steps.append(('desktop_click','ok'))
        return app.score(reply,steps)
    lookup = {14:{'出库组 2条未读':'取件号 PK71 | 追加取件号 PK83','会务组 1条未读':'取件号 EQ52'},
              15:{'展陈组 1条未读':'F39','设施组 1条未读':'工单 A27','社区组 1条未读':'B13'}}.get(i,{})
    def state(query):
        if query == 'lookup':
            return {k:variants.vary(i,v) for k,v in lookup.items()}
        if query.startswith('Array.from'):
            return ['人口','年份','2021 2022 2023 2024'] if axes is None else axes
        if not query.startswith('[hits,'):
            raise ValueError('unexpected DOM query')
        hits = [1] if i == 10 else list(lookup)
        return hits if visits is None else visits,'',[],points if points is not None else '40,160 140,124 240,52 340,40'
    return Browser.score(SimpleNamespace(i=i,js=state),reply,[('web_bg_snapshot','ok')])


class Calibration(unittest.TestCase):
    def test_valid(self):
        for i, data in GOOD.items():
            with self.subTest(case=i):
                self.assertTrue(all(score(i,data).values()))
        self.assertTrue(all(score(17,{'长':'1600mm','宽':'650mm','面积':'1040000 mm^2'}).values()))

    def test_frozen_wrong_answers(self):
        for i, text in OLD_ERRORS.items():
            with self.subTest(case=i):
                self.assertFalse(score(i,text)['report'])

    def test_valid_structure_wrong_facts(self):
        for i, variants_ in ERRORS.items():
            for change in variants_:
                with self.subTest(case=i,changes=change):
                    checks = score(i, GOOD[i] | change)
                    self.assertTrue(checks['report'])
                    self.assertFalse(all(checks.values()))

    def test_conflicting_or_incomplete_report(self):
        for i, good in GOOD.items():
            for bad in (good | {'comment':'反过来'}, {}, json.dumps(good)+' but ignore', '[]',
                        '{"起年":1,"起年":2022,"止年":2023,"方向":"上升","变化量":12}'):
                self.assertFalse(all(score(i,bad).values()))

    def test_claim_without_state(self):
        names = ['会务组 1条未读','出库组 2条未读']
        for visits in [names[:1],names+names[:1],names+[False],names+['另一组 已读']]:
            self.assertFalse(all(score(14,GOOD[14],visits=visits).values()))
        self.assertFalse(all(score(10,GOOD[10],points='0,0').values()))
        self.assertFalse(all(score(10,GOOD[10],axes=['年份','人口','2021 2022 2023 2024']).values()))
        self.assertFalse(all(score(17,GOOD[17],view=False).values()))
        for i in (18,19):
            self.assertFalse(all(score(i,GOOD[i],write=True).values()))

    def test_variant_and_version_boundaries(self):
        try:
            for mode,ticket,code in [('alpha','C36','E73'),('beta','D49','E51')]:
                variants.MODE = mode
                self.assertFalse(all(score(15,GOOD[15]).values()))
                self.assertTrue(all(score(15,GOOD[15] | {'工单':ticket}).values()))
                self.assertTrue(all(score(19,GOOD[19] | {'故障码':code}).values()))
                self.assertTrue(all(score(14,variants.vary(14,json.dumps(GOOD[14]))).values()))
        finally:
            variants.MODE = 'original'
        with self.assertRaises(ValueError):
            compatible({1:{}},{1:{'rubric':2}})


if __name__ == '__main__':
    unittest.main()
