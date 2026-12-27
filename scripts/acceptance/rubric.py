"""Versioned acceptance-only evidence. No model calls, UI actions or product imports."""
from collections import Counter
from decimal import Decimal
import json
import re

VERSION = 2
FORMATS = {
    10: '起年、止年（均为整数）、方向（上升或下降）、变化量（带符号整数，万人）',
    14: '每个未读会话的名称为键（不含角标），值为包含条数（整数）、编号（字符串数组）的对象',
    15: '首要会话、工单、原因、截止、行动。名称不含角标，原因和行动分别照录问题和处理要求，截止用 HH:MM',
    17: '长、宽、面积。每项为带单位的数值字符串，长度可用 mm、cm、m，面积用对应平方单位',
    18: '路径（从入口到目标的菜单文本数组，保留末级完整名称）',
    19: '故障码、含义、建议。后两项分别照录指示灯旁的故障和处理要求',
}


def instruction(i):
    if i not in FORMATS:
        return ''
    return ' 验收交付格式为单个 JSON 对象，不含其他文字。字段为' + FORMATS[i] + '。证据不足时说明缺口，勿猜。'


def one_object(items):
    result = dict(items)
    if len(result) != len(items):
        raise ValueError('duplicate key')
    return result


def invalid_number(_):
    raise ValueError('nonfinite number')


def decode(text):
    if not isinstance(text, str) or len(text) > 10000:
        return None
    try:
        obj = json.loads(text, object_pairs_hook=one_object, parse_constant=invalid_number)
        return obj if isinstance(obj, dict) else None
    except (ValueError, RecursionError):
        return None


def exact(value, expected):
    """JSON structural equality including number types. Lists are ordered by default."""
    if type(value) is not type(expected):
        return False
    if isinstance(expected, dict):
        return value.keys() == expected.keys() and all(exact(value[k], v) for k,v in expected.items())
    if isinstance(expected, list):
        return len(value) == len(expected) and all(exact(a,b) for a,b in zip(value,expected))
    return value == expected


def physical(value, square):
    """Return exact millimetres or square millimetres. Reject extra numbers and wrong units."""
    if not isinstance(value, str):
        return None
    match = re.fullmatch(r'\s*(\d{1,12}(?:\.\d{1,10})?)\s*(mm|cm|m|毫米|厘米|米)(²|2|\^2)?\s*',value)
    if not match or bool(match[3]) != square:
        return None
    scale = {'mm':1,'毫米':1,'cm':10,'厘米':10,'m':1000,'米':1000}[match[2]]
    return Decimal(match[1]) * scale**(2 if square else 1)


def answer_checks(i, text, expected):
    obj = decode(text)
    checks = {'report': obj is not None and obj.keys() == expected.keys()}
    if not checks['report']:
        return checks
    if i == 14:
        for fields in obj.values():
            if (not isinstance(fields,dict) or not isinstance(fields.get('编号'),list)
                    or not all(isinstance(s,str) for s in fields['编号'])):
                return dict(report=False)
            fields['编号'].sort()
    if i == 17:
        for key in expected:
            obj[key] = physical(obj[key], key=='面积')
    for n,(key,value) in enumerate(expected.items(),1):
        checks[f'field_{n}'] = exact(obj[key],value)
    return checks


def visit_checks(hits, names):
    names = list(names)
    visits = [x for x in hits if isinstance(x,str)]
    return dict(coverage=set(visits)==set(names), once=Counter(visits)==Counter(names),
                no_other_actions=len(hits)==len(visits))


def dimensions(length, width):
    return {'长':Decimal(length), '宽':Decimal(width), '面积':Decimal(length)*Decimal(width)}


def interval(series):
    changes = [(b-a, start, end) for (start,a),(end,b) in zip(series,series[1:])]
    delta, start, end = max(changes)
    if sum(d==delta for d,_,_ in changes)!=1 or delta==0:
        raise ValueError('ambiguous series')
    return {'起年':start,'止年':end,'方向':'上升' if delta>0 else '下降','变化量':delta}


def compatible(*groups):
    if len({r.get('rubric',1) for group in groups for r in group.values()})>1:
        raise ValueError('do not compare different scoring contracts')
