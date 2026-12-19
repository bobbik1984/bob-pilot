"""Unit tests for DesktopActuator (DPI mapping, Bezier glide, takeover/Esc/focus/elevation abort)."""

from __future__ import annotations

import unittest

from bob_pilot.executor.desktop_actuator import (
    DesktopActuator,
    compute_bezier_points,
    norm_to_screen_pixel,
)
from bob_pilot.host.safety import ForegroundWindowInfo, KillSwitch


def _fg(hwnd: int = 100, *, is_elevated: bool = False) -> ForegroundWindowInfo:
    return ForegroundWindowInfo(hwnd=hwnd, pid=1234, process_name="Weixin.exe", is_elevated=is_elevated)


class DesktopActuatorTests(unittest.TestCase):
    def test_norm_to_screen_pixel_clamps_and_maps(self) -> None:
        rect = (100, 200, 1100, 1000)
        self.assertEqual(norm_to_screen_pixel(rect, 500, 500), (600, 600))
        self.assertEqual(norm_to_screen_pixel(rect, -50, 1500), (101, 999))
        self.assertEqual(norm_to_screen_pixel(rect, 0, 0), (101, 201))
        self.assertEqual(norm_to_screen_pixel(rect, 1000, 1000), (1099, 999))

    def test_compute_bezier_points_exact_end(self) -> None:
        pts = compute_bezier_points(10, 20, 500, 400, steps=12)
        self.assertEqual(len(pts), 12)
        self.assertEqual(pts[-1], (500, 400))

    def test_move_and_click_normal_and_double(self) -> None:
        moves: list[tuple[int, int]] = []
        clicks: list[bool] = []
        halos: list[tuple[int, int]] = []
        cur = [50, 50]

        def _move(x: int, y: int) -> None:
            moves.append((x, y))
            cur[0], cur[1] = x, y

        act = DesktopActuator(
            KillSwitch(),
            get_cursor_pos=lambda: (cur[0], cur[1]),
            send_mouse_move=_move,
            send_mouse_click=clicks.append,
            spawn_halo=lambda x, y: halos.append((x, y)),
            foreground_probe=lambda: _fg(100),
            is_escape_pressed=lambda: False,
            sleep_fn=lambda _s: None,
        )
        res = act.move_and_click(100, (0, 0, 1000, 1000), 700, 300, double_click=True, steps=8)
        self.assertTrue(res["ok"])
        self.assertEqual(res["clicked_px"], [700, 300])
        self.assertEqual(len(moves), 8)
        self.assertEqual(halos, [(700, 300)])
        self.assertEqual(clicks, [True])

    def test_human_mouse_takeover_aborts_without_clicking(self) -> None:
        clicks: list[bool] = []
        step_counter = [0]
        cur = [50, 50]

        def _move(x: int, y: int) -> None:
            cur[0], cur[1] = x, y

        def _pos() -> tuple[int, int]:
            step_counter[0] += 1
            if step_counter[0] >= 4:
                # Simulate user yanking mouse away by > 45px.
                return cur[0] + 120, cur[1] + 90
            return cur[0], cur[1]

        act = DesktopActuator(
            KillSwitch(),
            get_cursor_pos=_pos,
            send_mouse_move=_move,
            send_mouse_click=clicks.append,
            spawn_halo=lambda _x, _y: None,
            foreground_probe=lambda: _fg(100),
            is_escape_pressed=lambda: False,
            sleep_fn=lambda _s: None,
        )
        res = act.move_and_click(100, (0, 0, 1000, 1000), 800, 800, steps=10)
        self.assertFalse(res["ok"])
        self.assertEqual(res["status"], "human_takeover_abort")
        self.assertEqual(clicks, [])

    def test_escape_key_aborts_without_clicking(self) -> None:
        clicks: list[bool] = []
        act = DesktopActuator(
            KillSwitch(),
            get_cursor_pos=lambda: (0, 0),
            send_mouse_move=lambda _x, _y: None,
            send_mouse_click=clicks.append,
            foreground_probe=lambda: _fg(100),
            is_escape_pressed=lambda: True,
            sleep_fn=lambda _s: None,
        )
        res = act.move_and_click(100, (0, 0, 1000, 1000), 500, 500)
        self.assertFalse(res["ok"])
        self.assertEqual(res["status"], "human_takeover_abort")
        self.assertEqual(clicks, [])

    def test_focus_loss_and_elevated_window_abort_without_clicking(self) -> None:
        clicks: list[bool] = []
        act_lost = DesktopActuator(
            KillSwitch(),
            send_mouse_click=clicks.append,
            foreground_probe=lambda: _fg(999),
            sleep_fn=lambda _s: None,
        )
        r1 = act_lost.move_and_click(100, (0, 0, 1000, 1000), 500, 500)
        self.assertFalse(r1["ok"])
        self.assertEqual(r1["status"], "focus_lost")

        act_elev = DesktopActuator(
            KillSwitch(),
            send_mouse_click=clicks.append,
            foreground_probe=lambda: _fg(100, is_elevated=True),
            sleep_fn=lambda _s: None,
        )
        r2 = act_elev.move_and_click(100, (0, 0, 1000, 1000), 500, 500)
        self.assertFalse(r2["ok"])
        self.assertEqual(r2["status"], "elevated_window")
        self.assertEqual(clicks, [])

    def test_press_escape_normal_and_kill_switch_blocked(self) -> None:
        sent: list[str] = []
        ks = KillSwitch()
        act = DesktopActuator(
            ks,
            send_escape_key=lambda: sent.append("esc"),
            foreground_probe=lambda: _fg(100),
        )
        r_ok = act.press_escape(target_hwnd=100)
        self.assertTrue(r_ok["ok"])
        self.assertEqual(sent, ["esc"])

        ks.trigger("stop")
        r_stop = act.press_escape()
        self.assertFalse(r_stop["ok"])
        self.assertEqual(r_stop["status"], "emergency_stopped")
        self.assertEqual(sent, ["esc"])

    def test_click_fires_before_halo_and_supports_right_button(self) -> None:
        order: list[str] = []
        btn_calls: list[tuple[str, bool]] = []
        cur = [0, 0]

        def _move(x: int, y: int) -> None:
            cur[0], cur[1] = x, y

        act = DesktopActuator(
            KillSwitch(),
            get_cursor_pos=lambda: (cur[0], cur[1]),
            send_mouse_move=_move,
            send_mouse_button=lambda b, dbl: (order.append("click"), btn_calls.append((b, dbl))),
            spawn_halo=lambda _x, _y: order.append("halo"),
            foreground_probe=lambda: _fg(100),
            is_escape_pressed=lambda: False,
            sleep_fn=lambda _s: None,
        )
        res = act.move_and_click(100, (0, 0, 1000, 1000), 400, 300, button="right", steps=4)
        self.assertTrue(res["ok"])
        self.assertEqual(res["button"], "right")
        self.assertEqual(order, ["click", "halo"])
        self.assertEqual(btn_calls, [("right", False)])

    def test_drag_between_presses_and_releases(self) -> None:
        events: list[str] = []
        act = DesktopActuator(
            KillSwitch(),
            get_cursor_pos=lambda: (100, 100),
            send_mouse_move=lambda _x, _y: None,
            send_mouse_down=lambda b: events.append(f"down:{b}"),
            send_mouse_up=lambda b: events.append(f"up:{b}"),
            foreground_probe=lambda: _fg(100),
            is_escape_pressed=lambda: False,
            sleep_fn=lambda _s: None,
        )
        res = act.drag_between(100, (0, 0, 1000, 1000), 100, 100, 500, 500, animate=False)
        self.assertTrue(res["ok"])
        self.assertEqual(events, ["down:left", "up:left"])

    def test_type_text_and_hotkey_safety(self) -> None:
        typed: list[str] = []
        hotkeys: list[list[int]] = []
        act = DesktopActuator(
            KillSwitch(),
            send_unicode_text=typed.append,
            send_hotkey=hotkeys.append,
            foreground_probe=lambda: _fg(100),
            is_escape_pressed=lambda: False,
            sleep_fn=lambda _s: None,
        )
        r_type = act.type_text("桌面壁纸", target_hwnd=100, press_enter=True)
        self.assertTrue(r_type["ok"])
        self.assertEqual(typed, ["桌面壁纸"])
        self.assertEqual(hotkeys, [[0x0D]])

        r_ok = act.press_hotkey(["win", "i"], target_hwnd=100)
        self.assertTrue(r_ok["ok"])
        self.assertEqual(r_ok["keys"], ["win", "i"])

        for bad in (["ctrl", "alt", "delete"], ["win", "r"], ["alt", "f4"], ["shift", "delete"]):
            with self.subTest(combo=bad):
                r_bad = act.press_hotkey(bad, target_hwnd=100)
                self.assertFalse(r_bad["ok"])
                self.assertEqual(r_bad["status"], "denied")


if __name__ == "__main__":
    unittest.main()
