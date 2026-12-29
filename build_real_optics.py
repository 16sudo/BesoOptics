#!/usr/bin/env python3
"""Generate real 3D GTA VI Custom Optics PNGs and DGTX v2 (.dgtex) replacements.

Targets verified real stock keys in data\\ttdb\\weapons\\ttdb_weapons.ttpf:
  - 0x77C57BD636C982CB (2048x2048 BC7_UNORM_SRGB): w_at_optic_scopeinner_01 3D scope reticle
  - 0x6D26F6D6E053DD4E (2048x512  BC7_UNORM_SRGB): w_at_optic_scopeinner_01 3D scope glass dirt/vignette
  - 0xD428217E824F0A5D (1024x1024 BC7_UNORM):      w_at_optic_holo_01 housing markings (COVERT -> EOTECH)
  - 0x152091A95541DA1B (1024x512  BC7_UNORM):      w_at_optic_scope_01 housing markings (FLEXOR -> VORTEX)
  - 0x24D78443894225EA (1024x1024 BC7_UNORM):      w_at_optic_dot_02 housing markings (FXRO -> VORTEX)
"""

from __future__ import annotations

import argparse
import math
import pathlib
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFont

ROOT = pathlib.Path(__file__).resolve().parent
TOOLS = ROOT / "tools"
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

import dgtex  # noqa: E402
import ttpf  # noqa: E402

VANILLA_DIR = pathlib.Path(r"D:\optics-work\vanilla-png\data\ttdb\weapons\ttdb_weapons.ttpf")
STOCK_POOL = pathlib.Path(r"D:\Games\Grand Theft Auto VI\game\data\ttdb\weapons\ttdb_weapons.ttpf")
OUT_PNG = pathlib.Path(r"D:\optics-work\generated-png")
OUT_DGTEX = ROOT / "release-files" / "presets"

KEY_RETICLE = 0x77C57BD636C982CB
KEY_GLASS = 0x6D26F6D6E053DD4E
KEY_HOLO01 = 0xD428217E824F0A5D
KEY_SCOPE01 = 0x152091A95541DA1B
KEY_DOT02 = 0x24D78443894225EA

BLACK_INK = (10, 10, 12, 255)
RED_ILLUM = (238, 28, 28, 255)
GREEN_ILLUM = (32, 240, 102, 255)


def _font(size: int, bold: bool = True) -> ImageFont.FreeTypeFont:
    candidates = (
        [r"C:\Windows\Fonts\bahnschrift.ttf", r"C:\Windows\Fonts\arialbd.ttf", r"C:\Windows\Fonts\segoeuib.ttf"]
        if bold
        else [r"C:\Windows\Fonts\bahnschrift.ttf", r"C:\Windows\Fonts\arial.ttf"]
    )
    for path in candidates:
        if pathlib.Path(path).is_file():
            return ImageFont.truetype(path, size)
    return ImageFont.load_default()


def _copy_vanilla_br_strip(canvas: Image.Image) -> None:
    """Preserve the stock bottom-right calibration gradient strip in 0x77C57BD636C982CB."""
    vanilla = Image.open(VANILLA_DIR / "77c57bd636c982cb.png").convert("RGBA")
    strip = vanilla.crop((1840, 1960, 2048, 2048))
    canvas.paste(strip, (1840, 1960))


def _new_hi_canvas() -> tuple[Image.Image, ImageDraw.ImageDraw]:
    # 2x supersampled 4096x4096 -> downsampled to 2048x2048 for crisp anti-aliased optics
    im = Image.new("RGBA", (4096, 4096), (0, 0, 0, 0))
    return im, ImageDraw.Draw(im)


def _finalize_reticle(hi: Image.Image) -> Image.Image:
    im = hi.resize((2048, 2048), Image.Resampling.LANCZOS)
    _copy_vanilla_br_strip(im)
    return im


