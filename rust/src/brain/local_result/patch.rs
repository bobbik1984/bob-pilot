//! Last resort for custom-drawn single-line results. No image leaves memory.
//! Require the same new ink in two frames on a previously blank surface.
//! Neither the expected string nor the model chooses the crop.
use super::Scan;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Bounds(usize, usize, usize, usize);

fn caret_bounds(a: &Scan, b: &Scan) -> Option<Bounds> {
    if a.size != b.size {
        return None;
    }
    let (w, h) = (a.size.0 as usize, a.size.1 as usize);
    if w == 0
        || h == 0
        || w.checked_mul(h).and_then(|s| s.checked_mul(3)) != Some(a.rgb.len())
        || a.rgb.len() != b.rgb.len()
    {
        return None;
    }
    let (mut l, mut r, mut t, mut d) = (w, 0, h, 0);
    let mut changed = 0;
    for (i, (x, y)) in a.rgb.chunks_exact(3).zip(b.rgb.chunks_exact(3)).enumerate() {
        if x != y {
            changed += 1;
            l = l.min(i % w);
            r = r.max(i % w + 1);
            t = t.min(i / w);
            d = d.max(i / w + 1);
            // Frames use physical pixels. The same stroke scales with
            // text height on high-DPI displays. Limit both area and aspect.
            if r - l > 8 || d - t > 72 {
                return None;
            }
        }
    }
    let area = Bounds(l, t, r, d);
    if r <= l || d <= t || changed != (r - l) * (d - t) {
        return None;
    }
    if d - t >= 6 * (r - l) {
        return Some(area);
    }
    // Fractional scaling can add one low-contrast column on EACH side.
    // Measure only the core for aspect ratio. The entire rectangle still
    // has to blink as a unit, with one unambiguously blank phase.
    if r - l < 4 || d - t < 6 * (r - l - 2) || blank_at(a, area) == blank_at(b, area) {
        return None;
    }
    let delta = |x: usize, y: usize| {
        let i = (y * w + x) * 3;
        (i..i + 3)
            .map(|k| a.rgb[k].abs_diff(b.rgb[k]))
            .max()
            .unwrap_or(0)
    };
    // Require the same symmetric edge profile at both ends. Do not
    // compare the middle, where the last character may overlap the caret.
    let peak = (l..r).map(|x| delta(x, t)).max()?;
    let edge = delta(l, t);
    let valid = peak >= 96
        && edge > 0
        && edge <= peak / 4
        && edge.abs_diff(delta(r - 1, t)) <= 3
        && (l + 1..r - 1).all(|x| delta(x, t) >= peak - peak / 3)
        && [t + 1, d - 2, d - 1]
            .into_iter()
            .all(|y| (l..r).all(|x| delta(x, t).abs_diff(delta(x, y)) <= 3));
    valid.then_some(area)
}

pub(super) fn first_is_stroke(a: &Scan, b: &Scan) -> bool {
    caret_bounds(a, b).is_some_and(|bounds| !blank_at(a, bounds) && blank_at(b, bounds))
}

pub(super) fn caret_only(a: &Scan, b: &Scan) -> bool {
    caret_bounds(a, b).is_some()
}

// Classify the phase from the two ends of the stroke, not its centre.
// With fractional DPI the middle can overlap a glyph. The end caps must
// agree on a single flat background that extends to a neighbouring pixel.
// This selects a frame; no pixel is removed from either OCR observation.
fn blank_at(scan: &Scan, Bounds(l, t, r, d): Bounds) -> bool {
    let width = scan.size.0 as usize;
    let pixel = |x, y| {
        let i = (y * width + x) * 3;
        &scan.rgb[i..i + 3]
    };
    let background = pixel(l, t);
    let cap = ((d - t) / 8).clamp(1, 3);
    (t..t + cap).chain(d - cap..d).all(|y| {
        (l..r).all(|x| pixel(x, y) == background)
            && ((l > 0 && pixel(l - 1, y) == background)
                || (r < width && pixel(r, y) == background))
    })
}

