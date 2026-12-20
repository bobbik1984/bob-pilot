"""Unit tests for HUD window preference clamping and screen-bounds geometry math."""

from __future__ import annotations

import unittest

from bob_pilot.ui.hud_window import COMPACT_HEIGHT, clamp_prefs, compute_clamped_geometry


class HudWindowTests(unittest.TestCase):
    def test_clamp_prefs_bounds_and_defaults(self) -> None:
        p_def = clamp_prefs(None)
        self.assertEqual(p_def.theme, "auto")
        self.assertEqual(p_def.lang, "zh")

        p_bad = clamp_prefs({"width": 50, "expanded_height": 9999, "theme": "neon", "lang": "jp", "x": "oops", "y": 120})
        self.assertEqual(p_bad.width, 340)
        self.assertEqual(p_bad.expanded_height, 720)
        self.assertEqual(p_bad.theme, "auto")
        self.assertEqual(p_bad.lang, "zh")
        self.assertIsNone(p_bad.x)
        self.assertEqual(p_bad.y, 120)

    def test_stealth_hud_for_capture_noop_without_hwnd(self) -> None:
        from bob_pilot.ui.hud_window import stealth_hud_for_capture

        entered = False
        with stealth_hud_for_capture():
            entered = True
        self.assertTrue(entered)

    def test_compute_clamped_geometry_nudges_up_near_bottom(self) -> None:
        # Positioned near bottom-right: expanding from compact to 440px must stay inside screen.
        nx, ny, nw, nh = compute_clamped_geometry(1600, 900, 440, 440, 1920, 1080, margin=16)
        self.assertEqual(nw, 440)
        self.assertEqual(nh, 440)
        self.assertEqual(nx, 1920 - 440 - 16)
        self.assertEqual(ny, 1080 - 440 - 16)

        # Default None placement stays valid and inside screen.
        dx, dy, dw, dh = compute_clamped_geometry(None, None, 440, COMPACT_HEIGHT, 1920, 1080)
        self.assertGreaterEqual(dx, 16)
        self.assertGreaterEqual(dy, 16)
        self.assertLessEqual(dx + dw, 1920 - 16)
        self.assertLessEqual(dy + dh, 1080 - 16)

    def test_4k_150_dpi_stale_physical_coords_pull_back_into_logical_screen(self) -> None:
        # On 4K 150% Windows, logical screen is 2560x1440; stale physical (3364, 1912) must clamp inside.
        nx, ny, nw, nh = compute_clamped_geometry(3364, 1912, 440, COMPACT_HEIGHT, 2560, 1440, margin=16)
        self.assertLessEqual(nx + nw, 2560 - 16)
        self.assertLessEqual(ny + nh, 1440 - 16)
        self.assertGreaterEqual(nx, 16)
        self.assertGreaterEqual(ny, 16)

    def test_logical_screen_size_matches_win32_dpi_scaling(self) -> None:
        import ctypes
        import sys

        from bob_pilot.ui.hud_window import _get_logical_screen_size

        lw, lh = _get_logical_screen_size()
        self.assertGreaterEqual(lw, 400)
        self.assertGreaterEqual(lh, 300)
        if sys.platform == "win32":
            user32 = ctypes.windll.user32
            phys_w = int(user32.GetSystemMetrics(0) or 1920)
            dpi = int(user32.GetDpiForSystem() or 96)
            scale = max(1.0, dpi / 96.0)
            expected_w = int(round(phys_w / scale))
            self.assertEqual(lw, expected_w)

    def test_bridge_probe_backdrop_luma_returns_valid_dict(self) -> None:
        from bob_pilot.ui.hud_window import HudWindowBridge

        bridge = HudWindowBridge(
            prefs_getter=lambda: {},
            prefs_saver=lambda _p: None,
            open_full_fn=lambda: None,
            open_settings_fn=lambda: None,
        )
        res = bridge.probe_backdrop_luma()
        self.assertIsInstance(res, dict)
        self.assertIn("ok", res)
        self.assertIn("luma", res)
        self.assertIn("suggested_theme", res)

    def test_bridge_probe_backdrop_luma_is_non_blocking(self) -> None:
        import time
        from unittest.mock import patch

        from bob_pilot.ui.hud_window import HudWindowBridge

        bridge = HudWindowBridge(
            prefs_getter=lambda: {},
            prefs_saver=lambda _p: None,
            open_full_fn=lambda: None,
        )
        with patch("bob_pilot.ui.hud_window.sample_backdrop_luma", side_effect=AssertionError("must not block")):
            t0 = time.monotonic()
            res = bridge.probe_backdrop_luma()
            elapsed_ms = (time.monotonic() - t0) * 1000.0
        self.assertLess(elapsed_ms, 50.0)
        self.assertFalse(res["ok"])

    def test_bridge_schedule_save_geometry_debounces(self) -> None:
        import time

        from bob_pilot.ui.hud_window import HudWindowBridge

        saved: list[dict] = []
        bridge = HudWindowBridge(
            prefs_getter=lambda: {},
            prefs_saver=saved.append,
            open_full_fn=lambda: None,
        )
        bridge.schedule_save_geometry(x=100, y=100, delay_s=0.06)
        bridge.schedule_save_geometry(x=120, y=110, delay_s=0.06)
        bridge.schedule_save_geometry(x=150, y=130, delay_s=0.06)
        time.sleep(0.16)
        self.assertEqual(len(saved), 1)
        self.assertEqual(saved[0], {"x": 150, "y": 130})

    def test_hud_html_no_luma_polling_or_native_tooltip_or_stale_popover(self) -> None:
        from pathlib import Path

        hud_html = (Path(__file__).resolve().parents[1] / "src/bob_pilot/ui/static/hud.html").read_text(
            encoding="utf-8"
        )
        self.assertNotIn("setInterval(() => { if (!document.hidden && themeChoice === \"auto\") syncBackdropTheme()", hud_html)
        self.assertNotIn('mouseenter", () => { syncBackdropTheme(); }', hud_html)
        self.assertNotIn('title="BobPilot"', hud_html)
        self.assertIn('aria-label="BobPilot"', hud_html)
        self.assertNotIn("modePopover", hud_html)
        self.assertIn("lumaInFlight", hud_html)

    def test_hud_single_pill_merges_working_status_and_cancel(self) -> None:
        from pathlib import Path

        hud_html = (Path(__file__).resolve().parents[1] / "src/bob_pilot/ui/static/hud.html").read_text(
            encoding="utf-8"
        )
        self.assertNotIn('id="workingBar"', hud_html)
        self.assertNotIn(".working-bar", hud_html)
        self.assertIn('id="inputDock"', hud_html)
        self.assertIn("activeRequestSeq", hud_html)
        self.assertIn("syncInputDockButtons", hud_html)


if __name__ == "__main__":
    unittest.main()
