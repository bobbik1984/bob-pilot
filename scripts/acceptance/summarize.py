"""Read only the redacted acceptance records. No executable or model needed."""
from pathlib import Path
from statistics import median
import json

HERE = Path(__file__).resolve().parent
STEM = HERE.parents[1] / 'docs/evidence/2026-12-25-acceptance'
CASES = json.loads((HERE / 'cases.json').read_text(encoding='utf-8'))
WEB = {i for i, case in enumerate(CASES, start=1) if case[0] == 'web'}


def load_records(suffix=''):
    src = STEM.with_name(STEM.name + suffix + '.jsonl')
    records = [json.loads(line) for line in src.read_text(encoding='utf-8').splitlines()]
    by_id = {row['id']: row for row in records}
    assert len(by_id) == len(records)
    assert set(by_id) == (WEB | {8} if suffix else set(range(1, 21)))
    for row in records:
        assert row['checks'] and row['observed'] == all(row['checks'].values())
        assert row['passed'] == (row['observed'] and row['ok'] and not row.get('check_model'))
    return dict(sorted(by_id.items()))


def outcome(row):
    # The DOM and returned answer measure the task. Capturing a tool name
    # measures instrument coverage separately, never evidence of a successful read.
    predicates = dict(row['checks'])
    if row['id'] in WEB:
        predicates.pop('web_read')
    return bool(predicates) and all(predicates.values()) and not row.get('check_model')


def metrics(rows):
    data = list(rows)
    sums = {key: round(sum(row[key] or 0 for row in data), 6) for key in
            ('sec', 'prompt_tokens', 'completion_tokens', 'cached_tokens',
             'cost_usd', 'model_ms', 'interventions', 'turns')}
    return dict(sums, median_seconds=round(median(row['sec'] for row in data), 3),
                unmetered=sum(row['cost_usd'] is None for row in data),
                attempts=len(data), outcomes=sum(outcome(r) for r in data),
                accepted=sum(outcome(r) and r['ok'] for r in data))


def candidate_records(paths):
    """One build and one attempt per ID, never pick the best of retries."""
    records = {}
    digest = None
    for path in paths:
        for line in Path(path).read_text(encoding="utf-8").splitlines():
            row = json.loads(line)
            key = row["id"]
            if not 1 <= key <= len(CASES) or key in records:
                raise ValueError("unexpected or repeated ID")
            if digest is None:
                digest = row["build"]
            if not digest or digest != row["build"]:
                raise ValueError("mixed candidates")
            if row.get("judge_error"):
                # No verified outcome, including in the denominator.
                row["checks"] = {"judge": False, "web_read": False}
            elif not row["checks"] or row["observed"] != all(row["checks"].values()):
                raise ValueError("inconsistent predicates")
            records[key] = row
    if not records:
        raise ValueError("no attempts")
    from rubric import compatible
    compatible(records)
    return dict(sorted(records.items()))


def report(data):
    print('rubric',sorted({row.get('rubric',1) for row in data.values()}))
    print('needs_review',[i for i,row in data.items() if row.get('needs_review')])
    print(metrics(data.values()))
    print("missing", sorted(set(range(1, len(CASES)+1)) - data.keys()))
    for observed in [True, False]:
        for ok in [True, False]:
            print(f"outcome={observed}, ok={ok}",
                  [i for i, row in data.items() if outcome(row) == observed and row["ok"] == ok])


if __name__ == '__main__':
    import sys
    if len(sys.argv) > 1:
        report(candidate_records(sys.argv[1:]))
        sys.exit(0)
    base = load_records()
    recheck = load_records('-recheck')
    for label, data in [('first', base), ('supplement', recheck)]:
        print(label, metrics(data.values()))
        print('outcomes', [i for i, r in data.items() if outcome(r)])
        print('confirmed by product and checks', [i for i, r in data.items() if outcome(r) and r['ok']])
    print('all attempts', metrics([*base.values(), *recheck.values()]))