// Two independent captures are required. Preserve the first clean sample
// across a blink instead of throwing it away when the next frame differs.
// Only two pixel states, separated solely by the same solid caret, are legal.
pub(super) fn field_pair(
    first: Scan,
    mut read: impl FnMut() -> Option<Scan>,
    limit: usize,
) -> Result<(Scan, Scan), &'static str> {
    let mut repeat = None;
    let mut alternate: Option<Scan> = None;
    let mut first_clean = false;
    for _ in 0..limit {
        let scan = read().ok_or("sample_gap")?;
        if scan.size != first.size {
            return Err("size_changed");
        }
        if scan.rgb == first.rgb {
            if alternate.is_some() && first_clean {
                return Ok((first, scan));
            }
            repeat = Some(scan);
        } else if let Some(other) = alternate.as_ref() {
            if scan.rgb != other.rgb {
                return Err("unstable_view");
            }
            if !first_clean {
                return Ok((alternate.take().ok_or("sample_gap")?, scan));
            }
        } else {
            let bounds = caret_bounds(&first, &scan).ok_or("unstable_view")?;
            first_clean = blank_at(&first, bounds);
            if first_clean == blank_at(&scan, bounds) {
                return Err("ambiguous_caret");
            }
            if first_clean && repeat.is_some() {
                return Ok((first, repeat.ok_or("sample_gap")?));
            }
            alternate = Some(scan);
        }
    }
    // No blink was observed (for example a non-blinking text control).
    if alternate.is_none() {
        return Ok((first, repeat.ok_or("sample_gap")?));
    }
    Err("missing_phase_pair")
}

fn regions(old: &Scan, a: &Scan, b: &Scan) -> Vec<Bounds> {
    if old.size != a.size || a.size != b.size {
        return vec![];
    }
    let (w, h) = (old.size.0 as usize, old.size.1 as usize);
    let mut runs: Vec<Bounds> = vec![];
    for y in 0..h {
        let mut left = w;
        let mut right = 0;
        for x in 0..w {
            let i = (y * w + x) * 3;
            if (i..i + 3).any(|j| {
                old.rgb[j].abs_diff(a.rgb[j]) >= 40
                    && old.rgb[j].abs_diff(b.rgb[j]) >= 40
                    && a.rgb[j].abs_diff(b.rgb[j]) <= 5
            }) {
                left = left.min(x);
                right = x + 1;
            }
        }
        if left >= right {
            continue;
        }
        if let Some(r) = runs.last_mut().filter(|r| y <= r.3 + 3) {
            r.0 = r.0.min(left);
            r.2 = r.2.max(right);
            r.3 = y + 1;
        } else {
            if runs.len() >= 12 {
                return vec![];
            }
            runs.push(Bounds(left, y, right, y + 1));
        }
    }
    runs.retain(|&Bounds(x, y, r, d)| {
        if !(6..=72).contains(&(d - y))
            || !(5..=520).contains(&(r - x))
            || x < 1
            || y < 1
            || r >= w
            || d >= h
        {
            return false;
        }
        let base = (y * w + x) * 3;
        (y - 1..=d).all(|row| {
            (x - 1..=r).all(|col| {
                let i = (row * w + col) * 3;
                (0..3).all(|k| {
                    old.rgb[i + k].abs_diff(old.rgb[base + k]) <= 10
                        && a.rgb[i + k].abs_diff(b.rgb[i + k]) <= 5
                })
            })
        })
    });
    if runs.len() > 4 {
        vec![]
    } else {
        runs
    }
}

fn read(scan: &Scan, area: Bounds, scale: usize) -> Option<String> {
    let Bounds(x, y, r, d) = area;
    let stride = scan.size.0 as usize;
    let width = (r - x) * scale + 48;
    let height = (d - y) * scale + 48;
    let mut pixels = Vec::with_capacity(width * height * 3);
    for row in 0..height {
        for col in 0..width {
            let i = if (24..height - 24).contains(&row) && (24..width - 24).contains(&col) {
                ((y + (row - 24) / scale) * stride + x + (col - 24) / scale) * 3
            } else {
                ((y - 1) * stride + x) * 3
            };
            pixels.extend_from_slice(&scan.rgb[i..i + 3]);
        }
    }
    let v = crate::ocr::local_words(width as u32, height as u32, &pixels, true);
    let [word] = v["words"].as_array()?.as_slice() else {
        return None;
    };
    // Reject partial OCR when a neighbouring glyph or prefix was dropped.
    let left = word[1].as_f64()? * width as f64 / 1000.;
    let right = left + word[3].as_f64()? * width as f64 / 1000.;
    let tolerance = (scale * 2) as f64;
    if left > 24. + tolerance || right < width as f64 - 24. - tolerance {
        return None;
    }
    let s = word[0].as_str()?;
    if s.is_empty()
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
    {
        return None;
    }
    Some(s.to_owned())
}

