"""Lightweight CPU/iGPU desktop vision fallback (no local VLM).

Provides:
- Unified region capture (`dxcam` -> `mss` -> `PIL.ImageGrab`) with downscaling to cut vision tokens.
- Perceptual-hash frame diff gate (`FrameDiffTracker`) so static screens spend $0 cloud tokens.
- Optional Windows built-in WinRT CPU OCR helper.
- Set-of-Mark (SoM) numbered bounding-box overlay renderer.
"""

from __future__ import annotations

import hashlib
import io
import subprocess
import sys
import tempfile
import threading
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path
from typing import Any

_DXCAM_LOCK = threading.Lock()
_DXCAM_INSTANCE: Any = None


@dataclass(frozen=True)
class CapturedFrame:
    width: int
    height: int
    png_bytes: bytes
    phash_hex: str
    backend: str


@dataclass(frozen=True)
class FrameDiffResult:
    changed: bool
    hamming_distance: int
    current_hash: str
    previous_hash: str


@dataclass(frozen=True)
class DetectedBox:
    box_id: int
    x: int
    y: int
    w: int
    h: int
    label: str = ""


@dataclass(frozen=True)
class OcrResult:
    ok: bool
    text: str
    engine: str
    message: str = ""


def _compute_phash_hex(img: Any) -> str:
    """Compute perceptual hash (uses imagehash.phash if available, else 8x8 grayscale ahash)."""
    try:
        import imagehash

        return str(imagehash.phash(img))
    except Exception:
        gray = img.convert("L").resize((8, 8))
        pixels = list(gray.getdata())
        if not pixels:
            return hashlib.sha256(b"").hexdigest()[:16]
        avg = sum(pixels) / len(pixels)
        bits = 0
        for p in pixels:
            bits = (bits << 1) | (1 if p >= avg else 0)
        return f"{bits:016x}"


def hamming_distance_hex(hash_a: str, hash_b: str) -> int:
    if not hash_a or not hash_b:
        return 64
    try:
        return bin(int(hash_a, 16) ^ int(hash_b, 16)).count("1")
    except ValueError:
        return 0 if hash_a == hash_b else 64


class FrameDiffTracker:
    """Skips cloud vision inference when consecutive frames are visually unchanged."""

    def __init__(self, threshold: int = 3) -> None:
        self.threshold = int(threshold)
        self.last_hash: str = ""

    def reset(self) -> None:
        self.last_hash = ""

    def check(self, current_hash: str) -> FrameDiffResult:
        if not self.last_hash:
            self.last_hash = current_hash
            return FrameDiffResult(
                changed=True,
                hamming_distance=64,
                current_hash=current_hash,
                previous_hash="",
            )
        dist = hamming_distance_hex(self.last_hash, current_hash)
        changed = dist > self.threshold
        prev = self.last_hash
        if changed:
            self.last_hash = current_hash
        return FrameDiffResult(
            changed=changed,
            hamming_distance=dist,
            current_hash=current_hash,
            previous_hash=prev,
        )


def downscale_image(img: Any, max_long_edge: int = 1280) -> Any:
    """Downscale PIL image preserving aspect ratio (reduces vision tokens)."""
    if max_long_edge <= 0:
        return img
    w, h = img.size
    longest = max(w, h)
    if longest <= max_long_edge:
        return img
    scale = max_long_edge / float(longest)
    new_size = (max(1, int(round(w * scale))), max(1, int(round(h * scale))))
    from PIL import Image

    return img.resize(new_size, Image.Resampling.LANCZOS)


def _grab_pil_image(bbox: tuple[int, int, int, int] | None = None) -> tuple[Any, str]:
    """Capture screen via dxcam -> mss -> PIL.ImageGrab."""
    global _DXCAM_INSTANCE
    # 1. Try dxcam (DXGI Desktop Duplication) reusing a single camera instance.
    if sys.platform == "win32":
        try:
            import dxcam
            from PIL import Image

            with _DXCAM_LOCK:
                if _DXCAM_INSTANCE is None:
                    _DXCAM_INSTANCE = dxcam.create(output_color="RGB")
                cam = _DXCAM_INSTANCE
                if cam is not None:
                    arr = cam.grab(region=bbox) if bbox is not None else cam.grab()
                    if arr is not None:
                        return Image.fromarray(arr), "dxcam"
        except Exception:
            with _DXCAM_LOCK:
                _DXCAM_INSTANCE = None

    # 2. Try mss (fast cross-platform GDI/Desktop capture).
    try:
        import mss
        from PIL import Image

        with mss.mss() as sct:
            if bbox is not None:
                left, top, right, bottom = bbox
                mon = {
                    "left": int(left),
                    "top": int(top),
                    "width": max(1, int(right - left)),
                    "height": max(1, int(bottom - top)),
                }
            else:
                mon = sct.monitors[0]
            raw = sct.grab(mon)
            img = Image.frombytes("RGB", raw.size, raw.bgra, "raw", "BGRX")
            return img, "mss"
    except Exception:
        pass

    # 3. Fallback to PIL ImageGrab.
    from PIL import ImageGrab

    img = ImageGrab.grab(bbox=bbox, all_screens=True).convert("RGB")
    return img, "pil_imagegrab"


