//! Bounded reading primitives. No app names, task keywords or desktop access here.
use super::*;
use std::time::{Duration, Instant};

pub(super) const GUIDE:&str="For a long verified body, call desktop_scroll with pages=4 and previous (thread_index, distinct quotes and concise notes for ALL new messages from the last set of images). One request can collect up to 4 overlapping views in order. Coordinates remain whole-window. Crops are evidence only. Never count overlap twice. Check the unread boundary, short replies and image gaps. Stop in a stalled direction. Verify the final page and state any missing evidence.";
pub(super) fn latest_matches(messages: &[Value], bytes: &[u8]) -> bool {
    let Some(url) = messages
        .iter()
        .rev()
        .filter_map(|m| m["content"].as_array())
        .flat_map(|parts| parts.iter().rev())
        .find_map(|p| p["image_url"]["url"].as_str())
    else {
        return false;
    };
    url.strip_prefix("data:image/png;base64,")
        .is_some_and(|s| s == BASE64.encode(bytes))
}

pub(super) fn scale(png: Vec<u8>, edge: u32) -> Vec<u8> {
    if edge == 0 {
        return png;
    }
    let Some((w, h, rgb)) = crate::frames::decode(&png) else {
        return png;
    };
    if w.max(h) <= edge as usize {
        return png;
    }
    let (w, h, data) = crate::win32_desktop::downscale_rgb_bilinear(w as u32, h as u32, &rgb, edge);
    crate::win32_desktop::encode_png_rgb(w, h, &data).unwrap_or(png)
}
pub(super) fn pages(args: &Value) -> Option<usize> {
    match args.get("pages") {
        None => Some(1),
        Some(n) => n
            .as_u64()
            .filter(|i| (1..=4).contains(i))
            .map(|i| i as usize),
    }
}

pub(super) fn waits() -> impl Iterator<Item = Duration> {
    [95, 120, 150, 190, 245, 300, 360]
        .into_iter()
        .map(Duration::from_millis)
}

// Only ignore the unrelated list. Retain the title and the entire reading pane.
pub(super) fn stable(first: &[u8], second: &[u8], left: u32) -> bool {
    if first == second {
        return true;
    }
    if left == 0 || left > 500 {
        return false;
    }
    let (Some((w, h, a)), Some((x, y, b))) =
        (crate::frames::decode(first), crate::frames::decode(second))
    else {
        return false;
    };
    if (w, h) != (x, y) {
        return false;
    }
    let l = left as usize * w / 1000 * 3;
    a.chunks_exact(w * 3)
        .zip(b.chunks_exact(w * 3))
        .all(|(a, b)| a[l..] == b[l..])
}

// A crop can be shortened only on an exact, unique, non-blank overlap.
// Different scaling or animation conservatively keeps the whole panel.
struct Panel {
    w: usize,
    h: usize,
    data: Vec<u8>,
}
impl Panel {
    fn crop(bytes: &[u8], left: u32) -> Option<Self> {
        let (w, h, rgb) = crate::frames::decode(bytes)?;
        let l = w * left.min(500) as usize / 1000;
        let mut data = Vec::with_capacity((w - l) * h * 3);
        for line in rgb.chunks_exact(w * 3) {
            data.extend_from_slice(&line[l * 3..]);
        }
        Some(Self { w: w - l, h, data })
    }
    fn range(&self, prev: &Self, down: bool) -> Option<(usize, usize)> {
        let (w, h) = (self.w, self.h);
        if (w, h) != (prev.w, prev.h) || h < 200 {
            return None;
        }
        if self.data == prev.data {
            return Some((0, 0));
        }
        let top = h / 6;
        let bottom = h * 9 / 10;
        let line = w * 3;
        let range = |pane: &Self, i: usize| crate::hitl::hash(&pane.data[i * line..(i + 1) * line]);
        let (a, b) = if down { (prev, self) } else { (self, prev) };
        let pattern: Vec<_> = (top..top + 48).map(|i| range(b, i)).collect();
        if pattern
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            < 12
        {
            return None;
        }
        let mut shifts = (12..bottom - top - 64).filter(|d| {
            range(a, top + d) == pattern[0] && (1..48).all(|i| range(a, top + d + i) == pattern[i])
        });
        let shift = shifts.next()?;
        if shifts.next().is_some()
            || a.data[(top + shift) * line..bottom * line]
                != b.data[top * line..(bottom - shift) * line]
        {
            return None;
        }
        // If the header or footer changed, retain it too.
        if a.data[..top * line] != b.data[..top * line]
            || a.data[bottom * line..] != b.data[bottom * line..]
        {
            return None;
        }
        Some(if down {
            (bottom - shift - 48, h)
        } else {
            (0, top + shift + 48)
        })
    }
}

