"""Skydive-style visible animated DOM cursor overlay for Playwright pages.

Purely visual (`pointer-events: none`) so users can watch smooth Bezier cursor
glides, fading trails, soft target highlights, click ripples, and scroll hints
while keeping web execution 100% policy-gated and non-intrusive.
"""

from __future__ import annotations

import time
from typing import Any

_ENSURE_OVERLAY_JS = """
() => {
  if (document.getElementById('bob-pilot-cursor-layer')) return true;
  const host = document.body || document.documentElement;
  if (!host) return false;

  const layer = document.createElement('div');
  layer.id = 'bob-pilot-cursor-layer';
  layer.style.cssText = [
    'position: fixed',
    'inset: 0',
    'pointer-events: none',
    'z-index: 2147483647',
    'overflow: hidden',
  ].join(';');

  const highlight = document.createElement('div');
  highlight.id = 'bob-pilot-target-box';
  highlight.style.cssText = [
    'position: fixed',
    'border: 2px solid rgba(37, 99, 235, 0.85)',
    'background: rgba(37, 99, 235, 0.12)',
    'border-radius: 6px',
    'opacity: 0',
    'transition: opacity 120ms ease',
    'pointer-events: none',
  ].join(';');
  layer.appendChild(highlight);

  const ripple = document.createElement('div');
  ripple.id = 'bob-pilot-click-ripple';
  ripple.style.cssText = [
    'position: fixed',
    'width: 14px',
    'height: 14px',
    'margin-left: -7px',
    'margin-top: -7px',
    'border-radius: 50%',
    'border: 2.5px solid #2563eb',
    'background: rgba(96, 165, 250, 0.25)',
    'opacity: 0',
    'transform: scale(0.4)',
    'pointer-events: none',
  ].join(';');
  layer.appendChild(ripple);

  const trailCount = 8;
  for (let i = 0; i < trailCount; i++) {
    const dot = document.createElement('div');
    dot.className = 'bob-pilot-trail-dot';
    dot.style.cssText = [
      'position: fixed',
      'width: 6px',
      'height: 6px',
      'margin-left: -3px',
      'margin-top: -3px',
      'border-radius: 50%',
      'background: rgba(56, 189, 248, 0.75)',
      'opacity: 0',
      'pointer-events: none',
      'transition: opacity 220ms ease',
    ].join(';');
    layer.appendChild(dot);
  }

  const cursor = document.createElement('div');
  cursor.id = 'bob-pilot-cursor-pointer';
  cursor.style.cssText = [
    'position: fixed',
    'left: 120px',
    'top: 120px',
    'display: flex',
    'align-items: flex-start',
    'gap: 4px',
    'pointer-events: none',
    'filter: drop-shadow(0 2px 6px rgba(15, 23, 42, 0.35))',
  ].join(';');

  const svgNS = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(svgNS, 'svg');
  svg.setAttribute('width', '22');
  svg.setAttribute('height', '22');
  svg.setAttribute('viewBox', '0 0 24 24');
  const path = document.createElementNS(svgNS, 'path');
  path.setAttribute('d', 'M4 2L20 11.5L12.5 13.5L9.5 21L4 2Z');
  path.setAttribute('fill', '#2563eb');
  path.setAttribute('stroke', '#ffffff');
  path.setAttribute('stroke-width', '1.8');
  path.setAttribute('stroke-linejoin', 'round');
  svg.appendChild(path);
  cursor.appendChild(svg);

  const badge = document.createElement('span');
  badge.id = 'bob-pilot-cursor-badge';
  badge.textContent = 'BobPilot';
  badge.style.cssText = [
    'margin-top: 12px',
    'padding: 2px 6px',
    'border-radius: 999px',
    'background: rgba(37, 99, 235, 0.92)',
    'color: #ffffff',
    'font: 600 10px/1.2 -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif',
    'letter-spacing: 0.2px',
    'white-space: nowrap',
  ].join(';');
  cursor.appendChild(badge);

  layer.appendChild(cursor);
  host.appendChild(layer);
  return true;
}
"""

_MOVE_JS = """
([x, y, trailIdx]) => {
  const cursor = document.getElementById('bob-pilot-cursor-pointer');
  if (cursor) {
    cursor.style.left = `${x}px`;
    cursor.style.top = `${y}px`;
  }
  const dots = document.querySelectorAll('.bob-pilot-trail-dot');
  if (dots.length && trailIdx >= 0) {
    const dot = dots[trailIdx % dots.length];
    dot.style.left = `${x}px`;
    dot.style.top = `${y}px`;
    dot.style.opacity = '0.75';
    requestAnimationFrame(() => {
      dot.style.opacity = '0';
    });
  }
}
"""