def capture_region_png(
    bbox: tuple[int, int, int, int] | None = None,
    *,
    max_long_edge: int = 1280,
) -> CapturedFrame:
    """Capture a region (or virtual screen) into a downscaled PNG + perceptual hash."""
    img, backend = _grab_pil_image(bbox)
    img = downscale_image(img, max_long_edge=max_long_edge)
    phash_hex = _compute_phash_hex(img)
    buf = io.BytesIO()
    img.save(buf, format="PNG")
    return CapturedFrame(
        width=img.width,
        height=img.height,
        png_bytes=buf.getvalue(),
        phash_hex=phash_hex,
        backend=backend,
    )


def render_som_overlay(png_bytes: bytes, boxes: list[DetectedBox]) -> bytes:
    """Draw numbered Set-of-Mark boxes onto a PNG image and return annotated PNG bytes."""
    from PIL import Image, ImageDraw

    img = Image.open(io.BytesIO(png_bytes)).convert("RGB")
    draw = ImageDraw.Draw(img)
    for b in boxes:
        x0, y0 = max(0, int(b.x)), max(0, int(b.y))
        x1, y1 = min(img.width - 1, x0 + max(1, int(b.w))), min(img.height - 1, y0 + max(1, int(b.h)))
        draw.rectangle([x0, y0, x1, y1], outline=(220, 40, 40), width=2)
        tag = f"[{b.box_id}]"
        tag_w = max(22, len(tag) * 7 + 4)
        ty0 = max(0, y0 - 16)
        draw.rectangle([x0, ty0, min(img.width - 1, x0 + tag_w), ty0 + 15], fill=(220, 40, 40))
        draw.text((x0 + 3, ty0 + 2), tag, fill=(255, 255, 255))
    out = io.BytesIO()
    img.save(out, format="PNG")
    return out.getvalue()


def _default_winrt_ocr_runner(image_path: Path) -> OcrResult:
    """Invoke Windows built-in WinRT OCR engine via PowerShell (path passed via env var, no injection)."""
    import os

    ps_script = (
        "$ErrorActionPreference='Stop';"
        "Add-Type -AssemblyName System.Runtime.WindowsRuntime;"
        "[Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime]|Out-Null;"
        "[Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime]|Out-Null;"
        "[Windows.Graphics.Imaging.BitmapDecoder,Windows.Foundation,ContentType=WindowsRuntime]|Out-Null;"
        "[Windows.Globalization.Language,Windows.Globalization,ContentType=WindowsRuntime]|Out-Null;"
        "$asTask=[System.WindowsRuntimeSystemExtensions].GetMethods()|Where-Object{"
        "$_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and "
        "$_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'}|Select-Object -First 1;"
        "function Await($op,$t){$m=$asTask.MakeGenericMethod($t);$task=$m.Invoke($null,@($op));$task.Wait(-1)|Out-Null;$task.Result};"
        "$file=Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($env:BOB_OCR_IMAGE_PATH)) ([Windows.Storage.StorageFile]);"
        "$stream=Await ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream]);"
        "$dec=Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder]);"
        "$bmp=Await ($dec.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap]);"
        "$zh=[Windows.Globalization.Language]::new('zh-Hans-CN');"
        "if([Windows.Media.Ocr.OcrEngine]::IsLanguageSupported($zh)){$eng=[Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage($zh)}"
        "else{$eng=[Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()};"
        "if(-not $eng){throw 'WinRT OcrEngine unavailable'};"
        "$res=Await ($eng.RecognizeAsync($bmp)) ([Windows.Media.Ocr.OcrResult]);"
        "[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false);"
        "Write-Output $res.Text"
    )
    child_env = os.environ.copy()
    child_env["BOB_OCR_IMAGE_PATH"] = str(image_path)
    proc = subprocess.run(
        ["powershell", "-NoProfile", "-Command", ps_script],
        env=child_env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=20,
    )
    if proc.returncode != 0:
        return OcrResult(ok=False, text="", engine="winrt", message=proc.stderr.strip() or "ocr_failed")
    return OcrResult(ok=True, text=proc.stdout.strip(), engine="winrt", message="ok")


def extract_ocr_text_winrt(
    png_bytes: bytes,
    *,
    runner: Callable[[Path], OcrResult] = _default_winrt_ocr_runner,
) -> OcrResult:
    """Run Windows built-in CPU OCR on PNG bytes using a short-lived temp file."""
    if not png_bytes:
        return OcrResult(ok=False, text="", engine="winrt", message="empty_image")
    if sys.platform != "win32" and runner is _default_winrt_ocr_runner:
        return OcrResult(ok=False, text="", engine="winrt", message="non_windows_host")

    tmp_path: Path | None = None
    try:
        with tempfile.NamedTemporaryFile(suffix=".png", delete=False) as tf:
            tf.write(png_bytes)
            tmp_path = Path(tf.name)
        return runner(tmp_path)
    except Exception as exc:
        return OcrResult(ok=False, text="", engine="winrt", message=str(exc))
    finally:
        if tmp_path is not None and tmp_path.exists():
            try:
                tmp_path.unlink(missing_ok=True)
            except PermissionError:
                pass
