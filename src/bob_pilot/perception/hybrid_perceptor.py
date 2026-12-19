"""Hybrid web perceptor: compressed interactive AXTree/SoM, password masking, on-demand ROI crop."""

from __future__ import annotations

from collections import deque
from dataclasses import dataclass, field
from typing import Any

# Extracted inside the page in a single fast evaluate() call.
_EXTRACT_JS = """
(maxElements) => {
  const selectors = [
    'a[href]', 'button', 'input', 'textarea', 'select',
    '[role="button"]', '[role="link"]', '[role="textbox"]',
    '[role="checkbox"]', '[role="radio"]', '[role="tab"]', '[role="menuitem"]'
  ].join(',');

  const captchaMarkers = /captcha|recaptcha|hcaptcha|turnstile|验证码|安全验证/i;
  const bodyTextAll = (document.body && document.body.innerText) ? document.body.innerText : '';
  const mainNode = document.querySelector('article, main, [role="main"], [data-testid="article"], .index-module_articleWrap, .article-content');
  const mainText = (mainNode && mainNode.innerText) ? mainNode.innerText.replace(/\\s+/g, ' ').trim() : '';
  const primarySummary = mainText.length >= 80 ? mainText : bodyTextAll.replace(/\\s+/g, ' ').trim();
  const captchaDetected = captchaMarkers.test(bodyTextAll) ||
    Boolean(document.querySelector('iframe[src*="captcha"], iframe[src*="turnstile"], .g-recaptcha, .h-captcha'));

  document.querySelectorAll('[data-bob-som-id]').forEach((n) => n.removeAttribute('data-bob-som-id'));

  const nodes = Array.from(document.querySelectorAll(selectors));
  const vw = window.innerWidth || 1280;
  const vh = window.innerHeight || 800;
  const inViewport = [];
  const outOfViewport = [];

  for (const el of nodes) {
    const rect = el.getBoundingClientRect();
    if (rect.width < 2 || rect.height < 2) continue;
    const style = window.getComputedStyle(el);
    if (style.display === 'none' || style.visibility === 'hidden' || Number(style.opacity) === 0) continue;
    const isVisibleInView = rect.bottom >= 0 && rect.top <= vh && rect.right >= 0 && rect.left <= vw;
    if (isVisibleInView) {
      inViewport.push({ el, rect });
    } else {
      outOfViewport.push({ el, rect });
    }
  }

  const ordered = [...inViewport, ...outOfViewport];
  const elements = [];
  let hasPasswordField = false;

  for (const item of ordered) {
    if (elements.length >= maxElements) break;
    const el = item.el;
    const rect = item.rect;

    const tag = el.tagName.toLowerCase();
    const inputType = (el.getAttribute('type') || '').toLowerCase();
    const autoComplete = (el.getAttribute('autocomplete') || '').toLowerCase();
    const isPassword = (tag === 'input' && inputType === 'password') || autoComplete.includes('password');
    if (isPassword) hasPasswordField = true;

    const role = el.getAttribute('role') || (tag === 'a' ? 'link' : tag === 'input' ? (inputType || 'textbox') : tag);
    let label = (
      el.getAttribute('aria-label') ||
      el.getAttribute('placeholder') ||
      (el.labels && el.labels[0] ? el.labels[0].innerText : '') ||
      el.innerText ||
      el.getAttribute('title') ||
      el.getAttribute('name') ||
      ''
    ).replace(/\\s+/g, ' ').trim().slice(0, 80);

    let valuePreview = '';
    if (isPassword) {
      valuePreview = '[REDACTED_PASSWORD]';
    } else if (tag === 'input' || tag === 'textarea' || tag === 'select') {
      valuePreview = String(el.value || '').slice(0, 60);
    }

    const somId = elements.length + 1;
    el.setAttribute('data-bob-som-id', String(somId));

    elements.push({
      som_id: somId,
      tag,
      role,
      label,
      value: valuePreview,
      is_password: isPassword,
      href: tag === 'a' ? (el.getAttribute('href') || '').slice(0, 120) : '',
      bbox: {
        x: Math.round(rect.x),
        y: Math.round(rect.y),
        w: Math.round(rect.width),
        h: Math.round(rect.height)
      }
    });
  }

  return {
    url: location.href,
    title: document.title || '',
    has_password_field: hasPasswordField,
    captcha_detected: captchaDetected,
    scroll_y: Math.round(window.scrollY || 0),
    scroll_height: Math.round((document.documentElement && document.documentElement.scrollHeight) || 0),
    viewport_height: Math.round(vh),
    text_summary: primarySummary.slice(0, 2600),
    elements
  };
}
"""


@dataclass(frozen=True)
class SomElement:
    """Compact interactive element labeled with a Set-of-Mark ID."""

    som_id: int
    tag: str
    role: str
    label: str
    value: str
    is_password: bool
    href: str
    bbox: dict[str, int]


