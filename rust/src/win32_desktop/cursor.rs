//! Pointer artwork is sampled from the application icon, including its palette.
//! The central arrow indicates motion. The eight outer dots mark a click.
use std::sync::OnceLock;

// Use absolute deadlines so scheduler jitter does not accumulate across frames.
// Keep checking for takeover even while the marker rests at the destination.
const FRAMES: usize = 40;
const HOLD: usize = 8;
const FRAME_TIME: std::time::Duration = std::time::Duration::from_millis(16);

pub(super) fn animate(
    from: (i32, i32),
    to: (i32, i32),
    check: impl Fn() -> Result<(), String>,
    mut show: impl FnMut(i32, i32),
) -> Result<(), String> {
    let path = super::generate_bezier_points(from.0, from.1, to.0, to.1, FRAMES);
    let start = std::time::Instant::now();
    for frame in 1..=FRAMES + HOLD {
        let deadline = start + FRAME_TIME * frame as u32;
        std::thread::sleep(deadline.saturating_duration_since(std::time::Instant::now()));
        check()?;
        if let Some(&(x, y)) = path.get(frame - 1) {
            show(x, y);
        }
    }
    Ok(())
}

#[test]
fn pointer_stops_before_next_frame_on_takeover() {
    let mut seen = 0;
    let result = animate(
        (0, 0),
        (800, 400),
        || Err("human_takeover".into()),
        |_, _| seen += 1,
    );
    assert_eq!(result.err().as_deref(), Some("human_takeover"));
    assert_eq!(seen, 0);
}

struct Mark {
    mask: Vec<u8>,
    dots: Vec<u8>,
    ink: [u8; 3],
    paper: [u8; 3],
}

fn mark() -> Option<&'static Mark> {
    static MARK: OnceLock<Option<Mark>> = OnceLock::new();
    MARK.get_or_init(|| {
        let png = include_bytes!(concat!(env!("OUT_DIR"), "/pilot-mark.png"));
        let mut reader = png::Decoder::new(&png[..]).read_info().ok()?;
        let mut bytes = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut bytes).ok()?;
        if (info.width, info.height) != (256, 256) || info.color_type != png::ColorType::Rgba {
            return None;
        }
        // The taskbar mark has light glyphs on transparent pixels with a dark
        // contour. Recover their coverage and keep the desktop pointer dark.
        let bgra = |p: &[u8]| [p[2], p[1], p[0]];
        let paper = bgra(&bytes[(128 * 256 + 128) * 4..]);
        let ink = bgra(bytes.chunks_exact(4).filter(|p| p[3] == 255).min_by_key(|p| p[0])?);
        let span = paper[2].checked_sub(ink[2])?.max(1);
        let mut mask = vec![0; 256 * 256];
        let mut dots = vec![0; 256 * 256];
        for (i, p) in bytes.chunks_exact(4).enumerate() {
            let density = p[0].saturating_sub(ink[2]).min(span);
            let coverage = (density as u32 * p[3] as u32 / span as u32) as u8;
            let (x, y) = (i % 256, i / 256);
            // The radial gap between the arrow and the eight dots is transparent.
            if (x as i32 - 128).pow(2) + (y as i32 - 128).pow(2) < 74 * 74 {
                mask[i] = coverage;
            } else {
                dots[i] = coverage;
            }
        }
        Some(Mark {
            mask,
            dots,
            ink,
            paper,
        })
    })
    .as_ref()
}

#[derive(Clone, Copy)]
pub(super) enum Artwork {
    Arrow,
    Dots,
}

impl Artwork {
    pub(super) fn width(self, dpi: u32) -> i32 {
        match self {
            Self::Arrow => size(dpi),
            Self::Dots => 2 * ((24 * dpi.clamp(96, 288) + 48) / 96) as i32,
        }
    }

    pub(super) fn anchor(self, width: i32) -> i32 {
        match self {
            Self::Arrow => hotspot(width),
            Self::Dots => width / 2,
        }
    }
}

fn size(dpi: u32) -> i32 {
    ((28 * dpi.clamp(96, 288) + 48) / 96) as i32
}
fn hotspot(size: i32) -> i32 {
    (size * 13 + 64) / 128
}

// Supersample a transparent marker with a narrow contrasting rim for dark surfaces.
// Windows layered windows require premultiplied BGRA, not straight RGBA.
pub(super) fn render(art: Artwork, buf: &mut [u8], size: usize) -> bool {
    let Some(m) = mark() else { return false };
    if !(16..=144).contains(&size) || buf.len() != size * size * 4 {
        return false;
    }
    let (mask, left, top, scale) = match art {
        Artwork::Arrow => (&m.mask, 74, 74, 16),
        // Sample a 272 px square with transparent padding for the light rim.
        Artwork::Dots => (&m.dots, -8, -8, 34),
    };
    for y in 0..size {
        for x in 0..size {
            let mut ink = 0;
            let mut paper = 0;
            for j in 0..4 {
                let sy = top + (((y * 4 + j) * 2 + 1) * scale / size) as i32;
                for i in 0..4 {
                    let sx = left + (((x * 4 + i) * 2 + 1) * scale / size) as i32;
                    if !(0..256).contains(&sx) || !(0..256).contains(&sy) {
                        continue;
                    }
                    let p = (sy * 256 + sx) as usize;
                    let a = mask[p] as u32;
                    let rim = [
                        5,
                        5 * 256,
                        4 * 256 + 3,
                        4 * 256 - 3,
                        3 * 256 + 4,
                        3 * 256 - 4,
                    ]
                    .iter()
                    .map(|d| {
                        mask.get(p + d)
                            .copied()
                            .unwrap_or(0)
                            .max(mask.get(p.wrapping_sub(*d)).copied().unwrap_or(0))
                    })
                    .max()
                    .unwrap() as u32;
                    ink += a;
                    paper += (255 - a) * rim / 255;
                }
            }
            let dst = &mut buf[(y * size + x) * 4..][..4];
            dst[3] = ((ink + paper + 8) / 16) as u8;
            for c in 0..3 {
                dst[c] = ((ink * m.ink[c] as u32 + paper * m.paper[c] as u32 + 2040) / 4080) as u8;
            }
        }
    }
    true
}