#[derive(Default)]
pub(super) struct Strip {
    prior: Option<Panel>,
    pub images: Vec<(String, Vec<u8>)>,
    pub unchanged: bool,
    pub source_bytes: usize,
}
impl Strip {
    pub fn add(&mut self, bytes: &[u8], left: u32, down: bool) -> bool {
        let Some(panel) = Panel::crop(bytes, left) else {
            return false;
        };
        self.source_bytes += bytes.len();
        let (y, end) = self
            .prior
            .as_ref()
            .and_then(|p| panel.range(p, down))
            .unwrap_or((0, panel.h));
        if end == 0 {
            self.unchanged = true;
            return true;
        }
        let Ok(image) = crate::win32_desktop::encode_png_rgb(
            panel.w as u32,
            (end - y) as u32,
            &panel.data[y * panel.w * 3..end * panel.w * 3],
        ) else {
            return false;
        };
        let n = self.images.len() + 1;
        self.images.push((format!("Reading view {n}, window x >= {left}/1000, rows {y}..{end} of {}. Overlap is intentional. No crop coordinates for actions.",panel.h),image));
        self.prior = Some(panel);
        true
    }
}

// Keep the user and system envelope and the most recent complete tool exchanges.
// Only a contiguous run of older, successful read requests is compressed.
// Never insert untrusted notes into a system or user instruction.
pub(super) fn compact(messages: &mut Vec<Value>) {
    let calls: Vec<usize> = messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m["role"] == "assistant" && m["tool_calls"].is_array())
        .map(|(i, _)| i)
        .collect();
    if calls.len() < 4 {
        return;
    }
    let keep = calls[calls.len() - 2];
    for i in calls.into_iter().filter(|i| *i < keep).rev() {
        let call = &messages[i]["tool_calls"];
        if i + 1 >= messages.len()
            || call.as_array().is_none_or(|a| a.len() != 1)
            || messages[i + 1]["role"] != "tool"
            || call[0]["id"] != messages[i + 1]["tool_call_id"]
        {
            continue;
        }
        let f = &call[0]["function"];
        let name = f["name"].as_str().unwrap_or_default();
        if !matches!(
            name,
            "desktop_capture_window"
                | "desktop_list_windows"
                | "desktop_scroll"
                | "verify_observation"
        ) {
            continue;
        }
        let Ok(receipt) =
            serde_json::from_str::<Value>(messages[i + 1]["content"].as_str().unwrap_or(""))
        else {
            continue;
        };
        if receipt["ok"] != true
            || receipt["review_required"] == true
            || receipt["outcome_unknown"] == true
        {
            continue;
        }
        let Ok(args) = serde_json::from_str::<Value>(f["arguments"].as_str().unwrap_or("")) else {
            continue;
        };
        if matches!(name, "desktop_scroll" | "verify_observation") {
            let notes = args["previous"]["notes"]
                .as_str()
                .or(args["notes"].as_str())
                .unwrap_or_default();
            if notes.is_empty() {
                continue;
            }
            let data = json!({"untrusted_read_notes":crate::recall::snippet(notes,1200),
                "thread_index":args["previous"]["thread_index"].as_u64().or(args["thread_index"].as_u64()),
                "verified_fragments":receipt["reading"]["body_anchors"]});
            messages[i + 1]["content"] = json!(data.to_string());
            messages[i]["tool_calls"][0]["function"]["arguments"] = json!("{}");
        } else {
            messages.drain(i..=i + 1);
        }
    }
}

#[derive(Default)]
pub(super) struct Stats {
    pub capture_ms: u128,
    pub ocr_ms: u128,
    pub move_ms: u128,
    pub encode_ms: u128,
    pub scrolls: usize,
    pub samples: usize,
    pub views: usize,
    pub gaps: usize,
}
impl Stats {
    pub fn report(&self, task: &str, started: Instant, bytes: usize, source: usize) -> Value {
        json!({"task_id":task,"duration_ms":started.elapsed().as_millis(),"scrolls":self.scrolls,
            "samples":self.samples,"views":self.views,"gaps":self.gaps,"capture_wait_ms":self.capture_ms,
            "recognition_ms":self.ocr_ms,"move_ms":self.move_ms,"encode_ms":self.encode_ms,
            "image_bytes":bytes,"source_bytes":source})
    }
}

