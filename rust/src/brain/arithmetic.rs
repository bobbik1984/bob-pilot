//! Cross-check already displayed integers, never select a business interpretation.
use serde_json::{json, Value};

pub(super) fn verify(r: &Value) -> Option<Value> {
    if r["channel"] != "excel_native"
        || r["ok"] != true
        || r["readback_verified"] != true
        || r["truncated"] != false
        || r["value_redacted"] == true
        || r["outcome_unknown"] == true
    {
        return None;
    }
    let rows: Vec<_> = r["text"]
        .as_str()?
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .collect();
    let width = rows.first()?.len();
    if !(2..=12).contains(&width)
        || !(3..=64).contains(&rows.len())
        || rows.iter().any(|v| v.len() != width)
    {
        return None;
    }
    let mut checks = vec![];
    for col in 0..width {
        // No locale guesses, rounding, blank-to-zero or silent row dropping.
        let start = usize::from(
            rows[0][col].chars().any(char::is_alphabetic)
                && !rows[0][col].chars().any(char::is_numeric),
        );
        let Some(numbers) = rows[start..]
            .iter()
            .map(|row| {
                let n = row[col].parse::<i64>().ok()?;
                (n.to_string() == row[col]).then_some(n)
            })
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let summarize = |key: Option<usize>, indices: &[usize]| -> Option<Value> {
            let sum = indices
                .iter()
                .try_fold(0_i64, |s, &i| s.checked_add(numbers[i]))?;
            let max = indices.iter().map(|&i| numbers[i]).max()?;
            let positions = |only_max: bool| {
                indices
                    .iter()
                    .filter(|&&i| !only_max || numbers[i] == max)
                    .map(|&i| start + 1 + i)
                    .collect::<Vec<_>>()
            };
            Some(
                json!({"column":col+1,"group_column":key.map(|k|k+1),"rows":positions(false),
                "integer_sum":sum,"max":max,"max_rows":positions(true)}),
            )
        };
        let all = (0..numbers.len()).collect::<Vec<_>>();
        checks.push(summarize(None, &all)?);
        for key in 0..width {
            if key == col {
                continue;
            }
            let mut groups = std::collections::BTreeMap::new();
            for &i in &all {
                let label = rows[start + i][key];
                if label.trim().is_empty() || label.contains(['*', '…', '[', ']']) {
                    groups.clear();
                    break;
                }
                groups.entry(label).or_insert_with(Vec::new).push(i);
            }
            if groups.len() < 2 || groups.len() > 6 || groups.len() == numbers.len() {
                continue;
            }
            for indices in groups.values() {
                checks.push(summarize(Some(key), indices)?);
            }
        }
        if checks.len() > 12 {
            return None;
        }
    }
    (!checks.is_empty()).then(||json!({"scope":"Displayed integers only. 1-based rows and columns relative to this range. Verify selected rows and any omitted heading against the task.", "candidates":checks}))
}

#[test]
fn rc2_integer_crosscheck_does_not_select_the_goal() {
    let mut r = json!({"ok":true,"channel":"excel_native","readback_verified":true,"truncated":false,
        "text":"group\tn\nAlpha\t-4\nBeta\t12\nAlpha\t8\nAlpha\t8"});
    let v = verify(&r).unwrap();
    assert_eq!(v["candidates"][0]["integer_sum"], 24);
    assert_eq!(v["candidates"][1]["integer_sum"], 12);
    assert_eq!(v["candidates"][1]["max_rows"], json!([4, 5]));
    assert!(!v.to_string().contains("Alpha"));
    r["truncated"] = true.into();
    assert!(verify(&r).is_none());
    r["truncated"] = false.into();
    for text in [
        "id\tn\na\t1.2\nb\t3",
        "id\tn\na\t1\nb\t",
        "id\tn\na\t9223372036854775807\nb\t1",
    ] {
        r["text"] = text.into();
        assert!(verify(&r).is_none())
    }
}