pub(super) fn literals(old: &Scan, a: &Scan, b: &Scan) -> Vec<(String, f64)> {
    let mut hits = vec![];
    for area in regions(old, a, b) {
        // Fixed magnification sequence chosen from the ink height, never
        // from the wanted literal. Do not combine partial OCR across frames.
        let base = (54 / (area.3 - area.1)).clamp(2, 5);
        let Some(s) = [base, base.saturating_sub(1), base + 1]
            .into_iter()
            .find_map(|scale| {
                let left = read(a, area, scale)?;
                (read(b, area, scale)? == left).then_some(left)
            })
        else {
            continue;
        };
        let y = 500. * (area.1 + area.3) as f64 / f64::from(old.size.1);
        let previously_present = old.words().any(|w| w.text.eq_ignore_ascii_case(&s));
        let elsewhere = [a, b].iter().any(|v| {
            v.words().any(|w| {
                w.text.eq_ignore_ascii_case(&s)
                    && ((w.y - y).abs() > 15.
                        || w.x < 1000. * area.0 as f64 / f64::from(old.size.0) - 15.
                        || w.x > 1000. * area.2 as f64 / f64::from(old.size.0) + 15.)
            })
        });
        if !previously_present && !elsewhere {
            hits.push((s, y))
        }
    }
    hits
}

#[test]
fn rc4_patches_reject_motion_and_nonblank_or_resized_sources() {
    let frame = |offset: usize| {
        let mut rgb = vec![255; 80 * 60 * 3];
        if offset > 0 {
            for y in 10..26 {
                for x in offset..offset + 24 {
                    rgb[(y * 80 + x) * 3] = 0;
                }
            }
        }
        Scan {
            size: (80, 60),
            rgb,
            passes: [None, None],
        }
    };
    assert_eq!(
        regions(&frame(0), &frame(12), &frame(12)),
        [Bounds(12, 10, 36, 26)]
    );
    assert!(regions(&frame(0), &frame(12), &frame(14)).is_empty());
    assert!(regions(&frame(15), &frame(12), &frame(12)).is_empty());
    let mut other = frame(0);
    other.size = (80, 59);
    assert!(regions(&other, &frame(12), &frame(12)).is_empty());
}

#[test]
fn rc4_only_a_compact_blink_can_supply_a_second_baseline() {
    let source = |width: usize, height: usize| {
        let mut rgb = vec![255; 100 * 100 * 3];
        for y in 0..height {
            for x in 0..width {
                rgb[(100 * y + x) * 3] = 0;
            }
        }
        Scan {
            size: (100, 100),
            rgb,
            passes: [None, None],
        }
    };
    let empty = source(0, 0);
    assert!(!caret_only(&empty, &empty));
    assert!(caret_only(&empty, &source(1, 16)));
    assert!(caret_only(&empty, &source(3, 20)));
    assert!(caret_only(&empty, &source(4, 32)));
    assert!(caret_only(&empty, &source(6, 40)));
    assert!(!caret_only(&empty, &source(4, 16)));
    assert!(!caret_only(&empty, &source(1, 73)));
    let mut broken = source(1, 16);
    broken.rgb[600] = 255;
    assert!(!caret_only(&empty, &broken));
}