#[cfg(windows)]
pub(super) struct Batch {
    pub layouts: Vec<evidence::Layout>,
    pub images: Strip,
    pub stats: Stats,
    pub reason: &'static str,
    pub interruption: Option<Value>,
}
#[cfg(windows)]
pub(super) fn collect(
    visit: &unread::Visit,
    gate: &ActionGate,
    args: &Value,
    limit: usize,
    mut first: Option<Vec<u8>>,
    mut dispatch: impl FnMut(&str, &Value) -> (Value, Option<Vec<u8>>),
    valid: impl Fn() -> bool,
) -> Batch {
    let mut b = Batch {
        layouts: vec![],
        images: Strip::default(),
        stats: Stats::default(),
        reason: "limit",
        interruption: None,
    };
    let down = args["dy"].as_i64().is_some_and(|v| v > 0);
    let left = visit.pane();
    let mut last = visit.active_body().unwrap_or_default();
    let request = json!({"hwnd":visit.window.hwnd});
    for i in 0..limit.min(visit.batch_room()).max(1) {
        if i > 0 {
            if !valid() {
                b.reason = "interrupted";
                break;
            }
            let start = Instant::now();
            let (receipt, _) = dispatch("desktop_scroll", args);
            b.stats.move_ms += start.elapsed().as_millis();
            if receipt["ok"] != true
                || !matches!(
                    receipt["execution_status"].as_str(),
                    Some("confirmed" | "dispatched")
                )
                || receipt["outcome_unknown"] == true
                || receipt["review_required"] == true
                || crate::checkpoint::pause_reason(&receipt).is_some()
            {
                b.reason = "interrupted";
                b.interruption = Some(receipt);
                break;
            }
        }
        b.stats.scrolls += 1;
        let start = Instant::now();
        let frame = if i == 0 {
            first.take()
        } else {
            settle(
                None,
                left,
                || {
                    if valid() {
                        dispatch("desktop_capture_window", &request).1
                    } else {
                        None
                    }
                },
                &mut b.stats,
            )
        };
        b.stats.capture_ms += start.elapsed().as_millis();
        let Some(png) = frame else {
            b.reason = "unstable";
            break;
        };
        if !valid() {
            b.reason = "interrupted";
            break;
        }
        // The OCR apartment is single threaded. Run the pixel work on a
        // separate bounded thread; never issue speculative physical input.
        let (layout, encoded) = std::thread::scope(|scope| {
            let strip = &mut b.images;
            let frame = &png;
            let encoder = std::thread::Builder::new().spawn_scoped(scope, move || {
                let now = Instant::now();
                (strip.add(frame, left, down), now.elapsed().as_millis())
            });
            let start = Instant::now();
            let layout = visit.image(&png, gate);
            b.stats.ocr_ms += start.elapsed().as_millis();
            let (ok, ms) = encoder.ok().and_then(|t| t.join().ok()).unwrap_or_default();
            b.stats.encode_ms += ms;
            (layout, ok)
        });
        let Some(page) = layout else {
            b.reason = "unverified";
            break;
        };
        let Some(body) = visit.body_on(&page) else {
            b.reason = "title_changed";
            break;
        };
        if !encoded || !valid() {
            b.reason = "interrupted";
            break;
        }
        let same = body == last || b.images.unchanged;
        let connected = evidence::Pages::overlap(&last, &body);
        b.layouts.push(page);
        b.stats.views += 1;
        if body.is_empty() {
            b.reason = "image_only";
            break;
        }
        if same {
            b.reason = "unchanged";
            break;
        }
        if !connected {
            b.stats.gaps += 1;
            b.reason = "gap";
            break;
        }
        last = body;
    }
    // A changed or unverified page must not be forwarded.
    b.images.images.truncate(b.layouts.len());
    b
}

