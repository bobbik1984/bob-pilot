//! Per-turn, in-memory visual history. Only compare successive frames from
//! the same surface. Crops never replace the full coordinate reference.
use crate::win32_desktop::encode_png_rgb;
use serde_json::Value;

#[derive(Default)]
pub struct FrameCache {
    last: Option<(String, Vec<u8>)>,
}
pub enum Frame {
    Same,
    Image(String, Vec<u8>),
}

pub fn surface(tool: &str, args: &Value, result: &Value) -> Option<String> {
    match tool {
        "desktop_capture_screen" => Some("screen".into()),
        "desktop_capture_window" => Some(format!(
            "{}:{}",
            result["window"]["hwnd"].as_i64()?,
            result["window"]["pid"].as_u64()?
        )),
        "desktop_click" | "desktop_view_click" if args["hwnd"].as_i64().unwrap_or(0) == 0 => {
            Some("screen".into())
        }
        _ => None,
    }
}

impl FrameCache {
    pub fn next(&mut self, source: Option<String>, png: Vec<u8>) -> Frame {
        let prior = self.last.take();
        let mut delta = None;
        if let (Some(key), Some((old, bytes))) = (&source, prior) {
            if *key == old {
                if bytes == png {
                    self.last = Some((old, bytes));
                    return Frame::Same;
                }
                delta = changed_rect(&bytes, &png);
            }
        }
        if let Some(key) = source {
            self.last = Some((key, png.clone()));
        }
        delta.unwrap_or_else(|| {
            Frame::Image("以下是完整画面，请使用原图 0..1000 坐标。".into(), png)
        })
    }
}

pub(crate) fn decode(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut reader = png::Decoder::new(bytes).read_info().ok()?;
    if reader.output_buffer_size() > 16 * 1024 * 1024 {
        return None;
    }
    let mut rgb = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut rgb).ok()?;
    if info.color_type != png::ColorType::Rgb || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    Some((info.width as usize, info.height as usize, rgb))
}

fn changed_rect(before: &[u8], after: &[u8]) -> Option<Frame> {
    let (w, h, a) = decode(before)?;
    let (nw, nh, b) = decode(after)?;
    if w != nw || h != nh {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        let row = y * w * 3..(y + 1) * w * 3;
        if a[row.clone()] == b[row.clone()] {
            continue;
        }
        y0 = y0.min(y);
        y1 = y + 1;
        for (x, (l, r)) in a[row.clone()]
            .chunks_exact(3)
            .zip(b[row].chunks_exact(3))
            .enumerate()
        {
            if l != r {
                x0 = x0.min(x);
                x1 = x1.max(x + 1);
            }
        }
    }
    if x1 == 0 {
        return Some(Frame::Same);
    }
    x0 = x0.saturating_sub(48);
    y0 = y0.saturating_sub(48);
    x1 = (x1 + 48).min(w);
    y1 = (y1 + 48).min(h);
    if (x1 - x0) * (y1 - y0) * 2 >= w * h {
        return None;
    }
    let mut crop = Vec::with_capacity((x1 - x0) * (y1 - y0) * 3);
    for y in y0..y1 {
        crop.extend_from_slice(&b[(y * w + x0) * 3..(y * w + x1) * 3]);
    }
    let png = encode_png_rgb((x1 - x0) as u32, (y1 - y0) as u32, &crop).ok()?;
    if png.len() >= after.len() {
        return None;
    }
    Some(Frame::Image(format!("仅显示上帧变化区域。原图 {w}×{h}，裁图像素范围 [{x0},{y0}) 至 [{x1},{y1})。先加左上偏移，再按原图归一化为 0..1000。"),png))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unchanged_crop_and_window_switch() {
        let mut c = FrameCache::default();
        let mut rgb = vec![90; 480 * 320 * 3];
        let a = encode_png_rgb(480, 320, &rgb).unwrap();
        assert!(matches!(
            c.next(Some("a".into()), a.clone()),
            Frame::Image(..)
        ));
        assert!(matches!(c.next(Some("a".into()), a), Frame::Same));
        rgb[100000] = 1;
        let b = encode_png_rgb(480, 320, &rgb).unwrap();
        let Frame::Image(_, small) = c.next(Some("a".into()), b.clone()) else {
            panic!()
        };
        assert!(decode(&small).unwrap().0 < 480);
        let Frame::Image(_, full) = c.next(Some("b".into()), b.clone()) else {
            panic!()
        };
        assert_eq!(full, b);
    }
}