@dataclass(frozen=True)
class PageSnapshot:
    """Token-budgeted page representation (< 2k tokens)."""

    url: str
    title: str
    text_summary: str
    elements: list[SomElement] = field(default_factory=list)
    has_password_field: bool = False
    captcha_detected: bool = False
    truncated: bool = False
    scroll_y: int = 0
    scroll_height: int = 0
    viewport_height: int = 0

    def find_element(self, som_id: int) -> SomElement | None:
        for el in self.elements:
            if el.som_id == som_id:
                return el
        return None

    def to_compact_text(self, max_chars: int = 6000) -> str:
        lines = [
            f"URL: {self.url}",
            f"TITLE: {self.title}",
        ]
        if self.scroll_height > 0:
            lines.append(f"SCROLL: y={self.scroll_y} / {self.scroll_height} (viewport={self.viewport_height})")
        if self.has_password_field:
            lines.append("FLAG: password_field_present (values redacted)")
        if self.captcha_detected:
            lines.append("FLAG: captcha_detected (pause_for_human)")
        lines.append("ELEMENTS:")
        for el in self.elements:
            val = f" val={el.value!r}" if el.value else ""
            lbl = el.label or "(unlabeled)"
            lines.append(f"  [{el.som_id}] {el.role}: {lbl}{val}")
        if self.text_summary:
            lines.append(f"TEXT: {self.text_summary[:2200]}")
        joined = "\n".join(lines)
        return joined[:max_chars]

    def to_dict(self) -> dict[str, Any]:
        return {
            "url": self.url,
            "title": self.title,
            "has_password_field": self.has_password_field,
            "captcha_detected": self.captcha_detected,
            "truncated": self.truncated,
            "scroll_y": self.scroll_y,
            "scroll_height": self.scroll_height,
            "viewport_height": self.viewport_height,
            "text_summary": self.text_summary,
            "elements": [
                {
                    "som_id": el.som_id,
                    "tag": el.tag,
                    "role": el.role,
                    "label": el.label,
                    "value": el.value,
                    "is_password": el.is_password,
                    "href": el.href,
                    "bbox": el.bbox,
                }
                for el in self.elements
            ],
        }


def extract_page_snapshot(
    page: Any,
    *,
    max_elements: int = 60,
    max_chars: int = 6000,
) -> PageSnapshot:
    """Extract a compressed interactive AXTree/SoM snapshot with password redaction."""
    raw = page.evaluate(_EXTRACT_JS, max_elements)
    elements: list[SomElement] = []
    for item in raw.get("elements", []):
        is_pw = bool(item.get("is_password", False))
        elements.append(
            SomElement(
                som_id=int(item["som_id"]),
                tag=str(item.get("tag", "")),
                role=str(item.get("role", "")),
                label=str(item.get("label", "")),
                value="[REDACTED_PASSWORD]" if is_pw else str(item.get("value", "")),
                is_password=is_pw,
                href=str(item.get("href", "")),
                bbox=dict(item.get("bbox", {})),
            )
        )

    scroll_y = int(raw.get("scroll_y", 0) or 0)
    scroll_height = int(raw.get("scroll_height", 0) or 0)
    viewport_height = int(raw.get("viewport_height", 0) or 0)
    snap = PageSnapshot(
        url=str(raw.get("url", "")),
        title=str(raw.get("title", "")),
        text_summary=str(raw.get("text_summary", ""))[:2600],
        elements=elements,
        has_password_field=bool(raw.get("has_password_field", False)),
        captcha_detected=bool(raw.get("captcha_detected", False)),
        truncated=False,
        scroll_y=scroll_y,
        scroll_height=scroll_height,
        viewport_height=viewport_height,
    )
    if len(snap.to_compact_text(max_chars=max_chars + 1)) > max_chars:
        # Trim elements conservatively to stay strictly inside token budget.
        trimmed = list(elements)
        while trimmed and len(
            PageSnapshot(
                url=snap.url,
                title=snap.title,
                text_summary=snap.text_summary[:800],
                elements=trimmed,
                has_password_field=snap.has_password_field,
                captcha_detected=snap.captcha_detected,
                truncated=True,
                scroll_y=scroll_y,
                scroll_height=scroll_height,
                viewport_height=viewport_height,
            ).to_compact_text(max_chars=max_chars + 1)
        ) > max_chars:
            trimmed.pop()
        return PageSnapshot(
            url=snap.url,
            title=snap.title,
            text_summary=snap.text_summary[:800],
            elements=trimmed,
            has_password_field=snap.has_password_field,
            captcha_detected=snap.captcha_detected,
            truncated=True,
            scroll_y=scroll_y,
            scroll_height=scroll_height,
            viewport_height=viewport_height,
        )
    return snap


def capture_roi_crop(page: Any, *, som_id: int | None = None, bbox: dict[str, int] | None = None) -> bytes:
    """Capture only the target element or bounding region as PNG bytes (never full screen)."""
    if som_id is not None:
        return bytes(page.locator(f'[data-bob-som-id="{int(som_id)}"]').first.screenshot(type="png"))
    if bbox is not None:
        clip = {
            "x": max(0, int(bbox["x"])),
            "y": max(0, int(bbox["y"])),
            "width": max(1, int(bbox["w"])),
            "height": max(1, int(bbox["h"])),
        }
        return bytes(page.screenshot(type="png", clip=clip))
    raise ValueError("Provide either som_id or bbox for ROI capture")


class SlidingScreenshotWindow:
    """Retains only the most recent 1-2 screenshots; older frames become compact text logs."""

    def __init__(self, max_frames: int = 2) -> None:
        if max_frames < 1:
            raise ValueError("max_frames must be >= 1")
        self.max_frames = max_frames
        self._frames: deque[tuple[str, bytes]] = deque()
        self.evicted_logs: list[str] = []

    def push(self, label: str, image_bytes: bytes) -> None:
        self._frames.append((label, image_bytes))
        while len(self._frames) > self.max_frames:
            old_label, _ = self._frames.popleft()
            self.evicted_logs.append(f"[evicted_frame] {old_label}")

    @property
    def active_frames(self) -> list[tuple[str, bytes]]:
        return list(self._frames)