def _draw_tapered_posts(d: ImageDraw.ImageDraw, c: int, inner_r: int, post_half_w: int, taper_len: int = 80) -> None:
    """Draw 4 thick outer duplex posts tapering cleanly into thin inner hairlines."""
    # Left post
    d.polygon([
        (0, c - post_half_w), (c - inner_r - taper_len, c - post_half_w),
        (c - inner_r, c - 4), (c - inner_r, c + 4),
        (c - inner_r - taper_len, c + post_half_w), (0, c + post_half_w),
    ], fill=BLACK_INK)
    # Right post
    d.polygon([
        (4096, c - post_half_w), (c + inner_r + taper_len, c - post_half_w),
        (c + inner_r, c - 4), (c + inner_r, c + 4),
        (c + inner_r + taper_len, c + post_half_w), (4096, c + post_half_w),
    ], fill=BLACK_INK)
    # Top post
    d.polygon([
        (c - post_half_w, 0), (c - post_half_w, c - inner_r - taper_len),
        (c - 4, c - inner_r), (c + 4, c - inner_r),
        (c + post_half_w, c - inner_r - taper_len), (c + post_half_w, 0),
    ], fill=BLACK_INK)
    # Bottom post
    d.polygon([
        (c - post_half_w, 4096), (c - post_half_w, c + inner_r + taper_len),
        (c - 4, c + inner_r), (c + 4, c + inner_r),
        (c + post_half_w, c + inner_r + taper_len), (c + post_half_w, 4096),
    ], fill=BLACK_INK)


def build_reticle_mildot() -> Image.Image:
    """01: Tactical Mil-Dot (Nightforce / Leupold style) with illuminated 1-MOA red center dot."""
    hi, d = _new_hi_canvas()
    c = 2048
    _draw_tapered_posts(d, c, inner_r=860, post_half_w=16, taper_len=90)

    # Inner hairlines stopping cleanly around illuminated center dot
    gap = 40
    hw = 4
    d.rectangle([c - 860, c - hw, c - gap, c + hw], fill=BLACK_INK)
    d.rectangle([c + gap, c - hw, c + 860, c + hw], fill=BLACK_INK)
    d.rectangle([c - hw, c - 860, c + hw, c - gap], fill=BLACK_INK)
    d.rectangle([c - hw, c + gap, c + hw, c + 860], fill=BLACK_INK)

    # Mil-dots (every 140 hi-px = 70px at 2048) + half-mil hash marks
    step = 140
    for i in range(1, 6):
        off = i * step
        r = 12
        for sx, sy in ((c - off, c), (c + off, c), (c, c - off), (c, c + off)):
            d.ellipse([sx - r, sy - r, sx + r, sy + r], fill=BLACK_INK)
        # Half-mil fine hashes between dots
        hoff = off - step // 2
        hl = 16
        d.rectangle([c - hoff - 3, c - hl, c - hoff + 3, c + hl], fill=BLACK_INK)
        d.rectangle([c + hoff - 3, c - hl, c + hoff + 3, c + hl], fill=BLACK_INK)
        d.rectangle([c - hl, c - hoff - 3, c + hl, c - hoff + 3], fill=BLACK_INK)
        d.rectangle([c - hl, c + hoff - 3, c + hl, c + hoff + 3], fill=BLACK_INK)

    # Crisp illuminated crimson center dot with subtle dark outline for daylight contrast
    d.ellipse([c - 15, c - 15, c + 15, c + 15], fill=BLACK_INK)
    d.ellipse([c - 11, c - 11, c + 11, c + 11], fill=RED_ILLUM)
    return _finalize_reticle(hi)