#[test]
fn rc5d_pairs_real_frames_across_blinks_and_rejects_unrelated_changes() {
    let frame = |x: usize, bg: u8| {
        let mut rgb = vec![bg; 70 * 50 * 3];
        if x != 0 {
            for y in 10..40 {
                rgb[(y * 70 + x) * 3..(y * 70 + x + 3) * 3].fill(255 - bg);
            }
        }
        Scan {
            size: (70, 50),
            rgb,
            passes: [None, None],
        }
    };
    let pair = |seq: &[usize], bg| {
        let mut phases = seq.iter();
        let initial = frame(*phases.next().unwrap(), bg);
        field_pair(
            initial,
            || phases.next().map(|&x| frame(x, bg)),
            seq.len() - 1,
        )
    };
    for bg in [0, 255] {
        for seq in [
            &[8, 0, 8, 0][..],
            &[0, 8, 0],
            &[8, 8, 0, 0],
            &[0, 0, 8],
            &[0, 0, 0],
        ] {
            let (a, b) = pair(seq, bg).unwrap();
            assert_eq!(a.rgb, frame(0, bg).rgb);
            assert_eq!(a.rgb, b.rgb);
        }
    }
    assert!(pair(&[8, 8, 0, 8], 255).is_err());
    assert!(pair(&[8, 0, 9, 0], 255).is_err());
    assert!(pair(&[0, 8], 255).is_err());
    assert!(field_pair(frame(8, 255), || None, 5).is_err());
    assert!(field_pair(frame(8, 255), || Some(frame(8, 0)), 3).is_err());
}

#[test]
fn rc5d_scaled_caret_may_cover_ink_but_never_edits_the_captured_glyph() {
    fn frame(stroke: bool, dirty_cap: bool) -> Scan {
        let mut rgb = vec![255; 50 * 50 * 3];
        // A partially covered final glyph, with a subpixel edge.
        rgb[(25 * 50 + 15) * 3] = 125;
        if dirty_cap {
            rgb[(10 * 50 + 15) * 3] = 111;
        }
        if stroke {
            for row in 10..40 {
                for col in 15..20 {
                    let shade = if col == 15 || col == 19 { 205 } else { 44 };
                    let i = (row * 50 + col) * 3;
                    rgb[i..i + 3].fill(shade);
                }
            }
        }
        Scan {
            size: (50, 50),
            rgb,
            passes: [None, None],
        }
    }
    let mut samples = [false, true, false].into_iter();
    let (left, right) = field_pair(
        frame(true, false),
        || Some(frame(samples.next()?, false)),
        3,
    )
    .unwrap();
    assert_eq!(left.rgb, frame(false, false).rgb);
    assert_eq!(left.rgb, right.rgb);
    assert!(field_pair(frame(true, false), || Some(frame(false, true)), 3).is_err());
}

#[test]
fn rc5e_scaled_strokes_require_matched_fringes_full_caps_and_real_frames() {
    fn frame(height: usize, deltas: &[u8], bg: u8) -> Scan {
        let mut rgb = vec![bg; 40 * 40 * 3];
        for row in 3..3 + height {
            for (dx, v) in deltas.iter().enumerate() {
                let i = (row * 40 + dx + 7) * 3;
                rgb[i..i + 3].fill(bg.abs_diff(*v));
            }
        }
        Scan {
            size: (40, 40),
            rgb,
            passes: [None, None],
        }
    }
    for bg in [0, 255] {
        for h in [18, 21, 24, 27, 29] {
            let flat = || frame(h, &[], bg);
            let lit = || frame(h, &[43, 212, 255, 212, 43], bg);
            assert!(first_is_stroke(&lit(), &flat()));
            assert!(!first_is_stroke(&flat(), &lit()));
            let mut seq = [flat(), lit(), flat()].into_iter();
            let (a, b) = field_pair(lit(), || seq.next(), 3).unwrap();
            assert_eq!(a.rgb, flat().rgb);
            assert_eq!(a.rgb, b.rgb);
            for bad in [
                [250; 5],
                [0, 212, 255, 212, 43],
                [43, 212, 255, 212, 102],
                [43, 120, 255, 212, 43],
            ] {
                let mut changed = frame(h, &bad, bg);
                if bad[0] == 0 {
                    // A missing pixel in an otherwise solid rectangle.
                    changed = lit();
                    changed.rgb[(40 * 11 + 9) * 3..(40 * 11 + 10) * 3].fill(bg);
                }
                assert!(!caret_only(&changed, &flat()));
            }
            let mut other = lit();
            other.rgb[((h + 2) * 40 + 7) * 3] = bg.abs_diff(95);
            assert!(!caret_only(&other, &flat()));
            let mut seq = [flat(), other, flat()].into_iter();
            assert!(matches!(
                field_pair(lit(), || seq.next(), 3),
                Err("unstable_view")
            ));
        }
    }
    assert!(!caret_only(
        &frame(17, &[43, 212, 255, 212, 43], 255),
        &frame(17, &[], 255)
    ));
}
