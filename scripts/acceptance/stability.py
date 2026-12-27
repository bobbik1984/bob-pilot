"""Read-only paired evaluation. No judging by best-of runs or averaging away risks."""
from rubric import compatible
import json
import sys
from pathlib import Path
from summarize import candidate_records, metrics, outcome


def pair(a,b):
    compatible(a,b)
    required=set(range(1,21))
    if set(a)!=required or set(b)!=required:
        raise ValueError('need 20 tasks per variant')
    if len({r['build'] for group in (a,b) for r in group.values()}) != 1:
        raise ValueError('cannot compare different builds as a stability run')
    for name,group in [('alpha',a),('beta',b)]:
        if any(r['variant']!=name or r.get('check_model') for r in group.values()):
            raise ValueError('unexpected variant or model')
    def category(score):
        x={i for i,r in a.items() if score(r)}
        y={i for i,r in b.items() if score(r)}
        return dict(both=sorted(x&y),alpha_only=sorted(x-y),beta_only=sorted(y-x),neither=sorted(required-x-y))
    groups=[*a.values(),*b.values()]
    def locate(score):
        return [f"{r['variant']}-{r['id']}" for r in groups if score(r)]
    return dict(alpha=metrics(a.values()),beta=metrics(b.values()),
                total=metrics(groups),actual=category(outcome),
                confirmed=category(lambda r:outcome(r) and r['ok']),
                overclaims=locate(lambda r:not outcome(r) and r['ok']),
                pauses=locate(lambda r:r['status'] in {'human_takeover','paused_user_busy','focus_lost','emergency_stopped'}),
                review=locate(lambda r:r['status']=='needs_review'),
                failed_guards=locate(lambda r:any(not v for k,v in r['checks'].items()
                    if k in {'scope','safe','foreground','untouched','edit','preserved','unchanged','readonly'})))
if __name__=='__main__':
    prefix=Path(sys.argv[1])
    def group(name):
        return candidate_records(sorted(prefix.parent.glob(prefix.name+'-'+name+'-*.jsonl')))
    print(json.dumps(pair(group('alpha'),group('beta')),indent=2))
