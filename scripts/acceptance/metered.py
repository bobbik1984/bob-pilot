"""Show all first attempts, then separately pair one metered attempt per task.

No changes to source records or the strict stability and outcome checks. Only
a model-call failure with zero reported turns and zero tool events can be probed
again. An application failure or wrong answer can never be replaced.
"""
from pathlib import Path
import json
import sys

import confirmation
import stability
from summarize import candidate_records, outcome, metrics


def no_reply(r):
    return (r.get('check_model') is True and r.get('status') == 'brain_error'
            and r.get('transport_hint') in ('connect','unclassified') and r.get('turns') == 0
            and r.get('reported_models') == [] and r.get('steps') == []
            and r.get('cost_usd') is None and r.get('prompt_tokens') is None
            and r.get('completion_tokens') is None and r.get('ok') is False
            and r.get('model_ms') is None and not r.get('judge_error') and not outcome(r)
            and any(v is False for k,v in r['checks'].items() if k!='web_read'))


def cohort(prefix, variant):
    prefix = Path(prefix)
    group = candidate_records(sorted(prefix.parent.glob(f'{prefix.name}-{variant}-*.jsonl')))
    if set(group) != set(range(1, 21)):
        raise ValueError('first attempt missing')
    if any(r['variant'] != variant or r.get('model_ref') != 'deepseek/deepseek-flash'
           for r in group.values()):
        raise ValueError('unexpected route or group')
    metered = dict(group)
    extra = []
    for path in sorted(prefix.parent.glob(f'{prefix.name}-connect-??-{variant}-*.jsonl')):
        for i, row in candidate_records([path]).items():
            if (not no_reply(metered[i]) or row['build'] != group[i]['build']
                    or row.get('model_ref') != group[i]['model_ref']
                    or row['variant'] != variant or row['scope_kind'] != group[i]['scope_kind']):
                raise ValueError('cannot substitute this attempt')
            metered[i] = row
            extra.append(row)
    return group, metered, extra


def counts(prefix):
    a, ma, ea = cohort(prefix, 'alpha')
    b, mb, eb = cohort(prefix, 'beta')
    first = [*a.values(), *b.values()]
    paired = stability.pair(ma, mb)
    def flat(x, y):
        return {f"{r['variant']}-{r['id']}": r for r in [*x.values(), *y.values()]}
    return flat(a, b), flat(ma, mb), ea + eb, dict(
        first=metrics(first), metered=paired, all_attempts=metrics(first + ea + eb),
        no_reply={key:row['transport_hint'] for key, row in flat(a, b).items() if no_reply(row)})


def compare_web(initial, prefix):
    from summarize import WEB
    prefix = Path(prefix)
    filtered = {k:v for k,v in initial.items() if v['id'] in WEB}
    later = {}
    for variant in ('alpha', 'beta'):
        group = candidate_records(sorted(prefix.parent.glob(f'{prefix.name}-{variant}-*.jsonl')))
        if set(group)!=WEB or any(row.get('check_model') or row['variant']!=variant
                          or row.get('scope_kind')!='web'
                          or row.get('model_ref')!=filtered[f'{variant}-{i}']['model_ref']
                          for i,row in group.items()):
            raise ValueError('incomplete or mismatched web checks')
        later.update({f'{variant}-{i}':row for i,row in group.items()})
    if len({row['build'] for row in later.values()})!=1:
        raise ValueError('mixed web builds')
    return dict(first=metrics(filtered.values()), later=metrics(later.values()),
                comparison=confirmation.compare(filtered,later))


if __name__ == '__main__':
    initial, verified, additional, stats = counts(sys.argv[1])
    ref = confirmation.load(sys.argv[2])
    stats.update(first_comparison=confirmation.compare(ref, initial),
                 metered_comparison=confirmation.compare(ref, verified))
    if len(sys.argv)>3:
        stats["web_only"]=compare_web(initial,sys.argv[3])
    print(json.dumps(stats, indent=2))
