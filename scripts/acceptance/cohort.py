"""Compare the same metered tasks and explicitly account for every other slot."""
from pathlib import Path
import json
import sys

from confirmation import load, compare
from summarize import candidate_records, metrics, outcome


def report(baseline, prefix):
    old = load(baseline)
    prefix = Path(prefix)
    rows = {}
    for variant in ('alpha', 'beta'):
        paths = sorted(prefix.parent.glob(f'{prefix.name}-{variant}-*.jsonl'))
        for i, row in candidate_records(paths).items():
            k = f'{variant}-{i}'
            if row['variant'] != variant or k not in old:
                raise ValueError('variant mismatch')
            rows[k] = row
    if len({r['build'] for r in rows.values()}) != 1:
        raise ValueError('require one candidate')
    metered = {k: r for k, r in rows.items() if not r.get('check_model')}
    if len({r["model_ref"] for r in metered.values()}) != 1:
        raise ValueError('require one model route')
    for k, r in metered.items():
        if (set(r['reported_models']) != {r['model_ref'].split('/', 1)[-1]}
                or old[k].get('model_ref', r['model_ref']) != r['model_ref'] or r['cost_usd'] is None):
            raise ValueError('unmatched model or missing usage')
    historical_route_recorded = all('model_ref' in old[k] for k in metered)
    reference = {k: r for k, r in old.items() if k in metered}
    paired = [(v, metered.get(k.replace('alpha-', 'beta-')))
              for k, v in metered.items() if k.startswith('alpha-')]
    matched = [(a, b) for a, b in paired if b and outcome(a) and outcome(b)]
    return dict(baseline_route_recorded=historical_route_recorded, planned=len(old), attempted=len(rows), missing=sorted(old.keys()-rows.keys()),
                check_model=sorted(rows.keys()-metered.keys()),
                charged_microusd=sum(r['charged_microusd'] for r in rows.values()),
                same_task_before=metrics(reference.values()), same_task_after=metrics(metered.values()),
                delta=compare(reference, metered), both_variants=len(matched),
                confirmed_in_both=sum(a['ok'] and b['ok'] for a, b in matched))


if __name__ == '__main__':
    print(json.dumps(report(*sys.argv[1:]), indent=2))