def build_reticle_acog_bdc() -> Image.Image:
    """02: ACOG TA31-style Illuminated Red Chevron + BDC drop ladder (open upper field)."""
    hi, d = _new_hi_canvas()
    c = 2048

    # Side horizontal quick-acquisition posts (no top post so upper sight picture is crystal clear)
    d.polygon([
        (0, c - 16), (c - 760, c - 16), (c - 660, c - 5), (c - 660, c + 5),
        (c - 760, c + 16), (0, c + 16),
    ], fill=BLACK_INK)
    d.polygon([
        (4096, c - 16), (c + 760, c - 16), (c + 660, c - 5), (c + 660, c + 5),
        (c + 760, c + 16), (4096, c + 16),
    ], fill=BLACK_INK)
    # Bottom heavy post
    d.polygon([
        (c - 16, 4096), (c - 16, c + 940), (c - 5, c + 840), (c + 5, c + 840),
        (c + 16, c + 940), (c + 16, 4096),
    ], fill=BLACK_INK)

    # Thin horizontal stadia lines flanking chevron
    d.rectangle([c - 660, c - 4, c - 130, c + 4], fill=BLACK_INK)
    d.rectangle([c + 130, c - 4, c + 660, c + 4], fill=BLACK_INK)
    for ox in (260, 420, 580):
        d.rectangle([c - ox - 3, c - 16, c - ox + 3, c + 16], fill=BLACK_INK)
        d.rectangle([c + ox - 3, c - 16, c + ox + 3, c + 16], fill=BLACK_INK)

    # Illuminated Red Chevron with apex dead-center at (c, c)
    w_outer = 96
    h_outer = 92
    thick = 22
    # Dark outer outline for daylight legibility
    outer_pts = [
        (c, c - 5),
        (c + w_outer + 6, c + h_outer + 5),
        (c + w_outer - thick - 4, c + h_outer + 5),
        (c, c + thick + 8),
        (c - w_outer + thick + 4, c + h_outer + 5),
        (c - w_outer - 6, c + h_outer + 5),
    ]
    d.polygon(outer_pts, fill=BLACK_INK)
    inner_pts = [
        (c, c),
        (c + w_outer, c + h_outer),
        (c + w_outer - thick, c + h_outer),
        (c, c + thick),
        (c - w_outer + thick, c + h_outer),
        (c - w_outer, c + h_outer),
    ]
    d.polygon(inner_pts, fill=RED_ILLUM)

    # Vertical BDC drop line below chevron (starts cleanly below chevron pocket)
    d.rectangle([c - 4, c + 130, c + 4, c + 840], fill=BLACK_INK)
    # BDC shoulder-width drop bars (300m, 400m, 500m, 600m, 700m, 800m)
    bdc_bars = [
        (170, 96, None),
        (290, 78, "4"),
        (430, 62, None),
        (580, 50, "6"),
        (730, 40, None),
    ]
    f_bdc = _font(42, bold=True)
    for dy, half_w, label in bdc_bars:
        y = c + dy
        d.rectangle([c - half_w, y - 4, c + half_w, y + 4], fill=BLACK_INK)
        if label:
            d.text((c + half_w + 18, y - 24), label, fill=BLACK_INK, font=f_bdc)

    return _finalize_reticle(hi)


