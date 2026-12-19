"""Unit tests for CPU desktop vision helpers: downscaling, diff gate, SoM overlay, and OCR contract."""

from __future__ import annotations

import io
import unittest

from PIL import Image

from bob_pilot.perception.desktop_vision import (
    DetectedBox,
    FrameDiffTracker,
    OcrResult,
    downscale_image,
    extract_ocr_text_winrt,
    hamming_distance_hex,
    render_som_overlay,
)


class DesktopVisionTests(unittest.TestCase):
    def test_downscale_image_caps_long_edge(self) -> None:
        img = Image.new("RGB", (2560, 1440), color=(20, 40, 60))
        scaled = downscale_image(img, max_long_edge=1280)
        self.assertEqual(scaled.size, (1280, 720))

    def test_frame_diff_tracker_skips_unchanged_frames(self) -> None:
        tracker = FrameDiffTracker(threshold=3)
        r1 = tracker.check("0000000000000000")
        self.assertTrue(r1.changed)
        r2 = tracker.check("0000000000000001")  # Hamming distance = 1
        self.assertFalse(r2.changed)
        self.assertEqual(hamming_distance_hex("0000000000000000", "0000000000000001"), 1)
        r3 = tracker.check("000000000000ffff")  # Hamming distance = 16
        self.assertTrue(r3.changed)

    def test_render_som_overlay_produces_valid_png(self) -> None:
        img = Image.new("RGB", (320, 200), color=(255, 255, 255))
        buf = io.BytesIO()
        img.save(buf, format="PNG")
        out = render_som_overlay(buf.getvalue(), [DetectedBox(box_id=1, x=20, y=30, w=80, h=30, label="OK")])
        self.assertTrue(out.startswith(b"\x89PNG"))
        parsed = Image.open(io.BytesIO(out))
        self.assertEqual(parsed.size, (320, 200))

    def test_extract_ocr_text_winrt_injectable_runner(self) -> None:
        res = extract_ocr_text_winrt(
            b"\x89PNG-fake",
            runner=lambda _p: OcrResult(ok=True, text="Hello BobPilot", engine="winrt", message="ok"),
        )
        self.assertTrue(res.ok)
        self.assertEqual(res.text, "Hello BobPilot")

    def test_extract_ocr_empty_bytes(self) -> None:
        res = extract_ocr_text_winrt(b"")
        self.assertFalse(res.ok)


if __name__ == "__main__":
    unittest.main()
