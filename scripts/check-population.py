"""Public KDocs acceptance fixture. No network, account, clipboard or desktop access.

--template prints the TSV for B5:F25. Otherwise read only that public TSV
(or the JSON result containing text) on stdin after a BobPilot readback.
Source: World Bank SP.POP.TOTL, world, annual midyear estimate, 2026-06-30
https://fred.stlouisfed.org/data/SPPOPTOTLWLD
"""
import argparse
from decimal import Decimal, InvalidOperation
import json
import sys

TOTALS = (
    6659536021, 6744049498, 6830080867, 6916168196, 7000860073,
    7086704141, 7176482165, 7265404737, 7353532223, 7441084771,
    7528221579, 7613788655, 7696159728, 7777162476, 7853863139,
    7919567995, 7988550201, 8062923417, 8140897523, 8215424893,
)
HEADER = "年份\t人口(亿人)\t总人口(人)\t净增(万人)\t同比(%)"


def template():
    yield HEADER
    for i, n in enumerate(TOTALS, 6):
        row = [f"{2000+i}年", f"=ROUND(D{i}/100000000,3)", str(n)]
        if i > 6:
            row += [f"=ROUND((D{i}-D{i-1})/10000,2)", f"=ROUND((D{i}/D{i-1}-1)*100,2)"]
        yield "\t".join(row)


def verify(text):
    lines = text.splitlines()
    if len(lines) != 21 or lines[0] != HEADER:
        raise ValueError("header or row count")
    for i, n in enumerate(TOTALS):
        row = lines[i+1].split("\t")
        if len(row) not in ((3, 5) if not i else (5,)) or row[0] != f"{2006+i}年":
            raise ValueError("missing column or wrong year")
        if int(row[2]) != n or abs(Decimal(row[1])-Decimal(n)/10**8) > Decimal(".0005"):
            raise ValueError("population mismatch")
        if i == 0:
            if any(row[3:]):
                raise ValueError("first year must have no comparison")
            continue
        change = Decimal(n - TOTALS[i-1])
        for cell, expected in zip(row[3:], (change/10000, change*100/TOTALS[i-1])):
            if abs(Decimal(cell)-expected) > Decimal(".005"):
                raise ValueError("growth mismatch")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--template", action="store_true")
    parser.add_argument("--threshold", type=int, help="minimum population in people, after full validation")
    args = parser.parse_args()
    if args.template:
        print("\n".join(template()))
    else:
        try:
            data = sys.stdin.read(32769)
            if len(data) > 32768:
                raise ValueError()
            if data.lstrip().startswith("{"):
                receipt = json.loads(data)
                if receipt.get("execution_status") != "confirmed" or receipt.get("truncated"):
                    raise ValueError()
                data = receipt["text"]
            verify(data)
        except (ValueError, KeyError, AttributeError, TypeError, InvalidOperation):
            raise SystemExit("FAIL: expected confirmed population readback B5:F25")
        print("PASS 20 annual estimates and 58 derived values")
        if args.threshold is not None:
            for row in data.splitlines()[1:]:
                if int(row.split("\t")[2]) >= args.threshold:
                    print(row)
