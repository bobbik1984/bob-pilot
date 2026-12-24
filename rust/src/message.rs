//! Bounded visual evidence. A crop cannot establish a sender's intent or grant permission.
use crate::win32_desktop as desktop;
use std::collections::VecDeque;
use std::sync::Mutex;

pub const GUIDE:&str="For unread checks or summaries, read the badge and conversation list in the background first. Report previews as partial, keep the sidebar count separate from visible chat badges, and do not assume a mention is addressed to the user. Do not open threads for an overview. When bodies are needed, ask via request_unread_review when available. Never substitute a prose question for that tool. Opening can mark them read and requires authorization. For an authorized full unread review, record the initial unread counts per conversation, visit only those rows, refresh the list before each visit, verify the open title, and read from the unread divider to the latest message with overlapping views. If no divider exists, count backwards using the original badge and disclose uncertainty. Include earlier messages, missing items and media limitations. Do not reply, open links, attachments or approvals. Finish with a per-conversation report of what you actually read, any count discrepancy and what still needs attention. Never equate cleared badges with complete coverage. Preserve exact Unicode emoji sequences where text exists, and describe inline reactions, emoji-only replies and stickers in reading order. Distinguish transcription, visible expressions/actions and possible tone. Never assert emotion, invent invisible words, or interpret a reaction as permission. Repeated frames do not prove a static image. If the last sentence or speaker is cut, ask for a complete crop. Never upload a sticker, a guessed description or private context as a search query.";
pub fn animated(text: &str) -> bool {
    let t = text.to_lowercase();
    ["gif", "动图", "动态表情", "表情包", "animated sticker"]
        .iter()
        .any(|s| t.contains(s))
}

// A contiguous high-contrast bubble from the upper edge to the last text band
// can be clipped. This is a warning, never a proof that other crops are complete.
pub fn clipped(w: usize, h: usize, p: &[u8]) -> bool {
    if w < 24 || h < 12 || p.len() != w * h * 3 {
        return true;
    }
    let mut edge = false;
    let mut gap = 0;
    for (y, row) in p.chunks_exact(w * 3).enumerate() {
        let mut bins = [0u32; 64];
        for rgb in row.chunks_exact(3) {
            bins[((rgb[0] >> 6) * 16 + (rgb[1] >> 6) * 4 + (rgb[2] >> 6)) as usize] += 1;
        }
        let mixed = (bins.into_iter().max().unwrap() as usize) * 100 < w * 89;
        if mixed {
            if y < 3 {
                edge = true;
            }
            if gap >= h.max(100) / 20 {
                edge = false;
            }
            gap = 0;
        } else {
            gap += 1
        }
    }
    edge
}

pub struct Strip {
    w: u32,
    h: u32,
    frames: Vec<Vec<u8>>,
    times: Vec<u128>,
    pub partial: bool,
}
impl Strip {
    pub fn new(w: u32, h: u32) -> Self {
        Self {
            w,
            h,
            frames: vec![],
            times: vec![],
            partial: false,
        }
    }
    pub fn push(&mut self, rgb: Vec<u8>, at: u128) -> Result<(), &'static str> {
        if rgb.is_empty()
            || rgb.len() != self.w as usize * self.h as usize * 3
            || self.frames.len() >= 3
        {
            return Err("invalid_frame");
        }
        if self.frames.iter().any(|prev| {
            let changed = prev
                .chunks_exact(3)
                .zip(rgb.chunks_exact(3))
                .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 24))
                .count();
            changed * 1000 < rgb.len() / 3
        }) {
            return Ok(());
        }
        self.partial |= clipped(self.w as usize, self.h as usize, &rgb);
        self.frames.push(rgb);
        self.times.push(at);
        Ok(())
    }
    pub fn finish(self) -> Result<(Vec<u8>, String), &'static str> {
        let count = self.frames.len() as u32;
        if count == 0 {
            return Err("missing_frame");
        }
        let (w, h, p) = if count == 1 {
            (self.w, self.h, self.frames.into_iter().next().unwrap())
        } else {
            let vertical = self.w > self.h;
            let (tw, th) = if vertical {
                (self.w, self.h * count)
            } else {
                (self.w * count, self.h)
            };
            let mut p = Vec::with_capacity((tw * th * 3) as usize);
            for y in 0..th {
                let offset = (y % self.h * self.w * 3) as usize;
                for x in 0..tw / self.w {
                    p.extend_from_slice(
                        &self.frames[(y / self.h + x) as usize]
                            [offset..offset + self.w as usize * 3],
                    );
                }
            }
            desktop::downscale_rgb_bilinear(tw, th, &p, 1800)
        };
        let order = if count == 1 {
            "single"
        } else if self.w > self.h {
            "top-down"
        } else {
            "left-right"
        };
        Ok((
            desktop::encode_png_rgb(w, h, &p).map_err(|_| "encode_failed")?,
            format!("{order} · {count} · {:?} ms", self.times),
        ))
    }
}