#[test]
fn taskbar_mark_has_a_clear_gap_and_diagonal_pointer() {
    let png = include_bytes!(concat!(env!("OUT_DIR"), "/pilot-mark.png"));
    let mut reader = png::Decoder::new(&png[..]).read_info().unwrap();
    let mut rgba = vec![0; reader.output_buffer_size()];
    reader.next_frame(&mut rgba).unwrap();
    let alpha = |x: usize, y: usize| rgba[(y * 256 + x) * 4 + 3];
    assert_eq!(alpha(58, 58), 255);
    assert_eq!(alpha(81, 81), 0);
    assert_eq!(alpha(60, 128), 0);
    let m = mark().unwrap();
    assert!(m.ink[2] < m.paper[2]);
    let mut diff = 0u64;
    let mut total = 0u64;
    for (i, &a) in m.mask.iter().enumerate() {
        let reflected = m.mask[(i % 256) * 256 + i / 256];
        diff += a.abs_diff(reflected) as u64;
        total += a as u64;
    }
    // Permit subpixel antialiasing differences, not a visibly tilted arrow.
    assert!(diff * 100 < total, "diagonal mismatch: {diff}/{total}");
}

#[test]
fn logo_cursor_is_transparent_rounded_and_dpi_scaled() {
    let mark = mark().unwrap();
    assert!(mark.mask[128 * 256 + 128] > 245);
    assert_eq!(mark.mask[187 * 256 + 187], 0);
    for dpi in [96, 120, 144, 192, 288] {
        let n = size(dpi) as usize;
        let mut buf = vec![0; n * n * 4];
        assert!(render(Artwork::Arrow, &mut buf, n));
        let pixel = |x: usize, y: usize| &buf[(y * n + x) * 4..][..4];
        assert_eq!(pixel(0, 0)[3], 0);
        assert_eq!(pixel(n - 1, n - 1)[3], 0);
        assert_eq!(&pixel(n / 2, n / 2)[..3], &mark.ink);
        assert_eq!(pixel(n * 3 / 4, n * 3 / 4)[3], 0);
        assert!(buf
            .chunks_exact(4)
            .all(|p| p[..3].iter().all(|&v| v <= p[3])));
    }
    preview("BOB_PILOT_CURSOR_PREVIEW", Artwork::Arrow, [28, 42, 56, 84]);
}

#[test]
fn click_feedback_has_eight_logo_dots_and_a_clear_center() {
    for dpi in [96, 120, 144, 192, 288] {
        let n = Artwork::Dots.width(dpi) as usize;
        let mut buf = vec![0; n * n * 4];
        assert!(render(Artwork::Dots, &mut buf, n));
        assert_eq!(Artwork::Dots.anchor(n as i32) as usize, n / 2);
        for (i, p) in buf.chunks_exact(4).enumerate() {
            assert!(p[..3].iter().all(|&v| v <= p[3]));
            let (x, y) = (i % n, i / n);
            if x.abs_diff(n / 2) < n / 6 && y.abs_diff(n / 2) < n / 6
                || x == 0
                || x == n - 1
                || y == 0
                || y == n - 1
            {
                assert_eq!(p[3], 0);
            }
        }
        for k in 0..16 {
            let angle = k as f32 * std::f32::consts::PI / 8.0;
            let at = |v: f32| ((0.5 + 0.37 * v) * n as f32) as usize;
            let i = at(angle.sin()) * n + at(angle.cos());
            assert_eq!(buf[4 * i + 3], if k % 2 == 0 { 255 } else { 0 });
        }
    }
    preview("BOB_PILOT_DOTS_PREVIEW", Artwork::Dots, [48, 60, 72, 96]);
}

#[cfg(test)]
fn preview(key: &str, art: Artwork, sizes: [usize; 4]) {
    let mark = mark().unwrap();
    // Optional development proof of the real renderer. No desktop pixels.
    if let Some(path) = std::env::var_os(key) {
        let mut rgb = Vec::new();
        for bg in [mark.paper, mark.ink] {
            let mut panel = bg.repeat(480 * 126);
            for (cx, n) in [60usize, 170, 280, 405].into_iter().zip(sizes) {
                let mut buf = vec![0; n * n * 4];
                assert!(render(art, &mut buf, n));
                for (i, p) in buf.chunks_exact(4).enumerate() {
                    let idx = ((63 + i / n - n / 2) * 480 + cx + i % n - n / 2) * 3;
                    for c in 0..3 {
                        panel[idx + c] =
                            p[c].saturating_add(((255 - p[3] as u32) * bg[c] as u32 / 255) as u8);
                    }
                }
            }
            for p in panel.chunks_exact(3) {
                rgb.extend([p[2], p[1], p[0]]);
            }
        }
        std::fs::write(path, super::encode_png_rgb(480, 252, &rgb).unwrap()).unwrap();
    }
}