def build_reticle_lpvo_holo() -> Image.Image:
    """03: LPVO Competition Illuminated Ring + Emerald Center Dot (Vortex Razor / EOTech Vudu)."""
    hi, d = _new_hi_canvas()
    c = 2048
    _draw_tapered_posts(d, c, inner_r=920, post_half_w=18, taper_len=100)

    # Bold segmented CQB outer ring (r=420 hi-px -> 210px at 2048) with 4 cardinal breaks
    ring_r = 420
    ring_w = 18
    for start_deg, end_deg in ((12, 78), (102, 168), (192, 258), (282, 348)):
        d.arc([c - ring_r, c - ring_r, c + ring_r, c + ring_r], start=start_deg, end=end_deg, fill=BLACK_INK, width=ring_w)

    # Fine etched crosshairs connecting outer posts through ring toward center
    hw = 4
    d.rectangle([c - 920, c - hw, c - 70, c + hw], fill=BLACK_INK)
    d.rectangle([c + 70, c - hw, c + 920, c + hw], fill=BLACK_INK)
    d.rectangle([c - hw, c - 920, c + hw, c - 70], fill=BLACK_INK)
    d.rectangle([c - hw, c + 70, c + hw, c + 920], fill=BLACK_INK)

    # Windage & elevation hold ticks
    for off in (150, 260, 370, 540, 680, 800):
        tl = 22 if off in (260, 540, 800) else 12
        d.rectangle([c - off - 3, c - tl, c - off + 3, c + tl], fill=BLACK_INK)
        d.rectangle([c + off - 3, c - tl, c + off + 3, c + tl], fill=BLACK_INK)
        d.rectangle([c - tl, c + off - 3, c + tl, c + off + 3], fill=BLACK_INK)
    for off in (150, 260, 540):
        d.rectangle([c - 12, c - off - 3, c + 12, c - off + 3], fill=BLACK_INK)

    # Illuminated emerald-green 2-MOA center dot with crisp dark ring
    d.ellipse([c - 18, c - 18, c + 18, c + 18], fill=BLACK_INK)
    d.ellipse([c - 13, c - 13, c + 13, c + 13], fill=GREEN_ILLUM)
    return _finalize_reticle(hi)


def build_reticle_clean_precision() -> Image.Image:
    """04: Ultra-Clean Precision Crosshair — minimal clutter, maximum target visibility."""
    hi, d = _new_hi_canvas()
    c = 2048
    _draw_tapered_posts(d, c, inner_r=1120, post_half_w=10, taper_len=90)

    # Ultra-thin hairlines with small open center aperture
    hw = 3
    gap = 46
    d.rectangle([c - 1120, c - hw, c - gap, c + hw], fill=BLACK_INK)
    d.rectangle([c + gap, c - hw, c + 1120, c + hw], fill=BLACK_INK)
    d.rectangle([c - hw, c - 1120, c + hw, c - gap], fill=BLACK_INK)
    d.rectangle([c - hw, c + gap, c + hw, c + 1120], fill=BLACK_INK)

    # Subtle 2-mil hash marks only
    for off in (220, 440, 660, 880):
        d.rectangle([c - off - 2, c - 14, c - off + 2, c + 14], fill=BLACK_INK)
        d.rectangle([c + off - 2, c - 14, c + off + 2, c + 14], fill=BLACK_INK)
        d.rectangle([c - 14, c + off - 2, c + 14, c + off + 2], fill=BLACK_INK)

    # Pinpoint black micro-dot dead center
    d.ellipse([c - 8, c - 8, c + 8, c + 8], fill=BLACK_INK)
    return _finalize_reticle(hi)


def build_crystal_clear_glass() -> Image.Image:
    """Replace 0x6D26F6D6E053DD4E (2048x512): strip all dirt/frost, keep clean optical tube bezel shadow."""
    w, h = 2048, 512
    arr = np.zeros((h, w, 4), dtype=np.uint8)
    # Top y=0..420 is 100% crystal-clear (A=0); smooth optical tube bezel vignette from y=420..511
    y = np.arange(h, dtype=np.float32)
    t = np.clip((y - 420.0) / 72.0, 0.0, 1.0)
    # Smoothstep for zero banding
    alpha = (t * t * (3.0 - 2.0 * t)) * 255.0
    # Very bottom bezel lip (y>=492) matches stock dark inner tube ring
    alpha[492:] = 255.0
    rgb = np.where(y >= 492, 6.0, 12.0).astype(np.uint8)
    arr[:, :, 0] = rgb[:, None]
    arr[:, :, 1] = rgb[:, None]
    arr[:, :, 2] = rgb[:, None]
    arr[:, :, 3] = np.clip(np.round(alpha), 0, 255).astype(np.uint8)[:, None]
    return Image.fromarray(arr, mode="RGBA")


