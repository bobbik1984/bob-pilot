//! Bound, local postconditions. Nothing here sends input or grants permission.
mod patch;
use super::unread;
use crate::{
    observation,
    safety::ActionGate,
    win32_desktop::{self as desk, navigation, WindowInfo},
};
use serde_json::{json, Value};
use std::collections::HashSet;

fn token(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase()
}
fn codes(s: &str) -> impl Iterator<Item = u64> + '_ {
    s.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
        .map(|s| s.trim_matches('.'))
        .filter(|s| (3..=48).contains(&s.len()) && s.bytes().any(|b| b.is_ascii_digit()))
        .map(|s| crate::hitl::hash(s.to_ascii_uppercase()))
}
pub(super) struct Proof {
    kind: &'static str,
    pub window: u64,
    words: HashSet<u64>,
    pub before_tick: Option<u64>,
    pub field_y: Option<f64>,
    pub child: Option<u64>,
}
impl Proof {
    pub fn cited(&self, answer: &str) -> bool {
        self.words.is_empty() || codes(answer).any(|c| self.words.contains(&c))
    }
    pub fn receipt(&self, v: &mut Value) {
        v["local_readback"] = json!({"verified":true,"scope":"local_view_only","kind":self.kind,
            "window_ref":format!("w{:016x}",self.window),"cite_new_identifier":!self.words.is_empty()});
        v["next_action"]=json!("Verified this local effect only. Include the exact visible new result identifier or measurements in your answer. Do not infer persistence, submission or full coverage. Continue with remaining authorized work. Never repeat a dispatched action.");
    }
}
struct Word {
    text: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
impl Word {
    fn aligned(&self, b: &Self) -> bool {
        (self.x - b.x).abs() < 5.
            && (self.y - b.y).abs() < 5.
            && (self.w - b.w).abs() < 8.
            && (self.h - b.h).abs() < 8.
    }
}
// Both recognizers see the whole frame. Never pool hits from different
// recognizers or use a crop to argue that a value used to be absent.
type Passes = [Option<Vec<Word>>; 2];
struct Scan {
    size: (u32, u32),
    rgb: Vec<u8>,
    passes: Passes,
}
impl Scan {
    fn take(w: &WindowInfo, gate: &ActionGate) -> Option<Self> {
        let (l, t, r, b) = w.bbox();
        let (width, height, rgb, _) = desk::frame::read(w, gate, (l, t, r - l, b - t)).ok()?;
        let (width, height, rgb) = desk::downscale_rgb_bilinear(width, height, &rgb, 1920);
        Some(Self {
            size: (width, height),
            rgb,
            passes: [None, None],
        })
    }
    fn recognize(self) -> Option<Self> {
        self.at_scale(false)
    }
    fn at_scale(mut self, alternate: bool) -> Option<Self> {
        let edge = self.size.0.max(self.size.1);
        let scales = match (alternate, edge) {
            (true, ..=960) => [3, 2],
            (false, ..=960) => [2, 3],
            (false, ..=1350) => [2, 2],
            _ => [1, 1],
        };
        self.passes = self.scan(scales)?;
        Some(self)
    }
    fn scan(&self, scales: [usize; 2]) -> Option<Passes> {
        let (width, height) = self.size;
        let rgb = &self.rgb;
        let mut passes = [None, None];
        for (mode, pass) in passes.iter_mut().enumerate() {
            let scale = scales[mode];
            let enlarged;
            let pixels = if scale > 1 {
                enlarged = rgb
                    .chunks_exact(width as usize * 3)
                    .flat_map(|row| {
                        let mut line = Vec::with_capacity(row.len() * scale);
                        for p in row.chunks_exact(3) {
                            for _ in 0..scale {
                                line.extend_from_slice(p);
                            }
                        }
                        line.repeat(scale)
                    })
                    .collect::<Vec<u8>>();
                &enlarged
            } else {
                rgb
            };
            let scan = crate::ocr::local_words(
                width * scale as u32,
                height * scale as u32,
                pixels,
                mode == 1,
            );
            let Some(list) = scan["words"].as_array() else {
                continue;
            };
            if list.len() >= 5000 {
                return None;
            }
            if list.is_empty() {
                continue;
            }
            let mut items = Vec::with_capacity(list.len());
            for item in list {
                items.push(Word {
                    text: item[0].as_str()?.to_owned(),
                    x: item[1].as_f64()?,
                    y: item[2].as_f64()?,
                    w: item[3].as_f64()?,
                    h: item[4].as_f64()?,
                });
            }
            *pass = Some(items);
        }
        passes.iter().any(Option::is_some).then_some(passes)
    }
    fn words(&self) -> impl Iterator<Item = &Word> {
        self.passes.iter().flatten().flatten()
    }
    fn pixel_change(&self, now: &Self, word: &Word) -> bool {
        if self.size != now.size {
            return false;
        }
        let (w, h) = self.size;
        let x = (word.x * f64::from(w) / 1000.) as u32;
        let right = (((word.x + word.w) * f64::from(w) / 1000.).ceil() as u32).min(w);
        let top = ((word.y - word.h / 2.) * f64::from(h) / 1000.) as u32;
        let bottom = (((word.y + word.h / 2.) * f64::from(h) / 1000.).ceil() as u32).min(h);
        let mut diff = 0;
        for y in top..bottom {
            for col in x..right {
                let i = ((y * w + col) * 3) as usize;
                if (i..i + 3).any(|k| self.rgb[k].abs_diff(now.rgb[k]) >= 32) {
                    diff += 1;
                    if diff >= 4 {
                        return true;
                    }
                }
            }
        }
        false
    }
    fn label(line: &[Word], key: &str) -> Option<std::ops::Range<usize>> {
        let mut found = None;
        for (i, start) in line.iter().enumerate() {
            let mut literal = String::new();
            for (j, w) in line[i..].iter().take(24).enumerate() {
                if j > 0 {
                    let prev = &line[i + j - 1];
                    if w.x < prev.x
                        || w.x - prev.x - prev.w > (prev.w.max(w.w) * 0.8).clamp(8., 32.)
                    {
                        break;
                    }
                }
                if (start.y - w.y).abs() > 8. {
                    break;
                }
                literal.push_str(&token(&w.text));
                if !key.starts_with(&literal) {
                    break;
                }
                if literal == key {
                    if found.replace(i..i + j + 1).is_some() {
                        return None;
                    }
                    break;
                }
            }
        }
        found
    }
    fn has_label(&self, key: &str) -> bool {
        self.passes.iter().flatten().any(|p| {
            p.iter()
                .map(|w| token(&w.text))
                .collect::<String>()
                .contains(key)
        })
    }
    fn new_label(&self, a: &Self, b: &Self, key: &str) -> bool {
        if self.has_label(key) {
            return false;
        }
        (0..2).any(|i| {
            let (Some(_), Some(left), Some(right)) = (&self.passes[i], &a.passes[i], &b.passes[i])
            else {
                return false;
            };
            let (Some(x), Some(y)) = (Self::label(left, key), Self::label(right, key)) else {
                return false;
            };
            // An unchanged prefix is not evidence. Match the whole label, with
            // independent pixel deltas at the same changed word on both frames.
            let (lhs, rhs) = (&left[x], &right[y]);
            lhs.len() == rhs.len()
                && lhs
                    .iter()
                    .zip(rhs)
                    .all(|(l, r)| l.aligned(r) && l.text == r.text)
                && lhs
                    .iter()
                    .zip(rhs)
                    .any(|(l, r)| self.pixel_change(a, l) && self.pixel_change(b, r))
        })
    }
    fn unique(&self, key: &str, i: usize) -> Option<&Word> {
        let mut hits = self.passes[i].as_ref()?.iter().filter(|w| w.text == key);
        let word = hits.next()?;
        if hits.next().is_some()
            || self
                .words()
                .any(|w| w.text.eq_ignore_ascii_case(key) && !word.aligned(w))
        {
            return None;
        }
        Some(word)
    }
    fn field_result(&self, other: Option<&Scan>, a: &Self, b: &Self, key: &str) -> Option<f64> {
        if key.is_empty()
            || std::iter::once(self)
                .chain(other)
                .any(|s| s.words().any(|w| w.text.eq_ignore_ascii_case(key)))
        {
            return None;
        }
        // Case disagreement is never settled by choosing whichever reader
        // matches the requested spelling. Require a separate consensus.
        if a.words()
            .chain(b.words())
            .any(|w| w.text != key && w.text.eq_ignore_ascii_case(key))
        {
            return self.uniform_field(a, b, key);
        }
        self.changed(a, b, key)
            .or_else(|| {
                std::iter::once(self).chain(other).find_map(|source| {
                    let matches = patch::literals(source, a, b);
                    let [(literal, y)] = matches.as_slice() else {
                        return None;
                    };
                    (literal == key).then_some(*y)
                })
            })
            .or_else(|| self.original_field(a, b, key))
            .or_else(|| self.uniform_field(a, b, key))
    }
    // Re-read whole frames at the original resolution. A cross-scale
    // bounding box disagreement is not a hit. Require the same strict check
    // on the independent pass and veto any other occurrence on any pass.
    fn original_field(&self, a: &Self, b: &Self, key: &str) -> Option<f64> {
        if key.is_empty()
            || self.size.0.max(self.size.1) > 1350
            || self.size != a.size
            || a.size != b.size
            || self.words().any(|w| w.text.eq_ignore_ascii_case(key))
        {
            return None;
        }
        let old = self.scan([1, 1])?;
        let left = a.scan([1, 1])?;
        let right = b.scan([1, 1])?;
        self.checked_pass(a, b, key, [&old, &left, &right], None)
    }