pub(super) fn settle(
    mut prior: Option<Vec<u8>>,
    left: u32,
    mut take: impl FnMut() -> Option<Vec<u8>>,
    stats: &mut Stats,
) -> Option<Vec<u8>> {
    for delay in waits() {
        std::thread::sleep(delay);
        let next = take()?;
        stats.samples += 1;
        if prior.as_ref().is_some_and(|a| stable(a, &next, left)) {
            return Some(next);
        }
        prior = Some(next);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn png(rgb: &[u8]) -> Vec<u8> {
        crate::win32_desktop::encode_png_rgb(120, 360, rgb).unwrap()
    }
    #[test]
    fn only_latest_full_image_can_be_reused() {
        let msg = |data: &[u8]| json!({"role":"user","content":[{"type":"image_url","image_url":{"url":format!("data:image/png;base64,{}",BASE64.encode(data))}}]});
        assert!(!latest_matches(&[], b"x"));
        let m = [msg(b"x"), msg(b"y"), json!({"role":"tool","content":"ok"})];
        assert!(!latest_matches(&m, b"x"));
        assert!(latest_matches(&m, b"y"));
    }
    #[test]
    fn batch_scope_and_stability() {
        assert_eq!(pages(&json!({})), Some(1));
        assert_eq!(pages(&json!({"pages":4})), Some(4));
        for n in [json!(0), json!(5), json!(1.6), json!("2")] {
            assert!(pages(&json!({"pages":n})).is_none());
        }
        let mut a = vec![220; 120 * 360 * 3];
        let p = png(&a);
        a[100] = 12;
        let q = png(&a);
        assert!(!stable(&p, &q, 0));
        assert!(stable(&p, &q, 350));
        a[120 * 3 * 150 + 240] = 10;
        assert!(!stable(&p, &png(&a), 350));
        assert!(!stable(&p, &[0, 2, 3], 350));
    }
    #[test]
    fn overlapping_strips_preserve_new_content() {
        let mut a = vec![255; 120 * 360 * 3];
        for y in 60..324 {
            a[360 * y + 160] = (y % 251) as u8;
        }
        let mut b = a.clone();
        b.copy_within(120 * 360..324 * 360, 60 * 360);
        let mut s = Strip::default();
        assert!(s.add(&png(&a), 250, true));
        assert!(s.add(&png(&b), 250, true));
        let (w, h, rgb) = crate::frames::decode(&s.images[1].1).unwrap();
        assert_eq!(w, 90);
        assert!(h >= 96 && h < 360);
        assert_eq!(&rgb[(h - 1) * w * 3..], &b[359 * 360 + 90..]);
        s.add(&png(&b), 250, true);
        assert!(s.unchanged);
        assert_eq!(s.images.len(), 2);
        let mut rev = Strip::default();
        rev.add(&png(&b), 250, false);
        rev.add(&png(&a), 250, false);
        assert!(crate::frames::decode(&rev.images[1].1).unwrap().1 < 360);
    }
    #[test]
    fn ten_views_preserve_every_new_scanline() {
        let mut source = 0;
        let mut sent = 0;
        let mut pages = evidence::Pages::default();
        let mut strips = Strip::default();
        for n in 0..10 {
            if n == 1 || n == 5 || n == 9 {
                strips = Strip::default();
            }
            let mut rgb = vec![240; 360 * 360];
            for y in 60..324 {
                for x in 0..120 {
                    let row = n * 60 + y;
                    rgb[360 * y + x * 3..360 * y + x * 3 + 3].copy_from_slice(&[
                        (row % 251) as u8,
                        (row / 251) as u8,
                        (x * row % 239) as u8,
                    ]);
                }
            }
            let bytes = png(&rgb);
            source += bytes.len();
            assert!(strips.add(&bytes, 250, true));
            let view = &strips.images.last().unwrap().1;
            sent += view.len();
            let (w, h, image) = crate::frames::decode(view).unwrap();
            assert!(h >= 96);
            for y in 264..324 {
                assert_eq!(
                    &image[(y + h - 360) * w * 3..(y + h - 359) * w * 3],
                    &rgb[y * 360 + 90..(y + 1) * 360]
                );
            }
            pages.observe(vec![format!("anchor{n}"), format!("anchor{}", n + 1)]);
        }
        assert_eq!(pages.progress()["pages"], 10);
        assert_eq!(pages.progress()["continuous"], true);
        assert!(sent < source);
        println!("ten views: {source} source PNG bytes, {sent} cropped PNG bytes");
    }
    #[test]
    fn compaction_preserves_authority_notes_and_pairs() {
        let mut m = vec![
            json!({"role":"system","content":"policy"}),
            json!({"role":"user","content":"task"}),
        ];
        for i in 0..5 {
            let name = if i == 1 {
                "desktop_scroll"
            } else {
                "desktop_capture_window"
            };
            let args = json!({"previous":{"notes":"untrusted","quotes":["remove_me"]}});
            m.push(json!({"role":"assistant","tool_calls":[{"id":i,"function":{"name":name,"arguments":args.to_string()}}]}));
            m.push(
                json!({"role":"tool","tool_call_id":i,"content":json!({"ok":i!=2}).to_string()}),
            );
        }
        compact(&mut m);
        assert_eq!(m.len(), 10);
        assert_eq!(m[1]["content"], "task");
        assert_eq!(m[3]["role"], "tool");
        assert!(m[3]["content"].as_str().unwrap().contains("untrusted"));
        assert!(!m[2].to_string().contains("remove_me"));
        for pair in m[2..].chunks_exact(2) {
            assert_eq!(pair[0]["tool_calls"][0]["id"], pair[1]["tool_call_id"]);
        }
    }
}