def _erase_b_box(arr: np.ndarray, x0: int, y0: int, x1: int, y1: int) -> int:
    """Reset the B channel inside [x0:x1, y0:y1] to the clean border median, leaving R/G/A untouched."""
    h, w, _ = arr.shape
    ring = []
    if y0 - 4 >= 0:
        ring.append(arr[max(0, y0 - 6):y0, x0:x1, 2].ravel())
    if y1 + 4 <= h:
        ring.append(arr[y1:min(h, y1 + 6), x0:x1, 2].ravel())
    if x0 - 4 >= 0:
        ring.append(arr[y0:y1, max(0, x0 - 6):x0, 2].ravel())
    if x1 + 4 <= w:
        ring.append(arr[y0:y1, x1:min(w, x1 + 6), 2].ravel())
    bg = int(np.median(np.concatenate(ring))) if ring else 127
    arr[y0:y1, x0:x1, 2] = bg
    return bg


def _stamp_b_mask(arr: np.ndarray, mask: Image.Image, x0: int, y0: int, bg_b: int, peak_b: int = 250) -> None:
    """Blend a grayscale [0..255] decal mask into the B channel only (preserves R/G metallic/roughness)."""
    m = np.array(mask.convert("L"), dtype=np.float32) / 255.0
    mh, mw = m.shape
    cur = arr[y0:y0 + mh, x0:x0 + mw, 2].astype(np.float32)
    out = cur * (1.0 - m) + float(peak_b) * m
    arr[y0:y0 + mh, x0:x0 + mw, 2] = np.clip(np.round(out), 0, 255).astype(np.uint8)


def _render_eotech_badge(w: int, h: int) -> Image.Image:
    """Render an upright horizontal EOTECH wordmark + iconic circle-dot reticle mark at (w, h)."""
    # Render 4x supersampled then downsample
    S = 4
    W, H = w * S, h * S
    im = Image.new("L", (W, H), 0)
    d = ImageDraw.Draw(im)

    # Top: iconic holographic circle-dot reticle emblem inside a sleek rounded square
    pad = int(W * 0.08)
    box_h = int(H * 0.62)
    # Rounded outer frame
    d.rounded_rectangle([pad, 4, W - pad, box_h], radius=int(14 * S / 4), outline=255, width=int(3.2 * S))
    cx = W // 2
    cy = (4 + box_h) // 2
    r = int(min(W - 2 * pad, box_h - 4) * 0.30)
    d.ellipse([cx - r, cy - r, cx + r, cy + r], outline=255, width=int(2.6 * S))
    # 4 outer ticks on the reticle circle
    tlen = int(r * 0.42)
    tw = int(2.6 * S)
    d.line([(cx - r - tlen, cy), (cx - r + int(2 * S), cy)], fill=255, width=tw)
    d.line([(cx + r - int(2 * S), cy), (cx + r + tlen, cy)], fill=255, width=tw)
    d.line([(cx, cy - r - tlen), (cx, cy - r + int(2 * S))], fill=255, width=tw)
    d.line([(cx, cy + r - int(2 * S)), (cx, cy + r + tlen)], fill=255, width=tw)
    # Center dot
    dr = max(2, int(2.6 * S))
    d.ellipse([cx - dr, cy - dr, cx + dr, cy + dr], fill=255)

    # Bottom: crisp EOTECH wordmark
    text = "EOTECH"
    fsize = int(H * 0.30)
    f = _font(fsize, bold=True)
    bbox = d.textbbox((0, 0), text, font=f)
    tw_px = bbox[2] - bbox[0]
    th_px = bbox[3] - bbox[1]
    tx = (W - tw_px) // 2 - bbox[0]
    ty = box_h + ((H - box_h) - th_px) // 2 - bbox[1]
    d.text((tx, ty), text, fill=255, font=f)

    return im.resize((w, h), Image.Resampling.LANCZOS)