_HIGHLIGHT_AND_RIPPLE_JS = """
([bx, by, bw, bh, cx, cy]) => {
  const box = document.getElementById('bob-pilot-target-box');
  if (box) {
    box.style.left = `${bx - 2}px`;
    box.style.top = `${by - 2}px`;
    box.style.width = `${bw + 4}px`;
    box.style.height = `${bh + 4}px`;
    box.style.opacity = '1';
    setTimeout(() => { box.style.opacity = '0'; }, 420);
  }
  const ripple = document.getElementById('bob-pilot-click-ripple');
  if (ripple) {
    ripple.style.transition = 'none';
    ripple.style.left = `${cx}px`;
    ripple.style.top = `${cy}px`;
    ripple.style.opacity = '0.95';
    ripple.style.transform = 'scale(0.4)';
    requestAnimationFrame(() => {
      ripple.style.transition = 'transform 320ms ease-out, opacity 340ms ease-out';
      ripple.style.transform = 'scale(3.4)';
      ripple.style.opacity = '0';
    });
  }
}
"""

_SET_BADGE_JS = """
(label) => {
  const badge = document.getElementById('bob-pilot-cursor-badge');
  if (badge) badge.textContent = label;
}
"""


def _quadratic_bezier(
    sx: float,
    sy: float,
    cx: float,
    cy: float,
    tx: float,
    ty: float,
    t: float,
) -> tuple[float, float]:
    inv = 1.0 - t
    x = inv * inv * sx + 2.0 * inv * t * cx + t * t * tx
    y = inv * inv * sy + 2.0 * inv * t * cy + t * t * ty
    return x, y


class VisualCursorController:
    """Animates a visible cursor overlay on Playwright pages before clicks and scrolls."""

    def __init__(self, *, default_pos: tuple[float, float] = (120.0, 120.0)) -> None:
        self._default_pos = default_pos
        self._positions: dict[int, tuple[float, float]] = {}

    def _safe_eval(self, page: Any, script: str, arg: Any = None) -> None:
        try:
            if arg is None:
                page.evaluate(script)
            else:
                page.evaluate(script, arg)
        except Exception:
            pass

    def _ensure(self, page: Any) -> None:
        self._safe_eval(page, _ENSURE_OVERLAY_JS)

    def move_and_click(
        self,
        page: Any,
        locator: Any,
        *,
        animate: bool = True,
        steps: int = 14,
        click_timeout_ms: int = 5000,
    ) -> None:
        """Scroll target into view, glide visible cursor along Bezier curve, ripple, and click."""
        try:
            locator.scroll_into_view_if_needed(timeout=4000)
        except Exception:
            pass

        self._ensure(page)
        box = None
        try:
            box = locator.bounding_box()
        except Exception:
            box = None

        if box and box.get("width", 0) > 0 and box.get("height", 0) > 0:
            tx = float(box["x"]) + float(box["width"]) / 2.0
            ty = float(box["y"]) + float(box["height"]) / 2.0
            key = id(page)
            sx, sy = self._positions.get(key, self._default_pos)

            if animate:
                # Subtle curve offset perpendicular-ish to straight line for human-like glide.
                dx, dy = tx - sx, ty - sy
                cx = (sx + tx) / 2.0 - dy * 0.14
                cy = (sy + ty) / 2.0 + dx * 0.08
                step_count = max(4, int(steps))
                for i in range(1, step_count + 1):
                    t = i / step_count
                    # Ease-out cubic feel.
                    eased = 1.0 - (1.0 - t) ** 3
                    px, py = _quadratic_bezier(sx, sy, cx, cy, tx, ty, eased)
                    try:
                        page.mouse.move(px, py)
                    except Exception:
                        pass
                    self._safe_eval(page, _MOVE_JS, [px, py, i])
                    time.sleep(0.022)
                self._safe_eval(
                    page,
                    _HIGHLIGHT_AND_RIPPLE_JS,
                    [float(box["x"]), float(box["y"]), float(box["width"]), float(box["height"]), tx, ty],
                )
                time.sleep(0.08)
            else:
                self._safe_eval(page, _MOVE_JS, [tx, ty, -1])

            self._positions[key] = (tx, ty)

        locator.click(timeout=click_timeout_ms)

    def smooth_scroll(
        self,
        page: Any,
        dy: int,
        *,
        animate: bool = True,
        steps: int = 6,
    ) -> None:
        """Scroll visibly in smooth wheel increments with a deterministic scrollBy fallback."""
        total = int(dy)
        try:
            before_y = float(page.evaluate("() => window.scrollY || document.documentElement.scrollTop || 0") or 0)
        except Exception:
            before_y = 0.0

        if not animate or abs(total) < 60:
            page.mouse.wheel(0, total)
            try:
                page.wait_for_timeout(80)
            except Exception:
                pass
        else:
            self._ensure(page)
            arrow = "↓" if total > 0 else "↑"
            self._safe_eval(page, _SET_BADGE_JS, f"BobPilot {arrow}")
            step_count = max(2, int(steps))
            sent = 0
            for i in range(1, step_count + 1):
                target = round(total * (i / step_count))
                delta = target - sent
                sent = target
                if delta != 0:
                    page.mouse.wheel(0, delta)
                time.sleep(0.045)
            self._safe_eval(page, _SET_BADGE_JS, "BobPilot")

        if total != 0:
            try:
                after_y = float(page.evaluate("() => window.scrollY || document.documentElement.scrollTop || 0") or 0)
                if abs(after_y - before_y) < 1.0:
                    page.evaluate("(d) => window.scrollBy(0, d)", total)
            except Exception:
                pass
