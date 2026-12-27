"""Compare fixed cohorts. An outcome lost between builds is never a repaired receipt."""
from pathlib import Path
from rubric import compatible
import json
import sys
from stability import pair
from summarize import candidate_records, outcome


def load(prefix):
    prefix = Path(prefix)
    runs = [candidate_records(sorted(prefix.parent.glob(prefix.name + '-' + v + '-*.jsonl')))
            for v in ('alpha', 'beta')]
    pair(*runs)  # reject incomplete, mixed-build, variant and model mismatches
    return {f"{r['variant']}-{i}": r for rows in runs for i, r in rows.items()}



def compare(before, after):
    compatible(before, after)
    if not before or before.keys() != after.keys():
        raise ValueError("need the same tasks in both groups")
    def select(rows, predicate):
        return {i for i, r in rows.items() if predicate(r)}
    old, new = (select(group, outcome) for group in (before, after))
    yes, now = (select(group, lambda r: r['ok']) for group in (before, after))
    common = old & new
    def ordered(keys):
        return [k for k in before if k in keys]
    return dict(common=len(common), confirmed_before=len(common & yes),
                confirmed_after=len(common & now),
                recovered=ordered((common & now) - yes),
                regressed=ordered((common & yes) - now),
                missed_both=ordered(common - yes - now),
                no_longer_achieved=ordered(old - new),
                newly_achieved=ordered(new - old),
                false_success_before=ordered(yes - old),
                false_success_after=ordered(now - new))


if __name__ == '__main__':
    print(json.dumps(compare(load(sys.argv[1]), load(sys.argv[2])), indent=2))