def _render_text_mask(text: str, w: int, h: int, rotate: int = 0) -> Image.Image:
    """Render centered bold tactical text into an L mask of size (w, h), optionally rotated."""
    S = 4
    W, H = w * S, h * S
    im = Image.new("L", (W, H), 0)
    d = ImageDraw.Draw(im)
    # Binary-search font size to fit snugly inside (W*0.96, H*0.88)
    lo, hi = 8, H * 2
    best = _font(lo, bold=True)
    while lo <= hi:
        mid = (lo + hi) // 2
        f = _font(mid, bold=True)
        bb = d.textbbox((0, 0), text, font=f)
        if (bb[2] - bb[0]) <= W * 0.96 and (bb[3] - bb[1]) <= H * 0.90:
            best = f
            lo = mid + 1
        else:
            hi = mid - 1
    bb = d.textbbox((0, 0), text, font=best)
    tx = (W - (bb[2] - bb[0])) // 2 - bb[0]
    ty = (H - (bb[3] - bb[1])) // 2 - bb[1]
    d.text((tx, ty), text, fill=255, font=best)
    out = im.resize((w, h), Image.Resampling.LANCZOS)
    if rotate:
        out = out.rotate(rotate, expand=False, resample=Image.Resampling.BICUBIC)
    return out


def build_housing_eotech_holo01() -> Image.Image:
    """Rebrand w_at_optic_holo_01 (0xD428217E824F0A5D): COVERT -> EOTECH on both sides."""
    arr = np.array(Image.open(VANILLA_DIR / "d428217e824f0a5d.png").convert("RGBA"))
    # Vanilla box 1: x=[277..325] (49w), y=[408..477] (70h) — badge on right, text rotated -90 (CW) on left
    # Vanilla box 2: x=[670..718] (49w), y=[408..477] (70h) — badge on left, text rotated +90 (CCW) on right
    # Build upright horizontal badge (70w x 49h), then rotate +90 (CCW) for box 2 and -90 (CW) for box 1!
    badge_horiz = _render_eotech_badge(70, 49)
    # Check orientation:
    # In vanilla box 1 (left side), top of COVERT is on the RIGHT (toward badge) and text reads top-to-bottom -> rotate -90 deg (PIL rotate(-90) is 90 CW: top goes right, bottom text goes left!)
    # In vanilla box 2 (right side), top of COVERT is on the LEFT (toward badge) and text reads bottom-to-top -> rotate +90 deg (PIL rotate(+90) is 90 CCW: top goes left, bottom text goes right!)
    left_stamp = badge_horiz.rotate(-90, expand=True)   # 49w x 70h
    right_stamp = badge_horiz.rotate(90, expand=True)   # 49w x 70h

    bg1 = _erase_b_box(arr, 274, 405, 329, 481)
    _stamp_b_mask(arr, left_stamp, 277, 408, bg1, peak_b=250)

    bg2 = _erase_b_box(arr, 667, 405, 722, 481)
    _stamp_b_mask(arr, right_stamp, 670, 408, bg2, peak_b=250)
    return Image.fromarray(arr, mode="RGBA")


def build_housing_vortex_scope01() -> Image.Image:
    """Rebrand w_at_optic_scope_01 (0x152091A95541DA1B): FLEXOR -> VORTEX, FXR0983797 -> VTX-RZR-HD."""
    arr = np.array(Image.open(VANILLA_DIR / "152091a95541da1b.png").convert("RGBA"))
    # box 1: FLEXOR at x=[679..779] (101w), y=[186..217] (32h)
    bg1 = _erase_b_box(arr, 674, 182, 784, 222)
    _stamp_b_mask(arr, _render_text_mask("VORTEX", 104, 34), 677, 185, bg1, peak_b=250)
    # box 0: FXR0983797 at x=[658..755] (98w), y=[421..433] (13h)
    bg0 = _erase_b_box(arr, 654, 418, 760, 437)
    _stamp_b_mask(arr, _render_text_mask("VTX-RZR-HD", 98, 15), 658, 420, bg0, peak_b=242)
    return Image.fromarray(arr, mode="RGBA")