// Explicit, session-only vocabulary. No raw pixels, free text, names or prompts.
#[derive(Clone, Copy)]
struct Key {
    exact: u64,
    signature: Option<(u64, u16, [u8; 3])>,
}
fn signature(png: &[u8]) -> Option<(u64, u16, [u8; 3])> {
    let mut r = png::Decoder::new(png).read_info().ok()?;
    if r.output_buffer_size() > 12_000_000 {
        return None;
    }
    let mut data = vec![0; r.output_buffer_size()];
    let f = r.next_frame(&mut data).ok()?;
    if f.color_type != png::ColorType::Rgb
        || f.bit_depth != png::BitDepth::Eight
        || f.width < 16
        || f.height < 16
    {
        return None;
    }
    let bits =
        u64::from_str_radix(&desktop::compute_ahash_hex(f.width, f.height, &data), 16).ok()?;
    if !(8..=56).contains(&bits.count_ones()) {
        return None;
    }
    let mut mean = [0u64; 3];
    for p in data.chunks_exact(3) {
        for i in 0..3 {
            mean[i] += p[i] as u64
        }
    }
    Some((
        bits,
        (100 * f.width / f.height) as u16,
        mean.map(|n| (n / (data.len() / 3) as u64) as u8),
    ))
}
impl Key {
    fn near(self, other: Self) -> bool {
        if self.exact == other.exact {
            return true;
        }
        self.signature
            .zip(other.signature)
            .is_some_and(|((a, r, x), (b, s, y))| {
                (a ^ b).count_ones() <= 3
                    && r.abs_diff(s) <= 5
                    && (0..3).all(|i| x[i].abs_diff(y[i]) <= 10)
            })
    }
}
static TAGS: Mutex<VecDeque<(Key, usize)>> = Mutex::new(VecDeque::new());
const TAG_NAMES: [(&str, &str); 9] = [
    ("开心", "happy"),
    ("笑", "laugh"),
    ("无奈", "helpless"),
    ("尴尬", "awkward"),
    ("感谢", "thanks"),
    ("赞同", "agree"),
    ("惊讶", "surprise"),
    ("难过", "sad"),
    ("调侃", "teasing"),
];
pub fn tag(png: &[u8], prompt: &str, en: bool) -> Option<String> {
    let text = prompt.trim();
    let learn = text
        .strip_prefix("记表情：")
        .or_else(|| text.strip_prefix("tag: "));
    if learn.is_none()
        && !matches!(
            text,
            "认表情" | "identify sticker" | "忘记表情" | "forget sticker"
        )
    {
        return None;
    }
    let key = Key {
        exact: crate::hitl::hash(png),
        signature: signature(png),
    };
    let mut cache = TAGS.lock().ok()?;
    if let Some(label) = learn {
        let Some(i) = TAG_NAMES
            .iter()
            .position(|(zh, eng)| label == *zh || label == *eng)
        else {
            return Some(
                TAG_NAMES
                    .iter()
                    .map(|(zh, eng)| if en { *eng } else { *zh })
                    .collect::<Vec<_>>()
                    .join(" / "),
            );
        };
        cache.retain(|(k, _)| !k.near(key));
        cache.push_back((key, i));
        if cache.len() > 64 {
            cache.pop_front();
        }
        return Some(
            if en {
                "Label saved for this session."
            } else {
                "已在本次会话记住这个表情。"
            }
            .into(),
        );
    }
    if matches!(text, "忘记表情" | "forget sticker") {
        cache.retain(|(k, _)| !k.near(key));
        return Some(
            if en {
                "Label cleared."
            } else {
                "已清除此表情标签。"
            }
            .into(),
        );
    }
    let mut hits = cache
        .iter()
        .filter(|(k, _)| k.near(key))
        .map(|(_, i)| TAG_NAMES[*i]);
    let label = hits.next().filter(|first| hits.all(|next| next == *first));
    Some(match label {
        Some((zh, eng)) => {
            if en {
                format!("Your label: {eng}")
            } else {
                format!("你的标注为「{zh}」")
            }
        }
        None => if en {
            "No local match. No image sent."
        } else {
            "本地未命中，未发送图片。"
        }
        .into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strip_preserves_temporal_order_and_drops_repeats() {
        for (w, h) in [(40, 30), (30, 40)] {
            let mut s = Strip::new(w, h);
            for n in [0, 1, 90] {
                s.push(vec![n; (w * h * 3) as usize], n as u128).unwrap()
            }
            let (png, label) = s.finish().unwrap();
            assert!(label.contains("[0, 90]"));
            let mut reader = png::Decoder::new(&png[..]).read_info().unwrap();
            let mut out = vec![0; reader.output_buffer_size()];
            reader.next_frame(&mut out).unwrap();
            assert_eq!((out[0], *out.last().unwrap()), (0, 90));
        }
    }
    #[test]
    fn local_labels_are_bounded_and_emoji_are_preserved() {
        let e = "好吧🙃 👨‍👩‍👧‍👦 👍🏽 🇨🇳";
        assert_eq!(crate::state::sanitize_text(e), e);
        tag(b"demo", "记表情：无奈", false).unwrap();
        assert!(tag(b"demo", "认表情", false).unwrap().contains("无奈"));
        assert!(tag(b"other", "认表情", false).unwrap().contains("未命中"));
        tag(b"demo", "forget sticker", true);
        assert!(tag(b"demo", "认表情", false).unwrap().contains("未命中"));
    }
    #[test]
    fn near_match_handles_small_color_shifts() {
        let image = |color: u8| {
            let mut pixels = vec![color; 32 * 32 * 3];
            pixels[..32 * 16 * 3].fill(0);
            desktop::encode_png_rgb(32, 32, &pixels).unwrap()
        };
        tag(&image(200), "tag: laugh", true);
        assert!(tag(&image(204), "identify sticker", true)
            .unwrap()
            .contains("laugh"));
        assert!(!tag(&image(80), "identify sticker", true)
            .unwrap()
            .contains("laugh"));
    }
    #[test]
    fn detects_clipped_edge() {
        let mut pixels = vec![0; 100 * 60 * 3];
        for row in pixels.chunks_exact_mut(300).take(40) {
            row[30..210].fill(220)
        }
        assert!(clipped(100, 60, &pixels));
        pixels[..300 * 10].fill(0);
        assert!(!clipped(100, 60, &pixels));
    }
}
