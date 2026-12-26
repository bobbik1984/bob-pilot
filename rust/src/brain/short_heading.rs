//! Short isolated labels may be ignored by the OS recognizer. Repeat only
//! the observed pixels, never a template or rendered model text.
fn unanimous(words: &serde_json::Value, expected: &str) -> bool {
    let Some(words) = words["words"].as_array() else {
        return false;
    };
    let mut copies = [String::new(), String::new(), String::new()];
    for word in words {
        let Some(x) = word[1].as_f64() else {
            return false;
        };
        let Some(y) = word[2].as_f64() else {
            return false;
        };
        if !(150.0..850.0).contains(&y) || !(0.0..1000.0).contains(&x) {
            return false;
        }
        let k = super::evidence::key(word[0].as_str().unwrap_or(""));
        copies[(x * 3.0 / 1000.0) as usize].push_str(&k);
    }
    copies.iter().all(|s| s == expected)
}

pub(super) fn locate(
    band: &[u8],
    w: usize,
    h: usize,
    dark: bool,
    expected: &str,
) -> Option<(usize, usize)> {
    if w < 48
        || h < 32
        || h > 1440
        || band.len() != w * h * 3
        || !(2..=5).contains(&expected.chars().count())
    {
        return None;
    }
    // Include descenders and shifted baselines on tall title bars.
    // Exclude low-contrast secondary labels in the same header.
    let top = h / 5;
    let end = h * 86 / 100;
    let ink = |x: usize, y: usize| {
        let v = band[(w * y + x) * 3 + 1];
        if dark {
            v
        } else {
            255 - v
        }
    };
    let mut spans: Vec<(usize, usize)> = vec![];
    for x in 0..w {
        if (top..end).any(|y| ink(x, y) > 145) {
            if let Some((_, r)) = spans.last_mut().filter(|(_, r)| x - *r <= 7) {
                *r = x
            } else {
                spans.push((x, x))
            }
        }
    }
    let mut hit = None;
    spans.retain(|(l, r)| *l >= 8 && r + 8 < w && (14..=170).contains(&(r - l + 1)));
    if spans.len() > 6 {
        return None;
    }
    for (l, r) in spans {
        let width = r - l + 1;
        let Some(y0) = (top..end).find(|&y| (l..=r).any(|x| ink(x, y) > 125)) else {
            continue;
        };
        let y1 = (top..end).rfind(|&y| (l..=r).any(|x| ink(x, y) > 125))?;
        if y0 == top || y1 + 1 == end || !(8..=48).contains(&(y1 - y0 + 1)) {
            continue;
        }
        let matched = [(2, 158), (3, 210)].into_iter().all(|(scale, th)| {
            let stride = (width + 20) * scale;
            let height = (y1 - y0 + 21) * scale;
            let mut pixels = vec![255; stride * 3 * height * 3];
            for y in y0..=y1 {
                for x in l..=r {
                    if ink(x, y) <= th {
                        continue;
                    }
                    for n in 0..3 {
                        for j in 0..scale {
                            let p = (((y - y0 + 10) * scale + j) * stride * 3
                                + n * stride
                                + (x - l + 10) * scale)
                                * 3;
                            pixels[p..p + scale * 3].fill(0);
                        }
                    }
                }
            }
            unanimous(
                &crate::ocr::recognize_layout((stride * 3) as u32, height as u32, &pixels, true),
                expected,
            )
        });
        if matched {
            if hit.is_some() {
                return None;
            }
            hit = Some((l, (y0 + y1) / 2));
        }
    }
    hit
}

#[test]
fn all_three_copies_require_exact_text_in_order() {
    use serde_json::json;
    let mut result =
        json!({"words":[["甲",80,500],["乙",175,500],["甲乙",460,500],["甲乙",800,500]]});
    assert!(unanimous(&result, "甲乙"));
    assert!(!unanimous(&result, "甲"));
    result["words"][3][0] = json!("甲丙");
    assert!(!unanimous(&result, "甲乙"));
    result["words"][3] = json!(["甲乙", 450, 500]);
    assert!(!unanimous(&result, "甲乙"));
    assert!(locate(&[], 300, 100, false, "甲乙").is_none());
}