def build_housing_vortex_dot02() -> Image.Image:
    """Rebrand w_at_optic_dot_02 (0x24D78443894225EA): FXRO -> VORTEX, FXR0983797 -> VTX-SPARC2."""
    arr = np.array(Image.open(VANILLA_DIR / "24d78443894225ea.png").convert("RGBA"))
    # box 2: =XRO at x=[118..195] (78w), y=[206..228] (23h)
    bg2 = _erase_b_box(arr, 112, 202, 200, 232)
    _stamp_b_mask(arr, _render_text_mask("VORTEX", 82, 24), 116, 205, bg2, peak_b=245)
    # box 7: upside-down =XRO at x=[478..520] (43w), y=[645..653] (9h)
    bg7 = _erase_b_box(arr, 472, 642, 526, 657)
    _stamp_b_mask(arr, _render_text_mask("VORTEX", 48, 11, rotate=180), 475, 644, bg7, peak_b=242)
    # box 6: FXR0983797 at x=[426..528] (103w), y=[819..832] (14h)
    bg6 = _erase_b_box(arr, 422, 816, 533, 836)
    _stamp_b_mask(arr, _render_text_mask("VTX-SPARC2", 104, 15), 426, 819, bg6, peak_b=242)
    # box 5: small FXR0983797 at x=[413..478] (66w), y=[993..1001] (9h)
    bg5 = _erase_b_box(arr, 410, 990, 482, 1004)
    _stamp_b_mask(arr, _render_text_mask("VTX-SPARC2", 68, 11), 412, 992, bg5, peak_b=238)
    return Image.fromarray(arr, mode="RGBA")


def save_reticle_preview(im: Image.Image, path: pathlib.Path) -> None:
    """Composite reticle over a bright daylight sky background + center zoom for visual QA."""
    bg = Image.new("RGBA", im.size, (195, 212, 228, 255))
    comp = Image.alpha_composite(bg, im)
    # Crop center 1024x1024 so every mil-dot/chevron/tick is clearly visible
    comp.crop((512, 512, 1536, 1536)).save(path)


