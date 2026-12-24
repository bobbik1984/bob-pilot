//! Window-local pixel evidence for an optional single navigation click.
//! No tokens, global snapshot registry or permission cache.
use super::*;

fn rect(args: &Value) -> Option<[f64; 4]> {
    let a = args.as_array()?;
    if a.len() != 4 {
        return None;
    }
    let r = [
        a[0].as_f64()?,
        a[1].as_f64()?,
        a[2].as_f64()?,
        a[3].as_f64()?,
    ];
    (r.iter().all(|x| (0.0..=1000.0).contains(x)) && r[2] - r[0] >= 10. && r[3] - r[1] >= 10.)
        .then_some(r)
}

pub fn guard(w: &WindowInfo, area: &Value, png: &[u8]) -> Value {
    let fingerprint = crate::hitl::hash((w.hwnd, w.pid, &w.title, w.bbox(), png));
    json!({"crop_norm":area,"pixel_hash":format!("{fingerprint:016x}")})
}
pub fn matches(w: &WindowInfo, gate: &ActionGate, x: f64, y: f64, reference: &Value) -> bool {
    let Some(r) = rect(&reference["crop_norm"]) else {
        return false;
    };
    if x < r[0]
        || x > r[2]
        || y < r[1]
        || y > r[3]
        || w.is_minimized
        || w.is_elevated
        || !get_window_info(Some(w.hwnd)).is_some_and(|v| {
            navigation::identity(w, &v) && v.bbox() == w.bbox() && v.is_foreground && !v.is_elevated
        })
    {
        return false;
    }
    let Ok((meta, png)) = capture_crop(Some(w.hwnd), r, gate, false, None) else {
        return false;
    };
    guard(w, &meta["crop_norm"], &png)["pixel_hash"] == reference["pixel_hash"]
}
pub fn stable_crop(
    w: &WindowInfo,
    r: [f64; 4],
    gate: &ActionGate,
    ks: &KillSwitch,
    ocr: bool,
) -> Result<(Value, Vec<u8>), String> {
    let mut last = None;
    for n in 0..4 {
        if n > 0 {
            std::thread::sleep(std::time::Duration::from_millis(220))
        }
        if ks.is_triggered() || crate::input_guard::INPUT.closing() {
            return Err("cancelled".into());
        }
        let same = || {
            get_window_info(Some(w.hwnd)).is_some_and(|v| {
                navigation::identity(w, &v)
                    && v.bbox() == w.bbox()
                    && !v.is_minimized
                    && !v.is_elevated
            })
        };
        if !same() {
            return Err("target_changed".into());
        }
        let (mut meta, png) = capture_crop(Some(w.hwnd), r, gate, false, None)?;
        if !same() || ks.is_triggered() {
            return Err("target_changed".into());
        }
        if last.as_ref() == Some(&png) {
            if ocr {
                let (width, height, data) = crate::frames::decode(&png).ok_or("invalid_frame")?;
                meta["ocr"] = crate::ocr::recognize(width as u32, height as u32, &data);
            }
            meta["stable_observation"] = json!(true);
            meta["visual_guard"] = guard(w, &meta["crop_norm"], &png);
            return Ok((meta, png));
        }
        last = Some(png);
    }
    Err("observation_unstable".into())
}
#[test]
fn guard_rejects_inverted_or_nonlocal_regions() {
    assert!(rect(&json!([30, 10, 60, 90])).is_some());
    for r in [
        json!([30, 10, 10, 90]),
        json!([-1, 0, 50, 80]),
        json!([0, 0, 2000, 10]),
        json!([1, 2, 3]),
    ] {
        assert!(rect(&r).is_none())
    }
}