    // The primary readers can disagree on geometry at different scales.
    // One fixed scale, both readers and both captures must now agree. At
    // least one primary reader must independently support the exact spelling.
    fn uniform_field(&self, a: &Self, b: &Self, key: &str) -> Option<f64> {
        if self.size.0.max(self.size.1) > 960
            || self.size != a.size
            || a.size != b.size
            || !(0..2).any(|i| {
                a.passes[i].iter().flatten().any(|w| w.text == key)
                    && b.passes[i].iter().flatten().any(|w| w.text == key)
            })
        {
            return None;
        }
        let raw = self.scan([1, 1])?;
        if raw
            .iter()
            .flatten()
            .flatten()
            .any(|w| w.text.eq_ignore_ascii_case(key))
        {
            return None;
        }
        let prior = self.scan([2, 2])?;
        let l = a.scan([2, 2])?;
        let r = b.scan([2, 2])?;
        let left = a.scan([1, 1])?;
        let right = b.scan([1, 1])?;
        self.checked_pass(a, b, key, [&prior, &l, &r], Some([&left, &right]))
    }

    fn checked_pass(
        &self,
        a: &Self,
        b: &Self,
        key: &str,
        [old, left, right]: [&Passes; 3],
        veto: Option<[&Passes; 2]>,
    ) -> Option<f64> {
        if old
            .iter()
            .flatten()
            .flatten()
            .any(|w| w.text.eq_ignore_ascii_case(key))
        {
            return None;
        }
        let same_place = |w: &Word, loc: &Word| {
            let x = (w.x + w.w).min(loc.x + loc.w) - w.x.max(loc.x);
            let y =
                (w.y + w.h / 2.).min(loc.y + loc.h / 2.) - (w.y - w.h / 2.).max(loc.y - loc.h / 2.);
            x > 0. && y > 0. && x * y >= (w.w * w.h).min(loc.w * loc.h) * 0.5
        };
        let read = |i: usize| {
            old[i].as_ref()?;
            let hit = |passes: &Passes| -> Option<usize> {
                let mut iter = passes[i]
                    .as_ref()?
                    .iter()
                    .enumerate()
                    .filter(|(_, w)| w.text.eq_ignore_ascii_case(key));
                let (j, w) = iter.next()?;
                (w.text == key
                    && iter.next().is_none()
                    && passes
                        .iter()
                        .flatten()
                        .flatten()
                        .all(|v| !v.text.eq_ignore_ascii_case(key) || v.aligned(w)))
                .then_some(j)
            };
            let x = &left[i].as_ref()?[hit(left)?];
            let y = &right[i].as_ref()?[hit(right)?];
            if !x.aligned(y) || !self.pixel_change(a, x) || !self.pixel_change(b, y) {
                return None;
            }
            for (n, (image, loc)) in [(a, x), (b, y)].into_iter().enumerate() {
                // A split raw reading without supporting primary evidence
                // cannot select a spelling. The fixed-scale path below
                // instead requires both readers to return that spelling.
                if veto.is_none()
                    && !image.words().any(|w| w.text == key)
                    && image
                        .words()
                        .chain([left, right][n].iter().flatten().flatten())
                        .any(|w| w.text != key && w.text.eq_ignore_ascii_case(key))
                {
                    return None;
                }
                let vetoes = std::iter::once(&image.passes).chain(veto.map(|pair| pair[n]));
                for words in vetoes.flatten().flatten() {
                    let mut prior = words.iter().filter(|w| w.text.eq_ignore_ascii_case(key));
                    if prior.next().is_some_and(|w| !same_place(w, loc)) || prior.next().is_some() {
                        return None;
                    }
                }
            }
            Some(x.y)
        };
        if veto.is_some() {
            let y = read(0)?;
            read(1)?;
            Some(y)
        } else {
            read(0).or_else(|| read(1))
        }
    }
    fn changed(&self, a: &Self, b: &Self, key: &str) -> Option<f64> {
        if key.is_empty() || self.words().any(|w| w.text.eq_ignore_ascii_case(key)) {
            return None;
        }
        (0..2).find_map(|i| {
            self.passes[i].as_ref()?;
            let left = a.unique(key, i)?;
            let right = b.unique(key, i)?;
            (left.aligned(right) && self.pixel_change(a, left) && self.pixel_change(b, right))
                .then_some(left.y)
        })
    }
}
// A stable, unique UIA text control plus actual changed pixels at its bounds.
// Control names do not leave this comparison, and buttons are not results.
fn label_box(w: &WindowInfo, gate: &ActionGate, key: &str) -> Option<Vec<(i32, i32, i32, i32)>> {
    let nodes = crate::uia_html::guide_nodes(w.hwnd, w.pid, gate)?;
    if nodes.len() >= crate::uia_html::MAX_DESCENDANTS_FETCH || nodes.iter().any(|n| n.is_password)
    {
        return None;
    }
    Some(
        nodes
            .into_iter()
            .filter(|n| n.control_type_id == 50020 && !n.is_offscreen && token(&n.name) == key)
            .map(|n| n.rect)
            .collect(),
    )
}

pub(crate) struct Before {
    w: WindowInfo,
    pin: u64,
    before_tick: Option<u64>,
    started: u64,
    old: Option<Scan>,
    prior_phase: Option<Scan>,
    new_label: Option<String>,
}
fn live(w: &WindowInfo, pin: u64, gate: &ActionGate) -> bool {
    observation::surface(None) == Some(pin) && unread::current(w, gate)
}
fn filetime_now() -> u64 {
    (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        / 100) as u64
        + 116444736000000000
}
fn parent(pid: u32) -> Option<u32> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        System::Diagnostics::ToolHelp::*,
    };
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut p: PROCESSENTRY32W = std::mem::zeroed();
        p.dwSize = std::mem::size_of_val(&p) as u32;
        let mut ok = Process32FirstW(snap, &mut p);
        let mut result = None;
        while ok != 0 {
            if p.th32ProcessID == pid {
                result = Some(p.th32ParentProcessID);
                break;
            }
            ok = Process32NextW(snap, &mut p);
        }
        CloseHandle(snap);
        result
    }
}
fn child_matches(
    expected: &str,
    title: &str,
    created: u64,
    start: u64,
    owner: Option<u32>,
    pid: u32,
) -> bool {
    expected.trim().chars().count() >= 3
        && title.contains(expected.trim())
        && created >= start
        && owner == Some(pid)
}
impl Before {
    pub fn begin(
        name: &str,
        args: &Value,
        w: Option<&WindowInfo>,
        gate: &ActionGate,
    ) -> Option<Self> {
        let w = w?;
        let pin = observation::pin(w.hwnd as i64)?;
        if !live(w, pin, gate)
            || !w.is_foreground
            || args["cooperative"] == true
            || args["press_enter"] == true
        {
            return None;
        }
        let before_tick = desk::input_tick().map(u64::from);
        let mut old = match (name, args["local_effect"].as_str()) {
            ("desktop_click", Some("launch" | "field")) => None,
            ("desktop_click", Some("open_view")) | ("desktop_type", _) => Scan::take(w, gate),
            _ => return None,
        };
        // Use a real second pre-edit frame to handle an insertion caret.
        // Never erase or synthesize pixels, or accept an unrelated change.
        let mut prior_phase = if name == "desktop_type" && old.is_some() && before_tick.is_some() {
            // Blink intervals differ between applications. Only extend a static
            // observation, never wait through an unrelated visual change.
            let baseline = old.as_ref()?;
            let mut other = None;
            for delay in [280, 140, 135, 110, 110] {
                std::thread::sleep(std::time::Duration::from_millis(delay));
                if !live(w, pin, gate) || desk::input_tick().map(u64::from) != before_tick {
                    return None;
                }
                let Some(next) = Scan::take(w, gate) else {
                    break;
                };
                if next.size != baseline.size {
                    return None;
                }
                if next.rgb == baseline.rgb {
                    continue;
                }
                if !patch::caret_only(baseline, &next) {
                    return None;
                }
                other = Some(next);
                break;
            }
            other
        } else {
            None
        };
        // Align pre- and post-edit phases. Retain both original pre-edit
        // captures so neither can hide a value that was already visible.
        if let (Some(first), Some(second)) = (&mut old, &mut prior_phase) {
            if patch::first_is_stroke(first, second) {
                std::mem::swap(first, second);
            }
        }
        Some(Self {
            prior_phase,
            w: w.clone(),
            pin,
            before_tick,
            new_label: args["expected_label"]
                .as_str()
                .filter(|_| name == "desktop_click" && args["local_effect"] == "open_view")
                .map(token)
                .filter(|s| (3..=24).contains(&s.chars().count()))
                .filter(|s| label_box(w, gate, s).is_some_and(|v| v.is_empty())),
            started: filetime_now(),
            old,
        })
    }
    pub(crate) fn attach(
        self,
        name: &str,
        args: &Value,
        v: &mut Value,
        gate: &ActionGate,
        ks: &crate::safety::KillSwitch,
    ) {
        if ks.is_triggered() || crate::hitl::blocked().is_some() {
            return;
        }
        let proof = self.finish(name, args, v, gate);
        if ks.is_triggered() || crate::hitl::blocked().is_some() {
            return;
        }
        if let Some(p) = proof {
            p.receipt(v);
        } else if v["ok"] == true && v["local_readback"].is_null() {
            v["local_readback"] = json!({"verified":false,"scope":"local_view_only"})
        }
    }