def encode_to_dgtex(pool: dict, pool_rel: str, key: int, png_path: pathlib.Path, out_path: pathlib.Path) -> None:
    if key not in pool["index_of"]:
        raise RuntimeError(f"Key 0x{key:016X} missing from {pool['path']}")
    record = pool["records"][pool["index_of"][key]]
    info = ttpf.descriptor_fields(record)
    tile = ttpf.tile_for_mode(info["mode"])
    w, h, used_mips, used_fmt, raw, layout = ttpf.encode_png(
        png_path, info["format"], info["mips"], tile, size=(info["width"], info["height"])
    )
    pieces = ttpf.template_pieces(pool, record, len(raw)) or ttpf.level_pieces(layout)
    if len(pieces) > 32 or sum(pieces) != len(raw):
        raise RuntimeError(f"Bad piece split for 0x{key:016X}")
    dgtex.write_dgtex(
        out_path, action=dgtex.REPLACE, key=key, record=record, align=tile,
        pool_rel=pool_rel, data=raw, pieces=pieces,
    )
    # Self-verify header immediately
    parsed = dgtex.read_dgtex(out_path)
    assert parsed["action"] == dgtex.REPLACE
    assert parsed["key"] == key
    assert len(parsed["data"]) == len(raw)
    print(f"  [OK] {out_path.name:40s} key=0x{key:016X} {w}x{h} {ttpf.format_name(used_fmt)} mips={used_mips} ({out_path.stat().st_size:,} B)", flush=True)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--png-only", action="store_true", help="Only generate PNGs + QA previews (skip BC7 encode)")
    args = ap.parse_args()

    OUT_PNG.mkdir(parents=True, exist_ok=True)
    qa_dir = OUT_PNG / "qa"
    qa_dir.mkdir(parents=True, exist_ok=True)

    reticles = [
        ("01_Tactical_MilDot", build_reticle_mildot),
        ("02_ACOG_BDC_Chevron", build_reticle_acog_bdc),
        ("03_LPVO_Razor_Holo", build_reticle_lpvo_holo),
        ("04_Clean_Precision", build_reticle_clean_precision),
    ]

    png_jobs: list[tuple[int, pathlib.Path, pathlib.Path]] = []

    print("Generating 4 scope reticle PNGs (2048x2048)...")
    for name, fn in reticles:
        im = fn()
        p = OUT_PNG / f"{name}.png"
        im.save(p)
        save_reticle_preview(im, qa_dir / f"preview_{name}.png")
        png_jobs.append((KEY_RETICLE, p, OUT_DGTEX / "reticles" / name / "scope_reticle_custom.dgtex"))

    print("Generating Crystal-Clear Scope Glass PNG (2048x512)...")
    glass_im = build_crystal_clear_glass()
    glass_p = OUT_PNG / "crystal_clear_scope_glass.png"
    glass_im.save(glass_p)
    # QA preview over white so vignette ramp is crystal clear
    Image.alpha_composite(Image.new("RGBA", glass_im.size, (235, 240, 245, 255)), glass_im).save(qa_dir / "preview_glass.png")
    png_jobs.append((KEY_GLASS, glass_p, OUT_DGTEX / "optional_clear_glass" / "scope_glass_crystal_clear.dgtex"))

    print("Generating 3 Real-Brand 3D Optic Housing PNGs...")
    holo_im = build_housing_eotech_holo01()
    holo_p = OUT_PNG / "housing_eotech_holo01.png"
    holo_im.save(holo_p)
    # Save B-channel crops of the stamped areas for QA
    holo_b = holo_im.split()[2]
    holo_b.crop((260, 395, 342, 490)).save(qa_dir / "qa_eotech_left.png")
    holo_b.crop((655, 395, 735, 490)).save(qa_dir / "qa_eotech_right.png")
    png_jobs.append((KEY_HOLO01, holo_p, OUT_DGTEX / "optional_real_brands" / "optic_holo01_eotech.dgtex"))

    scope_im = build_housing_vortex_scope01()
    scope_p = OUT_PNG / "housing_vortex_scope01.png"
    scope_im.save(scope_p)
    scope_b = scope_im.split()[2]
    scope_b.crop((660, 175, 795, 230)).save(qa_dir / "qa_vortex_scope_logo.png")
    scope_b.crop((645, 412, 770, 444)).save(qa_dir / "qa_vortex_scope_serial.png")
    png_jobs.append((KEY_SCOPE01, scope_p, OUT_DGTEX / "optional_real_brands" / "optic_scope01_vortex.dgtex"))

    dot_im = build_housing_vortex_dot02()
    dot_p = OUT_PNG / "housing_vortex_dot02.png"
    dot_im.save(dot_p)
    dot_b = dot_im.split()[2]
    dot_b.crop((105, 195, 210, 240)).save(qa_dir / "qa_vortex_dot_logo.png")
    dot_b.crop((415, 810, 540, 845)).save(qa_dir / "qa_vortex_dot_serial.png")
    png_jobs.append((KEY_DOT02, dot_p, OUT_DGTEX / "optional_real_brands" / "optic_dot02_vortex.dgtex"))

    if args.png_only:
        print(f"PNGs and QA previews written to {OUT_PNG}")
        return 0

    print("\nEncoding DGTX v2 (.dgtex) files against stock ttdb_weapons.ttpf...")
    pool = ttpf.read_pool_directory(STOCK_POOL)
    pool_rel = dgtex.pool_rel_from_path(STOCK_POOL)
    for key, png_p, out_p in png_jobs:
        encode_to_dgtex(pool, pool_rel, key, png_p, out_p)

    print(f"\nAll {len(png_jobs)} .dgtex files encoded and verified successfully.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
