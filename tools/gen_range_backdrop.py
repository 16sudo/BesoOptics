#!/usr/bin/env python3
"""Render the embedded 1280x720 indoor shooting-range backdrop used by BesoOptics.

One-point perspective down an Ammu-Nation style concrete firing lane: acoustic ceiling
baffles with recessed LED strip fixtures, poured-concrete backstop with form-tie joints
under twin floodlight pools, rubberized lane floor with yellow lane lines, and paper
targets on stands downrange. Output is a baseline JPEG tuned to ~60 KB.
"""

from __future__ import annotations

import sys
from pathlib import Path

import numpy as np
from PIL import Image

W, H = 1280, 720
TAN_HALF_Y = 0.287  # 32 deg vertical FOV, matches the GL camera
ASPECT = W / H


def smoothstep(e0: float | np.ndarray, e1: float | np.ndarray, x: np.ndarray) -> np.ndarray:
    t = np.clip((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def hash2(p: np.ndarray) -> np.ndarray:
    q = np.sin(p[..., 0] * 12.9898 + p[..., 1] * 78.233) * 43758.5453
    return q - np.floor(q)


def vnoise(p: np.ndarray) -> np.ndarray:
    i = np.floor(p)
    f = p - i
    u = f * f * (3.0 - 2.0 * f)
    h00 = hash2(i)
    h10 = hash2(i + np.array([1.0, 0.0]))
    h01 = hash2(i + np.array([0.0, 1.0]))
    h11 = hash2(i + np.array([1.0, 1.0]))
    return (h00 * (1 - u[..., 0]) + h10 * u[..., 0]) * (1 - u[..., 1]) + (h01 * (1 - u[..., 0]) + h11 * u[..., 0]) * u[..., 1]


def fbm(p: np.ndarray, octaves: int = 5) -> np.ndarray:
    v = np.zeros(p.shape[:-1])
    a = 0.5
    rot = np.array([[0.80, 0.60], [-0.60, 0.80]])
    q = p.copy()
    for _ in range(octaves):
        v += a * vnoise(q)
        q = q @ rot.T * 2.03 + np.array([17.1, 31.7])
        a *= 0.5
    return v


def sd_box(p: np.ndarray, b: tuple[float, float], r: float) -> np.ndarray:
    qx = np.abs(p[..., 0]) - b[0] + r
    qy = np.abs(p[..., 1]) - b[1] + r
    return np.hypot(np.maximum(qx, 0.0), np.maximum(qy, 0.0)) + np.minimum(np.maximum(qx, qy), 0.0) - r


def sd_torso(p: np.ndarray) -> np.ndarray:
    head = sd_box(p - np.array([0.0, 0.66]), (0.17, 0.20), 0.025)
    neck = sd_box(p - np.array([0.0, 0.43]), (0.11, 0.07), 0.01)
    tp = p - np.array([0.0, -0.14])
    box = sd_box(tp, (0.46, 0.54), 0.03)
    ch = (np.abs(tp[..., 0]) + tp[..., 1] - 0.74) * 0.7071
    torso = np.maximum(box, ch)
    return np.minimum(head, np.minimum(neck, torso))


def render() -> np.ndarray:
    ys, xs = np.mgrid[0:H, 0:W].astype(np.float64)
    u = (xs + 0.5) / W
    v = (ys + 0.5) / H  # top-down image rows
    ndc_x = u * 2.0 - 1.0
    ndc_y = 1.0 - v * 2.0
    tan_half = TAN_HALF_Y
    dx = ndc_x * tan_half * ASPECT
    dy = ndc_y * tan_half
    dz = -np.ones_like(dx)
    ln = np.sqrt(dx * dx + dy * dy + dz * dz)
    dx, dy, dz = dx / ln, dy / ln, dz / ln

    # Angular coordinates on the optical axis (camera at origin looking down -Z)
    ang = np.stack([dx / np.maximum(-dz, 0.15), dy / np.maximum(-dz, 0.15)], axis=-1)
    ax, ay = ang[..., 0], ang[..., 1]
    # World hit point on the backstop plane z = -12
    t_plane = -12.0 / np.minimum(dz, -0.15)
    wx = dx * t_plane
    wy = dy * t_plane
    wp = np.stack([wx, wy], axis=-1)

    # Subtle lens grain
    rng = np.random.default_rng(6)
    grain = (rng.random((H, W)) - 0.5) * 0.018

    ceil_line = 0.175
    floor_line = -0.165
    col = np.zeros((H, W, 3))

    # ---- Ceiling: dark acoustic steel baffles + recessed strip fixtures ----
    ceil = ay > ceil_line
    rib = np.sin(wx * 5.5) * 0.5 + 0.5
    baffle = np.sin(wx * 22.0) * 0.5 + 0.5
    ceil_col = np.zeros((H, W, 3))
    base_c = np.array([0.030, 0.033, 0.042])
    ceil_col[:] = base_c
    ceil_col *= (0.70 + rib * 0.32 + baffle * 0.08)[..., None]
    for sx in (-0.115, 0.115):
        lamp = np.exp(-np.hypot((ax - sx) * 9.0, (ay - 0.268) * 80.0))
        halo = np.exp(-np.hypot((ax - sx) * 4.2, (ay - 0.268) * 34.0)) * 0.30
        ceil_col += np.array([1.0, 0.92, 0.78]) * ((lamp * 0.95 + halo))[..., None]
    # structural cross beams running toward the camera
    beam = smoothstep(0.022, 0.015, np.abs(np.abs(ax) - 0.235)) * 0.55
    beam += smoothstep(0.012, 0.006, np.abs(ay - (ceil_line + 0.012))) * 0.55
    ceil_col *= (1.0 - beam)[..., None]

    # ---- Floor: dark rubberized lane + yellow lane lines + concrete dust ----
    floor = ay < floor_line
    depth_t = np.clip((-ay + floor_line) * 5.5, 0.0, 1.0)
    grit = (fbm(wp * 4.2, 4) - 0.5) * 0.06
    lane_line = smoothstep(0.014, 0.005, np.abs(np.abs(ax) - 0.255)) * 0.22
    floor_col = np.zeros((H, W, 3))
    f_near = np.array([0.085, 0.085, 0.095])
    f_far = np.array([0.028, 0.030, 0.038])
    tt = depth_t[..., None]
    floor_col[:] = f_near * (1 - tt) + f_far * tt
    floor_col += grit[..., None]
    floor_col += np.array([0.85, 0.68, 0.18]) * (lane_line * (1.0 - depth_t * 0.45))[..., None]
    # soft reflection of the floodlights on the smooth rubber floor
    refl_l = np.exp(-np.hypot((ax + 0.115) * 3.2, (ay + 0.185) * 12.0)) + np.exp(-np.hypot((ax - 0.115) * 3.2, (ay + 0.185) * 12.0))
    floor_col += np.array([1.0, 0.84, 0.62]) * (refl_l * 0.16 * (1.0 - depth_t * 0.35))[..., None]

    # ---- Backstop wall: poured concrete blocks, floodlight pools, impact wear ----
    bu = wp * np.array([0.55, 1.10])
    row = np.floor(bu[..., 1])
    bu[..., 0] += np.mod(row, 2.0) * 0.5
    gv = np.abs(bu - np.floor(bu) - 0.5)
    mortar_x = smoothstep(0.478, 0.496, gv[..., 0])
    mortar_y = smoothstep(0.468, 0.494, gv[..., 1])
    mortar = np.maximum(mortar_x, mortar_y)
    macro = fbm(wp * 1.15)
    micro = fbm(wp * 7.8, 4)
    pits = smoothstep(0.74, 0.88, vnoise(wp * 26.0)) * 0.07
    berm_wear = np.exp(-(ax * ax * 2.4 * 2.4 + ay * ay * 3.2 * 3.2)) * 0.14
    base = 0.44 + (macro - 0.5) * 0.15 + (micro - 0.5) * 0.07 - mortar * 0.16 - pits - berm_wear
    cone = np.exp(-((ax + 0.115) * 4.2) ** 2) + np.exp(-((ax - 0.115) * 4.2) ** 2)
    top_ao = smoothstep(ceil_line - 0.004, ceil_line - 0.055, ay)
    bot_ao = smoothstep(floor_line + 0.004, floor_line + 0.055, ay)
    light = (0.26 + cone * 0.78) * (0.42 + 0.58 * top_ao * bot_ao)
    cone_cl = np.clip(cone, 0.0, 1.0)[..., None]
    warm_concrete = np.array([0.82, 0.80, 0.76]) * (1 - cone_cl) + np.array([1.04, 0.98, 0.88]) * cone_cl
    wall_col = warm_concrete * (base * light)[..., None]
    # dark rubber baseboard strip at the wall foot
    skirt = smoothstep(-0.158, -0.168, ay) * 0.72
    wall_col *= (1.0 - skirt)[..., None]

    col = np.where(ceil[..., None], ceil_col, np.where(floor[..., None], floor_col, wall_col))

    # Soft seam lines between planes
    seam = np.exp(-((ay - ceil_line) * 110.0) ** 2) + np.exp(-((ay - floor_line) * 110.0) ** 2)
    col *= (1.0 - seam * 0.6)[..., None]

    # ---- Downrange paper silhouettes on plywood stands at three distances ----
    for cx, cy, sc, fog in ((-0.21, 0.0, 0.085, 0.34), (0.0, -0.055, 0.105, 0.20), (0.22, 0.005, 0.080, 0.38)):
        tp = (ang - np.array([cx, cy])) / sc
        # stand posts
        post = smoothstep(0.055, 0.042, np.abs(np.abs(tp[..., 0]) - 0.29)) * (tp[..., 1] < -0.55) * (tp[..., 1] > -1.9)
        wood = np.array([0.46, 0.33, 0.20]) * (0.9 + vnoise(tp * np.array([35.0, 6.0])) * 0.2)[..., None]
        col = col * (1 - post[..., None]) + wood * post[..., None]
        d = sd_torso(tp)
        card = smoothstep(0.014, -0.012, d)
        kraft = np.array([0.60, 0.47, 0.32]) * (1.0 + np.sin(tp[..., 1] * 150.0) * 0.02)[..., None]
        d_ink = np.maximum(d + 0.075, sd_box(tp - np.array([0.0, -0.08]), (0.35, 0.44), 0.12))
        d_ink = np.minimum(d_ink, sd_box(tp - np.array([0.0, 0.66]), (0.11, 0.13), 0.02))
        ink = smoothstep(0.01, -0.01, d_ink)
        surf = kraft * (1 - ink[..., None] * 0.94) + np.array([0.075, 0.082, 0.098]) * (ink[..., None] * 0.94)
        paster = smoothstep(0.034, 0.026, np.hypot(tp[..., 0], tp[..., 1]))
        surf = surf * (1 - paster[..., None] * 0.92) + np.array([0.95, 0.28, 0.07]) * (paster[..., None] * 0.92)
        shadow = smoothstep(0.08, -0.02, sd_torso(tp - np.array([0.02, -0.03]))) * 0.42
        col *= (1.0 - shadow * (d >= 0))[..., None]
        haze = np.array([0.11, 0.115, 0.13])
        surf = surf * (1 - fog) + haze * fog
        col = col * (1 - card[..., None]) + surf * card[..., None]

    col += grain[..., None]

    # Filmic shoulder + gentle studio vignette (same look as the GL pipeline)
    col = np.clip(col, 0.0, 4.0)
    a, b, c, d_, e = 2.51, 0.03, 2.43, 0.59, 0.14
    col = np.clip((col * (a * col + b)) / (col * (c * col + d_) + e), 0.0, 1.0)
    vig = np.clip(1.03 - ((u - 0.5) ** 2 + (v - 0.5) ** 2) * 0.55, 0.62, 1.0)
    col *= vig[..., None]
    sdr = np.clip(col, 0.0, 1.0) ** (1.0 / 2.2)
    return (sdr * 255.0 + 0.5).astype(np.uint8)


def main() -> int:
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parent.parent / "gui" / "assets" / "range_backdrop.jpg"
    out.parent.mkdir(parents=True, exist_ok=True)
    img = Image.fromarray(render(), "RGB")
    # Search JPEG quality so the embedded asset lands at ~60 KB.
    best = None
    for q in (52, 56, 60, 64, 68, 72, 76, 80):
        tmp = out.with_suffix(".try.jpg")
        img.save(tmp, "JPEG", quality=q, optimize=True, progressive=False, subsampling=2)
        size = tmp.stat().st_size
        if best is None or abs(size - 60_000) < abs(best[1] - 60_000):
            best = (q, size)
        if size <= 64_000:
            tmp.replace(out)
            print(f"wrote {out} quality={q} bytes={size}")
            return 0
    tmp.replace(out)
    print(f"wrote {out} quality={best[0]} bytes={best[1]} (could not reach 64 KB target)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