    pub(super) fn finish(
        self,
        name: &str,
        args: &Value,
        v: &mut Value,
        gate: &ActionGate,
    ) -> Option<Proof> {
        if v["ok"] != true
            || v["outcome_unknown"] == true
            || v["review_required"] == true
            || !matches!(
                v["execution_status"].as_str(),
                Some("dispatched" | "confirmed")
            )
        {
            return None;
        }
        let field = name == "desktop_type";
        let gap = |v: &mut Value, reason: &'static str| {
            if field {
                v["local_readback"] =
                    json!({"scope":"local_view_only","verified":false,"reason":reason});
            }
        };
        gap(v, "target_or_input_changed");
        let tick = navigation::own_tick()?;
        let mut proof = Proof {
            kind: "",
            before_tick: self.before_tick,
            window: self.pin,
            words: HashSet::new(),
            field_y: None,
            child: None,
        };
        if name == "desktop_click" && args["local_effect"] == "launch" {
            let expected = args["expected_title"].as_str()?;
            for _ in 0..10 {
                if navigation::own_tick() != Some(tick) {
                    return None;
                }
                if observation::surface(None) != Some(self.pin) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
            let child = desk::get_window_info(None)?;
            let pin = observation::pin(child.hwnd as i64)?;
            if child.pid == self.w.pid
                || !child_matches(
                    expected,
                    &child.title,
                    observation::created(child.hwnd as i64)?,
                    self.started,
                    parent(child.pid),
                    self.w.pid,
                )
                || !live(&child, pin, gate)
            {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(120));
            if navigation::own_tick() != Some(tick)
                || !live(&child, pin, gate)
                || !unread::current(&self.w, gate)
                || observation::pin(self.w.hwnd as i64) != Some(self.pin)
            {
                return None;
            }
            navigation::follow_child(&self.w, &child, gate);
            v["new_foreground"] = json!({"hwnd":child.hwnd,"requires_fresh_observation":true});
            proof.child = Some(pin);
            proof.kind = "direct_child";
            return Some(proof);
        }
        if !live(&self.w, self.pin, gate) {
            return None;
        }
        if name == "desktop_click" && args["local_effect"] == "field" {
            v["field_candidate"] = json!({"window":self.pin,"tick":tick,"y":args["y_norm"]});
            return None;
        }
        // A known mismatch on the bound control vetoes the visual fallback.
        if name == "desktop_type" && !v["readback_verified"].is_null() {
            gap(v, "native_not_verified");
            let f = &v["field_proof"];
            if v["readback_verified"] != true || f["scope"] != "field_only" || f["samples"] != 2 {
                return None;
            }
            proof.kind = match f["channel"].as_str()? {
                "win32_edit" => "win32_edit",
                "uia_value" => "uia_value",
                _ => return None,
            };
            proof.field_y = Some(f["center_y"].as_f64()?);
            return (navigation::own_tick() == Some(tick) && live(&self.w, self.pin, gate))
                .then_some(proof);
        }
        let old = self.old?;
        let read = || {
            if navigation::own_tick() != Some(tick) || !live(&self.w, self.pin, gate) {
                return None;
            }
            Scan::take(&self.w, gate)
        };
        gap(v, "sample_gap");
        // Capture before OCR. A delay in recognition must not determine the
        // caret phase, or cause one capture to count as two observations.
        std::thread::sleep(std::time::Duration::from_millis(if field {
            60
        } else {
            140
        }));
        let first = read()?;
        let (first, second) = if field {
            let start = std::time::Instant::now();
            patch::field_pair(
                first,
                || {
                    if start.elapsed() >= std::time::Duration::from_secs(2) {
                        return None;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(70));
                    read()
                },
                10,
            )
            .map_err(|reason| gap(v, reason))
            .ok()?
        } else {
            std::thread::sleep(std::time::Duration::from_millis(80));
            (first, read()?)
        };
        if navigation::own_tick() != Some(tick) || !live(&self.w, self.pin, gate) {
            return None;
        }
        if let Some(key) = self.new_label.as_deref() {
            if let Some(bounds) = label_box(&self.w, gate, key) {
                if let &[(l, t, r, b)] = bounds.as_slice() {
                    let w = &self.w;
                    if l >= w.left && t >= w.top && r <= w.right && b <= w.bottom && l < r && t < b
                    {
                        let dx = 1000. / f64::from(w.right - w.left);
                        let dy = 1000. / f64::from(w.bottom - w.top);
                        let word = Word {
                            text: String::new(),
                            x: f64::from(l - w.left) * dx,
                            y: (f64::from(t - w.top) + f64::from(b - w.top)) * dy / 2.,
                            w: f64::from(r - l) * dx,
                            h: f64::from(b - t) * dy,
                        };
                        std::thread::sleep(std::time::Duration::from_millis(70));
                        if label_box(w, gate, key) != Some(bounds) {
                            return None;
                        }
                        if old.pixel_change(&first, &word)
                            && old.pixel_change(&second, &word)
                            && navigation::own_tick() == Some(tick)
                            && live(w, self.pin, gate)
                        {
                            proof.kind = "uia_label";
                            return Some(proof);
                        }
                    }
                }
            }
        }
        gap(v, "pre_ocr_unavailable");
        let old = old.recognize()?;
        if field {
            gap(v, "unsupported_literal");
            let text = args["text"].as_str()?;
            if text.is_empty()
                || text.trim() != text
                || text.chars().any(char::is_whitespace)
                || text.len() > 96
            {
                return None;
            }
            let alternate = match self.prior_phase {
                Some(phase) => Some(phase.recognize()?),
                None => None,
            };
            gap(v, "preexisting_value");
            if std::iter::once(&old)
                .chain(alternate.as_ref())
                .any(|s| s.words().any(|w| w.text.eq_ignore_ascii_case(text)))
            {
                return None;
            }
            gap(v, "post_ocr_unavailable");
            let (l, r) = (first.recognize()?, second.recognize()?);
            gap(v, "no_unique_exact_readback");
            proof.field_y = Some(old.field_result(alternate.as_ref(), &l, &r, text)?);
            gap(v, "target_or_input_changed");
            proof.kind = "visible_input";
        } else {
            let (first, second) = (first.recognize()?, second.recognize()?);
            if navigation::own_tick() != Some(tick) || !live(&self.w, self.pin, gate) {
                return None;
            }
            if let Some(expected) = args.get("expected_label") {
                let label = token(expected.as_str()?);
                if !(3..=24).contains(&label.chars().count()) {
                    return None;
                }
                if !old.new_label(&first, &second, &label) {
                    // One more *whole-frame* pass for fine strokes. Neither
                    // an already visible label nor unrelated numbers count.
                    if old.has_label(&label)
                        || !old.at_scale(true)?.new_label(
                            &first.at_scale(true)?,
                            &second.at_scale(true)?,
                            &label,
                        )
                    {
                        return None;
                    }
                }
                proof.kind = "visible_label";
                return (navigation::own_tick() == Some(tick) && live(&self.w, self.pin, gate))
                    .then_some(proof);
            }
            for s in first
                .words()
                .map(|w| w.text.as_str())
                .filter(|s| s.bytes().any(|b| b.is_ascii_digit()))
            {
                if old.changed(&first, &second, s).is_some() {
                    proof.words.extend(codes(s));
                }
            }
            if proof.words.is_empty() {
                let words = patch::literals(&old, &first, &second);
                for (s, _) in &words {
                    if words
                        .iter()
                        .filter(|(v, _)| v.eq_ignore_ascii_case(s))
                        .count()
                        == 1
                    {
                        proof.words.extend(codes(s));
                    }
                }
                if proof.words.is_empty() {
                    return None;
                }
                proof.kind = "local_region";
            } else {
                proof.kind = "visible_output";
            }
        }
        (navigation::own_tick() == Some(tick) && live(&self.w, self.pin, gate)).then_some(proof)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn render(rows: &[&str]) -> Scan {
        draw(rows, 20)
    }
    fn draw(rows: &[&str], font_height: i32) -> Scan {
        use windows_sys::Win32::Graphics::Gdi::*;
        let (width, height) = (500, 330);
        let rgb = unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            assert!(!dc.is_null());
            let mut bitmap: BITMAPINFO = std::mem::zeroed();
            bitmap.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as _;
            bitmap.bmiHeader.biWidth = width;
            bitmap.bmiHeader.biHeight = -height;
            bitmap.bmiHeader.biPlanes = 1;
            bitmap.bmiHeader.biBitCount = 32;
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &bitmap,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            assert!(!bmp.is_null());
            let prev = SelectObject(dc, bmp);
            PatBlt(dc, 0, 0, width, height, WHITENESS);
            let face = "Microsoft YaHei UI\0".encode_utf16().collect::<Vec<_>>();
            let font = CreateFontW(
                -font_height,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                0,
                0,
                face.as_ptr(),
            );
            let old = SelectObject(dc, font);
            for (n, s) in std::iter::once(&"Inventory").chain(rows).enumerate() {
                let top = n as i32 * 48 + 15;
                if n > 0 {
                    Rectangle(dc, 60, top, 440, top + 36);
                }
                let wide = s.encode_utf16().collect::<Vec<_>>();
                TextOutW(dc, 64, top + 4, wide.as_ptr(), wide.len() as i32);
            }
            GdiFlush();
            let rgb = std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize)
                .chunks_exact(4)
                .flat_map(|p| [p[2], p[1], p[0]])
                .collect();
            SelectObject(dc, prev);
            SelectObject(dc, old);
            DeleteObject(font);
            DeleteObject(bmp);
            DeleteDC(dc);
            rgb
        };
        Scan {
            size: (width as u32, height as u32),
            rgb,
            passes: [None, None],
        }
        .recognize()
        .unwrap()
    }

    #[test]
    #[ignore = "local Windows OCR on generated GDI frames"]
    fn rc5_field_reproduction() {
        let samples = ["ZX38052", "ER91034", "AX78492"];
        let empty = draw(&["", "", ""], 28);
        let a = draw(&samples, 28);
        let b = draw(&samples, 28);
        for key in samples {
            assert!(empty.original_field(&a, &b, key).is_some());
        }
        assert!(empty.field_result(None, &a, &b, "zx38052").is_none());
        let l = draw(&samples[..1], 28);
        let r = draw(&samples[..1], 28);
        assert!(empty.field_result(None, &l, &r, "zx38052").is_none());
        assert!(empty.field_result(None, &l, &r, samples[0]).is_some());
        assert!(empty.original_field(&l, &r, samples[0]).is_some());
        assert!(empty.original_field(&l, &r, "zx38052").is_none());
        let duplicate = draw(&[samples[0], samples[0]], 28);
        assert!(empty
            .original_field(&duplicate, &duplicate, samples[0])
            .is_none());
        assert!(empty.original_field(&a, &b, "ZX38051").is_none());
        assert!(a.original_field(&a, &b, samples[0]).is_none());
    }

    #[test]
    #[ignore = "local Windows OCR on generated GDI frames"]
    fn rc5_synthetic_labels_and_field_changes() {
        let old = render(&["Front", "", "Fixed"]);
        let a = render(&["Overhead", "124.50", "Fixed"]);
        let b = render(&["Overhead", "124.50", "Fixed"]);
        let wrong = render(&["Overhead", "134.50", "Fixed"]);
        assert!(old.new_label(&a, &b, "OVERHEAD"));
        assert!(!old.new_label(&a, &b, "FIXED"));
        assert!(!old.new_label(&a, &old, "OVERHEAD"));
        assert!(old.changed(&a, &b, "124.50").is_some());
        assert!(old.changed(&a, &wrong, "124.50").is_none());
        assert!(old.changed(&a, &b, "124.5").is_none());
        let twice = render(&["124.50", "124.50", "Fixed"]);
        assert!(old.changed(&twice, &twice, "124.50").is_none());
        let old = render(&["前视图", "", "保留"]);
        let a = render(&["侧视图", "720", "保留"]);
        let b = render(&["侧视图", "720", "保留"]);
        assert!(!old.new_label(&a, &b, "俯视图"));
        assert!(
            old.new_label(&a, &b, "侧视图")
                || old.at_scale(true).unwrap().new_label(
                    &a.at_scale(true).unwrap(),
                    &b.at_scale(true).unwrap(),
                    "侧视图"
                )
        );
    }

    #[test]
    #[ignore = "requires installed Windows OCR and fonts; generated pixels only"]
    fn rc2_synthetic_field_readback() {
        let old = render(&["", "", "", "", "", ""]);
        let local_a = render(&["M9240"]);
        let local_b = render(&["M9240"]);
        let literals = patch::literals(&old, &local_a, &local_b);
        assert_eq!(literals.len(), 1);
        assert_eq!(literals[0].0, "M9240");
        assert!(patch::literals(&local_a, &local_a, &local_b).is_empty());
        let values = ["94", "AB76318", "TZ55279", "YQ28416", "10379", "MN32496"];
        let a = render(&values);
        let b = render(&values);
        let mut matched = 0;
        for (i, s) in values.iter().enumerate() {
            let hit = old.changed(&a, &b, s).is_some();
            if hit {
                matched += 1
            }
            eprintln!(
                "sample {} exact {} unique {} stable {}",
                i,
                a.words().filter(|w| w.text == *s).count(),
                (0..2).filter(|&k| a.unique(s, k).is_some()).count(),
                hit
            );
            assert!(old.changed(&a, &b, &format!("{s}0")).is_none());
            assert!(a.changed(&a, &b, s).is_none());
        }
        assert_eq!(matched, values.len());
    }
    #[test]
    fn rc2_only_consecutive_field_input_can_account_for_a_click() {
        use crate::brain::outcomes::Ledger;
        for (pin, row, tick, expected) in [
            (7, 120., Some(32), true),
            (8, 120., Some(32), false),
            (7, 250., Some(32), false),
            (7, 120., Some(33), false),
            (7, 120., None, false),
        ] {
            let mut ledger = Ledger::default();
            ledger.record(
                "desktop_click",
                &Value::Null,
                &json!({"field_candidate":{"window":7,"tick":32,"y":120}}),
                false,
            );
            let binding = ledger.local(Proof {
                kind: "visible_input",
                window: pin,
                before_tick: tick,
                field_y: Some(row),
                child: None,
                words: HashSet::new(),
            });
            assert_eq!(binding.is_some(), expected);
            assert_eq!(!ledger.pending(), expected);
        }
    }
    #[test]
    fn rc5e_evidence_cannot_mix_frames_or_override_other_locations() {
        let pre = test_scan(&[("Header", 100.)], 255);
        let a = test_scan(&[("New", 300.)], 0);
        let b = test_scan(&[("New", 300.)], 0);
        let conflict = test_scan(&[("new", 500.)], 0);
        let twice = test_scan(&[("New", 300.), ("New", 300.)], 0);
        let mut dual_pre = test_scan(&[("Header", 100.)], 255);
        dual_pre.passes[1] = test_scan(&[("Header", 100.)], 255).passes[0].take();
        let mut dual = test_scan(&[("New", 300.)], 0);
        dual.passes[1] = test_scan(&[("New", 300.)], 0).passes[0].take();
        let alt = [&dual_pre.passes, &dual.passes, &dual.passes];
        let check =
            |raw: &Scan| pre.checked_pass(&a, &b, "New", alt, Some([&raw.passes, &b.passes]));
        assert!(check(&a).is_some());
        assert!(check(&conflict).is_none());
        let partial = [&dual_pre.passes, &a.passes, &dual.passes];
        assert!(pre
            .checked_pass(&a, &b, "New", partial, Some([&a.passes, &b.passes]))
            .is_none());
        assert!(check(&twice).is_none());
        let mut split = test_scan(&[("New", 300.)], 0);
        split.passes[1] = test_scan(&[("new", 300.)], 0).passes[0].take();
        let disagreement = [&dual_pre.passes, &split.passes, &split.passes];
        assert!(pre
            .checked_pass(&a, &b, "New", disagreement, Some([&a.passes, &b.passes]))
            .is_none());
        let other = test_scan(&[("Other", 300.)], 0);
        assert!(pre
            .checked_pass(&other, &other, "New", disagreement, None)
            .is_none());
        assert!(pre.checked_pass(&a, &b, "new", alt, None).is_none());
        assert!(pre.checked_pass(&a, &pre, "New", alt, None).is_none());
        assert!(pre
            .checked_pass(
                &a,
                &b,
                "New",
                [&pre.passes, &a.passes, &conflict.passes],
                None
            )
            .is_none());
        assert!(pre.field_result(Some(&conflict), &a, &b, "New").is_none());
        let mut missing = test_scan(&[("Header", 100.)], 255);
        missing.passes.swap(0, 1);
        assert!(pre
            .checked_pass(&a, &b, "New", [&missing.passes, &a.passes, &b.passes], None)
            .is_none());
    }

    #[test]
    #[ignore = "offline Windows OCR; no desktop or input events"]
    fn rc5e_small_field_matrix() {
        let mut confirmed = 0;
        let mut mistaken = 0;
        for (idx, height) in [14, 16, 18, 20, 22].into_iter().enumerate() {
            let mut data = ["QB60718", "RK41936", "ZX38052", "MN62743"];
            data.rotate_left(idx % 4);
            let pre = draw(&[""; 4], height);
            let a = draw(&data, height);
            let b = draw(&data, height);
            let mut count = 0;
            for (row, key) in data.iter().enumerate() {
                if let Some(y) = pre.field_result(None, &a, &b, key) {
                    let top = 15 + 48 * (row + 1);
                    assert!((top as f64..(top + 36) as f64)
                        .contains(&(y * f64::from(a.size.1) / 1000.)));
                    count += 1;
                }
            }
            for wrong in ["QB60719", "rk41936", "zx38052"] {
                mistaken += usize::from(pre.field_result(None, &a, &b, wrong).is_some());
            }
            confirmed += count;
            eprintln!("font_px={height} exact={count}/4");
        }
        eprintln!("confirmed={confirmed}/20 false_accepts={mistaken}/15");
        assert_eq!(mistaken, 0);
        assert_eq!(confirmed, 20);
    }

    fn test_scan(words: &[(&str, f64)], pixel: u8) -> Scan {
        Scan {
            size: (100, 100),
            rgb: vec![pixel; 30000],
            passes: [
                Some(
                    words
                        .iter()
                        .map(|(txt, y)| Word {
                            text: txt.to_string(),
                            x: 100.,
                            y: *y,
                            w: 60.,
                            h: 60.,
                        })
                        .collect(),
                ),
                None,
            ],
        }
    }
    #[test]
    fn rc3_label_requires_stable_complete_geometry_and_new_pixels() {
        let mut a = test_scan(&[("View", 180.), ("Mode", 180.)], 0);
        a.passes[0].as_mut().unwrap()[1].x = 170.;
        // Only the second word has new pixels.
        for y in 15..21 {
            a.rgb[(y * 100 + 17) * 3..(y * 100 + 23) * 3].fill(255);
        }
        let old = test_scan(&[("View", 180.)], 0);
        assert!(old.new_label(&a, &a, "VIEWMODE"));
        assert!(!a.new_label(&a, &a, "VIEWMODE"));
        let mut b = test_scan(&[("View", 180.), ("Mode", 180.)], 255);
        b.passes[0].as_mut().unwrap()[1].x = 182.;
        assert!(!old.new_label(&a, &b, "VIEWMODE"));
        b.passes[0].as_mut().unwrap()[1].x = 700.;
        assert!(!old.new_label(&b, &b, "VIEWMODE"));
    }
    #[test]
    fn rc2_requires_geometry_pixels_case_and_consistent_pass() {
        let mut old = test_scan(&[("title", 10.)], 0);
        let mut a = test_scan(&[("Z09", 180.)], 255);
        let mut b = test_scan(&[("Z09", 180.)], 255);
        assert_eq!(old.changed(&a, &b, "z09"), None);
        b.passes[0].as_mut().unwrap()[0].x += 9.;
        assert_eq!(old.changed(&a, &b, "Z09"), None);
        b.passes[0].as_mut().unwrap()[0].x -= 9.;
        b.passes.swap(0, 1);
        assert_eq!(old.changed(&a, &b, "Z09"), None);
        a.passes.swap(0, 1);
        assert_eq!(old.changed(&a, &b, "Z09"), None);
        old.passes.swap(0, 1);
        assert_eq!(old.changed(&a, &b, "Z09"), Some(180.));
        old.rgb.fill(255);
        assert_eq!(old.changed(&a, &b, "Z09"), None);
    }
    #[test]
    fn rc_changed_needs_two_unique_new_readbacks() {
        let empty = test_scan(&[], 0);
        let a = test_scan(&[("X29", 120.)], 128);
        let b = test_scan(&[("X29", 120.), ("X29", 140.)], 128);
        assert_eq!(empty.changed(&a, &a, "X29"), Some(120.));
        assert_eq!(a.changed(&a, &a, "X29"), None);
        assert_eq!(empty.changed(&b, &a, "X29"), None);
        assert_eq!(empty.changed(&a, &empty, "X29"), None);
        let p = Proof {
            kind: "visible_output",
            before_tick: None,
            window: 2,
            words: codes("X29").collect(),
            field_y: None,
            child: None,
        };
        assert!(p.cited("ID X29。"));
        assert!(!p.cited("X290"));
    }
    #[test]
    fn rc_child_requires_new_process_parent_and_expected_title() {
        assert!(child_matches("Tool", "Tool #42", 10, 9, Some(3), 3));
        assert!(!child_matches("Tool", "Tool #42", 8, 9, Some(3), 3));
        assert!(!child_matches("Tool", "Tool #42", 10, 9, Some(8), 3));
        assert!(!child_matches("Tool", "Other", 10, 9, Some(3), 3));
    }
}
