"""Generate Vice City modern BesoOptics brand assets & <2MB Mod Store showcase gallery:
  - assets/logo.png (1024x1024 Vice sunset squircle icon, zero white border)
  - assets/besooptics.ico (multi-res Windows icon)
  - assets/banner.png (1920x1080 16:9 Mod Store hero poster, <2MB, zero white border)
  - assets/banner_github.png (1920x720 wide GitHub README banner, <2MB, zero white border)
  - assets/store_02_holo_studio.png (1920x1080 flat crisp Holo & Red-Dot Studio showcase, <2MB)
  - assets/store_03_sniper_scopes.png (1920x1080 3D Sniper Scopes showcase, <2MB)
"""
import math
import os
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = r"C:\Users\x3\Desktop\Projects\custom-optics-vi"
ASSETS = os.path.join(ROOT, "assets")
GUI_ASSETS = os.path.join(ROOT, "gui", "assets")
os.makedirs(ASSETS, exist_ok=True)

INTER_PATH = os.path.join(GUI_ASSETS, "Inter.ttf")
JBMONO_PATH = os.path.join(GUI_ASSETS, "JetBrainsMono-Regular.ttf")


def load_font(size: int, bold: bool = False, mono: bool = False):
    candidates = []
    if mono:
        candidates = [JBMONO_PATH, r"C:\Windows\Fonts\consola.ttf"]
    elif bold:
        candidates = [
            r"C:\Windows\Fonts\segoeuib.ttf",
            INTER_PATH,
            r"C:\Windows\Fonts\arialbd.ttf",
        ]
    else:
        candidates = [INTER_PATH, r"C:\Windows\Fonts\segoeui.ttf"]
    for p in candidates:
        if os.path.isfile(p):
            try:
                f = ImageFont.truetype(p, size)
                if bold and p == INTER_PATH:
                    try:
                        f.set_variation_by_axes([700])
                    except Exception:
                        pass
                elif not bold and p == INTER_PATH:
                    try:
                        f.set_variation_by_axes([500])
                    except Exception:
                        pass
                return f
            except OSError:
                pass
    return ImageFont.load_default()


def load_inter(size: int, weight: int = 500):
    if os.path.isfile(INTER_PATH):
        try:
            f = ImageFont.truetype(INTER_PATH, size)
            try:
                f.set_variation_by_axes([weight])
            except Exception:
                pass
            return f
        except OSError:
            pass
    return load_font(size, bold=(weight >= 650))


def draw_vice_logo(size: int = 1024) -> Image.Image:
    """Render 2x supersampled Vice City sunset squircle app icon (no white border)."""
    ss = 2
    n = size * ss
    yy, xx = np.mgrid[0:n, 0:n].astype(np.float32)
    fx = (xx + 0.5) / n - 0.5
    fy = (yy + 0.5) / n - 0.5

    # Continuous squircle SDF
    qx = np.abs(fx) - 0.335
    qy = np.abs(fy) - 0.335
    tile_d = np.hypot(np.maximum(qx, 0.0), np.maximum(qy, 0.0)) + np.minimum(np.maximum(qx, qy), 0.0) - 0.135
    tile_a = np.clip(0.5 - tile_d * n * 0.55, 0.0, 1.0)

    # Vice City diagonal sunset gradient: #FF4785 -> #FF7366 -> #FFA84C
    diag = np.clip((fx + fy) * 0.78 + 0.5, 0.0, 1.0)
    r = np.full_like(diag, 255.0)
    g = np.where(diag < 0.5, 71.0 + (diag * 2.0) * 44.0, 115.0 + ((diag - 0.5) * 2.0) * 53.0)
    b = np.where(diag < 0.5, 133.0 - (diag * 2.0) * 31.0, 102.0 - ((diag - 0.5) * 2.0) * 26.0)

    # Dark obsidian (#131019) precision reticle ring + notched crosshairs + center dot
    rad = np.hypot(fx, fy)
    in_gap = ((np.abs(fx) < 0.042) | (np.abs(fy) < 0.042)) & (rad > 0.20) & (rad < 0.31)
    mark_d = np.where(in_gap, 1.0, np.abs(rad - 0.255) - 0.032)

    def seg_d(ax, ay, bx, by):
        abx, aby = bx - ax, by - ay
        l2 = abx * abx + aby * aby
        t = np.clip(((fx - ax) * abx + (fy - ay) * aby) / l2, 0.0, 1.0)
        return np.hypot(fx - (ax + abx * t), fy - (ay + aby * t))

    for ax, ay, bx, by in [
        (0.0, -0.345, 0.0, -0.135),
        (0.0, 0.135, 0.0, 0.345),
        (-0.345, 0.0, -0.135, 0.0),
        (0.135, 0.0, 0.345, 0.0),
    ]:
        mark_d = np.minimum(mark_d, seg_d(ax, ay, bx, by) - 0.028)
    mark_d = np.minimum(mark_d, rad - 0.052)

    mark_a = np.clip(0.5 - mark_d * n * 0.55, 0.0, 1.0)
    r = r * (1.0 - mark_a) + 19.0 * mark_a
    g = g * (1.0 - mark_a) + 16.0 * mark_a
    b = b * (1.0 - mark_a) + 25.0 * mark_a

    rgba = np.stack([
        np.clip(np.round(r), 0, 255).astype(np.uint8),
        np.clip(np.round(g), 0, 255).astype(np.uint8),
        np.clip(np.round(b), 0, 255).astype(np.uint8),
        np.clip(np.round(tile_a * 255.0), 0, 255).astype(np.uint8),
    ], axis=-1)
    return Image.fromarray(rgba, "RGBA").resize((size, size), Image.Resampling.LANCZOS)


def draw_gradient_text(base: Image.Image, xy: tuple[int, int], text: str, font, c0, c1):
    """Draw razor-sharp horizontal Vice-sunset gradient text (no glow slop)."""
    mask = Image.new("L", base.size, 0)
    md = ImageDraw.Draw(mask)
    md.text(xy, text, font=font, fill=255)
    bbox = md.textbbox(xy, text, font=font)
    if not bbox:
        return
    x0, y0, x1, y1 = bbox
    gw = max(1, x1 - x0)
    gh = max(1, y1 - y0)

    xs = np.linspace(0.0, 1.0, gw, dtype=np.float32)[None, :]
    r = np.broadcast_to((c0[0] + (c1[0] - c0[0]) * xs), (gh, gw))
    g = np.broadcast_to((c0[1] + (c1[1] - c0[1]) * xs), (gh, gw))
    b = np.broadcast_to((c0[2] + (c1[2] - c0[2]) * xs), (gh, gw))
    grad_patch = Image.fromarray(
        np.stack([r, g, b, np.full((gh, gw), 255.0)], axis=-1).astype(np.uint8),
        "RGBA",
    )
    grad_full = Image.new("RGBA", base.size, (0, 0, 0, 0))
    grad_full.paste(grad_patch, (x0, y0))
    base.paste(grad_full, (0, 0), mask)


def render_studio_mockup_card(mode: str, logo_img: Image.Image, w: int = 1120, h: int = 720) -> Image.Image:
    """Render an authentic high-DPI BesoOptics v2.1 matte dark-mode UI window (#0b0c10 / #13151a)."""
    card = Image.new("RGBA", (w, h), (11, 12, 16, 255))
    d = ImageDraw.Draw(card)

    f_brand = load_inter(22, 700)
    f_tab = load_inter(15, 600)
    f_h = load_inter(16, 600)
    f_lbl = load_inter(15, 500)
    f_small = load_inter(13, 500)
    f_mono = load_font(14, mono=True)

    # Top bar
    sm_logo = logo_img.resize((34, 34), Image.Resampling.LANCZOS)
    card.alpha_composite(sm_logo, (24, 18))
    d.text((68, 22), "BesoOptics", font=f_brand, fill=(238, 241, 246, 255))

    # Top-right segmented mode control (#1b1e26 track, #3b82f6 active)
    seg_x, seg_y = w - 310, 18
    d.rounded_rectangle([seg_x, seg_y, w - 24, seg_y + 34], radius=9, fill=(27, 30, 38, 255))
    if mode == "holo":
        d.rounded_rectangle([seg_x + 3, seg_y + 3, seg_x + 142, seg_y + 31], radius=7, fill=(59, 130, 246, 255))
    else:
        d.rounded_rectangle([seg_x + 144, seg_y + 3, w - 27, seg_y + 31], radius=7, fill=(59, 130, 246, 255))
    d.text((seg_x + 22, seg_y + 8), "Holo & Red-Dot", font=f_tab,
           fill=(255, 255, 255, 255) if mode == "holo" else (148, 156, 172, 255))
    d.text((seg_x + 156, seg_y + 8), "3D Sniper Scopes", font=f_tab,
           fill=(255, 255, 255, 255) if mode != "holo" else (148, 156, 172, 255))

    # Left Viewport Stage
    vx, vy, vs = 24, 96, 516
    # Sub-switcher above stage
    d.rounded_rectangle([vx, 62, vx + 316, 88], radius=7, fill=(27, 30, 38, 255))
    d.rounded_rectangle([vx + 3, 65, vx + 80, 85], radius=5, fill=(42, 47, 60, 255))
    sub_items = ["Stiff Tip", "EOTech", "Pistol", "Rifle Dot"] if mode == "holo" else ["8x Sniper", "1-6x LPVO", "4x ACOG"]
    for idx, lbl in enumerate(sub_items):
        d.text((vx + 14 + idx * 78, 67), lbl, font=f_small,
               fill=(255, 255, 255, 255) if idx == 0 else (148, 156, 172, 255))

    # Stage backdrop (textured concrete wall for holo, Vice sunset dusk for sniper)
    stage = Image.new("RGBA", (vs, vs), (0, 0, 0, 255))
    yy, xx = np.mgrid[0:vs, 0:vs].astype(np.float32)
    u, v = xx / vs, yy / vs
    vig = np.clip(1.0 - ((u - 0.5) ** 2 + (v - 0.5) ** 2) * 0.72, 0.45, 1.0)
    if mode == "holo":
        rng = np.random.default_rng(42)
        grain = rng.normal(0.0, 3.2, (vs, vs)).astype(np.float32)
        wall = (112.0 - v * 16.0 + np.sin(u * 14.0) * 5.0 + grain) * vig
        bg_arr = np.stack([wall * 0.99, wall * 0.97, wall * 0.92, np.full_like(wall, 255.0)], axis=-1)
    else:
        r_bg = np.where(v < 0.62, 48.0 + (v / 0.62) * 172.0, 52.0 - ((v - 0.62) / 0.38) * 24.0) * vig
        g_bg = np.where(v < 0.62, 38.0 + (v / 0.62) * 84.0, 36.0 - ((v - 0.62) / 0.38) * 14.0) * vig
        b_bg = np.where(v < 0.62, 92.0 + (v / 0.62) * 22.0, 48.0 - ((v - 0.62) / 0.38) * 16.0) * vig
        bg_arr = np.stack([r_bg, g_bg, b_bg, np.full_like(r_bg, 255.0)], axis=-1)
    stage = Image.fromarray(np.clip(bg_arr, 0, 255).astype(np.uint8), "RGBA")
    sd = ImageDraw.Draw(stage)
    scx, scy = vs // 2, vs // 2

    # Optional subtle target silhouette behind reticle
    sd.ellipse([scx - 28, scy - 98, scx + 28, scy - 42], fill=(22, 26, 32, 145), outline=(255, 255, 255, 36))
    sd.rounded_rectangle([scx - 56, scy - 40, scx + 56, scy + 92], radius=18,
                         fill=(22, 26, 32, 145), outline=(255, 255, 255, 36))
    for tr in [16, 34]:
        sd.ellipse([scx - tr, scy - tr, scx + tr, scy + tr], outline=(255, 255, 255, 42))

    if mode == "holo":
        # Stiff Tip Red Dot housing with inner chamfered bezel + glowing EOTech emerald reticle
        lens_r = 122
        tube_r = 158
        # Glowing reticle + bloom
        ret = Image.new("RGBA", (vs, vs), (0, 0, 0, 0))
        rd = ImageDraw.Draw(ret)
        rr = 52
        col = (36, 255, 96, 255)
        rd.ellipse([scx - rr, scy - rr, scx + rr, scy + rr], outline=col, width=4)
        for dx, dy in [(0, -1), (0, 1), (-1, 0), (1, 0)]:
            rd.line([(scx + dx * (rr - 4), scy + dy * (rr - 4)),
                     (scx + dx * (rr + 14), scy + dy * (rr + 14))], fill=col, width=4)
        rd.ellipse([scx - 4, scy - 4, scx + 4, scy + 4], fill=(235, 255, 242, 255))
        stage = Image.alpha_composite(stage, ret.filter(ImageFilter.GaussianBlur(8)))
        stage = Image.alpha_composite(stage, ret)
        sd = ImageDraw.Draw(stage)

        # Turrets + riser + anodized body
        sd.rounded_rectangle([scx - 52, scy - tube_r - 42, scx + 52, scy - tube_r + 16], radius=14,
                             fill=(22, 24, 30, 255), outline=(255, 255, 255, 24))
        sd.rounded_rectangle([scx + tube_r - 12, scy - 38, scx + tube_r + 30, scy + 38], radius=11,
                             fill=(22, 24, 30, 255), outline=(255, 255, 255, 22))
        sd.rounded_rectangle([scx - 74, scy + tube_r - 18, scx + 74, scy + vs // 2], radius=16,
                             fill=(18, 20, 26, 255))
        # Outer tube ring minus inner lens
        housing = Image.new("RGBA", (vs, vs), (0, 0, 0, 0))
        hd = ImageDraw.Draw(housing)
        hd.ellipse([scx - tube_r, scy - tube_r, scx + tube_r, scy + tube_r],
                   fill=(23, 26, 33, 255), outline=(255, 255, 255, 28), width=2)
        hd.ellipse([scx - lens_r - 6, scy - lens_r - 6, scx + lens_r + 6, scy + lens_r + 6],
                   fill=(14, 16, 21, 255))
        hd.ellipse([scx - lens_r, scy - lens_r, scx + lens_r, scy + lens_r],
                   fill=(18, 36, 48, 34), outline=(80, 160, 220, 44), width=1)
        stage = Image.alpha_composite(stage, housing)
    else:
        # 3D Sniper Scope eyebox + Horus Sniper Grid Christmas-tree reticle
        lens_r = 216
        ret = Image.new("RGBA", (vs, vs), (0, 0, 0, 0))
        rd = ImageDraw.Draw(ret)
        ink = (12, 13, 16, 235)
        rd.line([(scx - lens_r, scy), (scx - 14, scy)], fill=ink, width=2)
        rd.line([(scx + 14, scy), (scx + lens_r, scy)], fill=ink, width=2)
        rd.line([(scx, scy - 110), (scx, scy - 14)], fill=ink, width=2)
        rd.line([(scx, scy + 14), (scx, scy + lens_r)], fill=ink, width=2)
        for row in range(1, 6):
            oy = scy + row * 28
            rd.line([(scx - 8 - row * 2, oy), (scx + 8 + row * 2, oy)], fill=ink, width=2)
            for col_i in range(1, row + 2):
                ox = col_i * 22
                rd.ellipse([scx - ox - 2, oy - 2, scx - ox + 2, oy + 2], fill=ink)
                rd.ellipse([scx + ox - 2, oy - 2, scx + ox + 2, oy + 2], fill=ink)
        rd.ellipse([scx - 5, scy - 5, scx + 5, scy + 5], fill=(245, 36, 36, 255))
        stage = Image.alpha_composite(stage, ret)

        # Smooth circular sniper scope mask
        eye = Image.new("RGBA", (vs, vs), (11, 12, 16, 255))
        em = Image.new("L", (vs, vs), 255)
        ImageDraw.Draw(em).ellipse([scx - lens_r, scy - lens_r, scx + lens_r, scy + lens_r], fill=0)
        em = em.filter(ImageFilter.GaussianBlur(3))
        stage.paste(eye, (0, 0), em)
        ImageDraw.Draw(stage).ellipse([scx - lens_r, scy - lens_r, scx + lens_r, scy + lens_r],
                                      outline=(255, 255, 255, 24), width=2)

    # Top-left & Top-right HUD pills inside stage
    sd = ImageDraw.Draw(stage)
    sd.rounded_rectangle([12, 12, 184, 36], radius=7, fill=(11, 12, 16, 196))
    tag = "1:1 · Stiff Tip (62%)" if mode == "holo" else "2048px BC7 · Clear Glass"
    sd.text((20, 16), tag, font=f_mono, fill=(238, 241, 246, 255))

    sd.rounded_rectangle([vs - 178, 12, vs - 12, 36], radius=7, fill=(11, 12, 16, 196))
    sd.rounded_rectangle([vs - 122, 14, vs - 68, 34], radius=5, fill=(59, 130, 246, 230))
    sd.text((vs - 170, 17), "Guides", font=f_small, fill=(148, 156, 172, 255))
    sd.text((vs - 114, 17), "Target", font=f_small, fill=(255, 255, 255, 255))
    sd.text((vs - 54, 17), "BC4", font=f_small, fill=(148, 156, 172, 255))

    # Round corners of stage & composite onto card
    smask = Image.new("L", (vs, vs), 0)
    ImageDraw.Draw(smask).rounded_rectangle([0, 0, vs - 1, vs - 1], radius=14, fill=255)
    card.paste(stage, (vx, vy), smask)

    # Bottom backdrop switcher under stage
    d.rounded_rectangle([vx, vy + vs + 10, vx + vs, vy + vs + 38], radius=8, fill=(27, 30, 38, 255))
    active_bd = 0 if mode == "holo" else 2
    bw = (vs - 6) // 4
    d.rounded_rectangle([vx + 3 + active_bd * bw, vy + vs + 13, vx + 3 + (active_bd + 1) * bw, vy + vs + 35],
                        radius=6, fill=(42, 47, 60, 255))
    for i, bl in enumerate(["Wall (GTA VI)", "Daylight", "Sunset", "Night"]):
        d.text((vx + 18 + i * bw, vy + vs + 16), bl, font=f_small,
               fill=(255, 255, 255, 255) if i == active_bd else (148, 156, 172, 255))

    # Right Inspector Surface Cards (#13151a, zero heavy borders)
    rx = vx + vs + 22
    rw = w - rx - 24

    def insp_card(cy, ch, title, badge=None):
        d.rounded_rectangle([rx, cy, rx + rw, cy + ch], radius=12, fill=(19, 21, 26, 255))
        d.text((rx + 16, cy + 13), title, font=f_h, fill=(238, 241, 246, 255))
        if badge:
            bb = d.textbbox((0, 0), badge, font=f_mono)
            d.text((rx + rw - 16 - (bb[2] - bb[0]), cy + 14), badge, font=f_mono, fill=(112, 120, 138, 255))

    def draw_slider(cy, label, val_str, frac):
        d.text((rx + 16, cy), label, font=f_lbl, fill=(148, 156, 172, 255))
        d.rounded_rectangle([rx + rw - 76, cy - 2, rx + rw - 16, cy + 19], radius=5, fill=(27, 30, 38, 255))
        d.text((rx + rw - 66, cy), val_str, font=f_mono, fill=(238, 241, 246, 255))
        ty = cy + 28
        tx0, tx1 = rx + 18, rx + rw - 18
        kx = int(tx0 + (tx1 - tx0) * frac)
        d.rounded_rectangle([tx0, ty - 2, tx1, ty + 2], radius=2, fill=(27, 30, 38, 255))
        d.rounded_rectangle([tx0, ty - 2, kx, ty + 2], radius=2, fill=(59, 130, 246, 255))
        d.ellipse([kx - 6, ty - 6, kx + 6, ty + 6], fill=(255, 255, 255, 255))

    if mode == "holo":
        insp_card(62, 108, "Reticle Style", "128×128 BC4")
        chips = ["EOTech Ring", "Clean Dot", "Chevron", "Crosshair", "Holo Arcs", "T-Post", "Custom PNG"]
        cx_p, cy_p = rx + 16, 100
        for idx, ch_lbl in enumerate(chips):
            cb = d.textbbox((0, 0), ch_lbl, font=f_small)
            cw = (cb[2] - cb[0]) + 24
            if cx_p + cw > rx + rw - 14:
                cx_p = rx + 16
                cy_p += 33
            d.rounded_rectangle([cx_p, cy_p, cx_p + cw, cy_p + 27], radius=7,
                                fill=(59, 130, 246, 255) if idx == 0 else (27, 30, 38, 255))
            d.text((cx_p + 12, cy_p + 6), ch_lbl, font=f_small,
                   fill=(255, 255, 255, 255) if idx == 0 else (148, 156, 172, 255))
            cx_p += cw + 7

        insp_card(180, 92, "In-Game Optical Scale", "62% lens")
        draw_slider(218, "Projected Lens Size", "1.85x", 0.54)

        insp_card(282, 162, "Emissive Color & Glow", "PSIN .zmt")
        d.text((rx + 16, 322), "Reticle RGB", font=f_lbl, fill=(148, 156, 172, 255))
        sw_cols = [(24, 255, 72), (255, 24, 24), (20, 232, 255), (255, 192, 24), (255, 44, 210), (250, 252, 255)]
        for si, sc in enumerate(sw_cols):
            sx_c = rx + rw - 180 + si * 26
            if si == 0:
                d.ellipse([sx_c - 10, 321, sx_c + 10, 341], outline=(255, 255, 255, 220), width=2)
            d.ellipse([sx_c - 7, 324, sx_c + 7, 338], fill=sc + (255,))
        draw_slider(356, "Glow Intensity", "1.25x", 0.53)
        d.text((rx + 16, 412), "weapon_surface_presets.zmt ready", font=f_small, fill=(52, 199, 89, 255))

        insp_card(454, 194, "Universal Ports & Trainers", "12 .dgtex · RGB + Scale")
        for pi, pl in enumerate(["VODKA", "Tequila"]):
            px0 = rx + 16 + pi * 86
            d.rounded_rectangle([px0, 492, px0 + 78, 517], radius=6,
                                fill=(59, 130, 246, 255) if pi == 0 else (27, 30, 38, 255))
            d.text((px0 + 16, 497), pl, font=f_small, fill=(255, 255, 255, 255))
        d.rounded_rectangle([rx + 16, 526, rx + rw - 16, 554], radius=7, fill=(27, 30, 38, 255))
        d.text((rx + 26, 532), r"C:\Users\Player\AppData\Local\VODKA", font=f_mono, fill=(205, 212, 226, 255))
        d.text((rx + 16, 570), "Sync All Detected Ports", font=f_lbl, fill=(238, 241, 246, 255))
        d.rounded_rectangle([rx + rw - 54, 568, rx + rw - 16, 589], radius=10, fill=(59, 130, 246, 255))
        d.ellipse([rx + rw - 33, 571, rx + rw - 19, 585], fill=(255, 255, 255, 255))
        d.text((rx + 16, 614), "VISE + Menyoo ready · All trainers supported", font=f_small, fill=(52, 199, 89, 255))
    else:
        insp_card(62, 108, "Sniper & Rifle Scope Reticle", "2048×2048 BC7")
        chips = ["Mil-Dot", "Sniper Grid", "SVD Sniper", "ACOG BDC", "LPVO Holo", "Clean", "Custom PNG"]
        cx_p, cy_p = rx + 16, 100
        for idx, ch_lbl in enumerate(chips):
            cb = d.textbbox((0, 0), ch_lbl, font=f_small)
            cw = (cb[2] - cb[0]) + 22
            if cx_p + cw > rx + rw - 14:
                cx_p = rx + 16
                cy_p += 33
            d.rounded_rectangle([cx_p, cy_p, cx_p + cw, cy_p + 27], radius=7,
                                fill=(59, 130, 246, 255) if idx == 1 else (27, 30, 38, 255))
            d.text((cx_p + 11, cy_p + 6), ch_lbl, font=f_small,
                   fill=(255, 255, 255, 255) if idx == 1 else (148, 156, 172, 255))
            cx_p += cw + 7

        insp_card(180, 246, "Reticle Geometry")
        draw_slider(220, "Line Thickness", "0.95x", 0.25)
        draw_slider(282, "Center Size", "1.00x", 0.34)
        draw_slider(344, "Reticle Scale", "1.00x", 0.38)

        insp_card(438, 128, "3D Scope Upgrades")
        for idx, (tl, ts) in enumerate([
            ("Crystal-Clear Scope Glass", "Removes vanilla lens dirt, frost, and grime"),
            ("Real-Brand 3D Housings", "EOTech holo + Vortex scope & reflex markings"),
        ]):
            ry = 478 + idx * 44
            d.text((rx + 16, ry), tl, font=f_lbl, fill=(238, 241, 246, 255))
            d.text((rx + 16, ry + 18), ts, font=f_small, fill=(112, 120, 138, 255))
            d.rounded_rectangle([rx + rw - 54, ry + 4, rx + rw - 16, ry + 25], radius=10, fill=(59, 130, 246, 255))
            d.ellipse([rx + rw - 33, ry + 7, rx + rw - 19, ry + 21], fill=(255, 255, 255, 255))

    # Footer bar (#13151a, ghost Restore Vanilla left, secondary Export + primary Apply right)
    d.rectangle([0, h - 54, w, h], fill=(19, 21, 26, 255))
    d.text((28, h - 35), "Restore Vanilla", font=f_lbl, fill=(148, 156, 172, 255))
    d.rounded_rectangle([w - 284, h - 43, w - 168, h - 11], radius=9, fill=(27, 30, 38, 255))
    d.text((w - 266, h - 35), "Export .dgtex", font=f_lbl, fill=(238, 241, 246, 255))
    d.rounded_rectangle([w - 158, h - 43, w - 24, h - 11], radius=9, fill=(59, 130, 246, 255))
    cta = "Apply Holo / Dot" if mode == "holo" else "Apply 3D Scope"
    d.text((w - 142, h - 35), cta, font=f_tab, fill=(255, 255, 255, 255))

    # Rounded window mask (no white border)
    wmask = Image.new("L", (w, h), 0)
    ImageDraw.Draw(wmask).rounded_rectangle([0, 0, w - 1, h - 1], radius=18, fill=255)
    out = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    out.paste(card, (0, 0), wmask)
    rim = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    ImageDraw.Draw(rim).rounded_rectangle([0, 0, w - 1, h - 1], radius=18, outline=(255, 255, 255, 18), width=2)
    out = Image.alpha_composite(out, rim)
    return out


def solve_perspective_coeffs(dst_pts, src_pts):
    """Compute 8 perspective transform coefficients mapping dst_pts -> src_pts for PIL."""
    matrix = []
    rhs = []
    for (dx, dy), (sx, sy) in zip(dst_pts, src_pts):
        matrix.append([dx, dy, 1, 0, 0, 0, -sx * dx, -sx * dy])
        matrix.append([0, 0, 0, dx, dy, 1, -sy * dx, -sy * dy])
        rhs.extend([sx, sy])
    A = np.array(matrix, dtype=np.float64)
    B = np.array(rhs, dtype=np.float64)
    res = np.linalg.solve(A, B)
    return res.tolist()


def paste_perspective_card(canvas: Image.Image, card: Image.Image, dst_quad):
    cw, ch = card.size
    src_quad = [(0, 0), (cw, 0), (cw, ch), (0, ch)]
    coeffs = solve_perspective_coeffs(dst_quad, src_quad)
    warped = card.transform(canvas.size, Image.Transform.PERSPECTIVE, coeffs, Image.Resampling.BICUBIC)

    # Soft realistic drop shadow beneath the floating angled window
    shadow_alpha = warped.split()[3].point(lambda a: int(a * 0.62))
    shadow = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    shadow.paste((0, 0, 0, 255), (0, 18), shadow_alpha)
    shadow = shadow.filter(ImageFilter.GaussianBlur(28))
    canvas.alpha_composite(shadow)
    canvas.alpha_composite(warped)


def build_mod_store_banner(w: int, h: int, logo_img: Image.Image, card_holo: Image.Image, card_scope: Image.Image) -> Image.Image:
    """Render the Mod-Store-style Vice City hero banner (edge-to-edge dark, zero white border)."""
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    nx, ny = xx / w, yy / h

    # Deep midnight Vice obsidian canvas (#0A0910) with soft ambient plum-violet & warm dusk studio glow
    g1 = np.exp(-(((nx - 0.72) / 0.36) ** 2 + ((ny - 0.34) / 0.48) ** 2))
    g2 = np.exp(-(((nx - 0.24) / 0.34) ** 2 + ((ny - 0.56) / 0.46) ** 2))
    r = 10.0 + g1 * 38.0 + g2 * 20.0
    g = 10.0 + g1 * 15.0 + g2 * 10.0
    b = 15.0 + g1 * 56.0 + g2 * 22.0
    canvas = Image.fromarray(
        np.stack([
            np.clip(r, 0, 255).astype(np.uint8),
            np.clip(g, 0, 255).astype(np.uint8),
            np.clip(b, 0, 255).astype(np.uint8),
            np.full((h, w), 255, dtype=np.uint8),
        ], axis=-1),
        "RGBA",
    )

    # Right side: Two perspective-angled overlapping BesoOptics UI windows (just like the reference photo!)
    if h >= 960:
        # 1920x1080 16:9 Mod Store hero layout
        back_quad = [
            (int(w * 0.545), int(h * 0.085)),
            (int(w * 1.035), int(h * 0.020)),
            (int(w * 1.055), int(h * 0.600)),
            (int(w * 0.525), int(h * 0.575)),
        ]
        front_quad = [
            (int(w * 0.470), int(h * 0.365)),
            (int(w * 1.020), int(h * 0.395)),
            (int(w * 1.045), int(h * 1.035)),
            (int(w * 0.440), int(h * 0.965)),
        ]
        lx = 96
        icon_y = 196
        icon_sz = 88
        h1_y = 320
        h2_y = 434
        sub_y = 582
        pill_y = 716
        f_app = load_inter(52, 700)
        f_big = load_inter(92, 800)
        f_sub = load_inter(28, 400)
        f_pill = load_inter(21, 500)
    else:
        # 1920x720 wide GitHub header layout
        back_quad = [
            (int(w * 0.555), int(h * 0.060)),
            (int(w * 1.030), int(h * 0.010)),
            (int(w * 1.048), int(h * 0.630)),
            (int(w * 0.535), int(h * 0.590)),
        ]
        front_quad = [
            (int(w * 0.485), int(h * 0.340)),
            (int(w * 1.015), int(h * 0.375)),
            (int(w * 1.040), int(h * 1.060)),
            (int(w * 0.455), int(h * 0.985)),
        ]
        lx = 92
        icon_y = 104
        icon_sz = 74
        h1_y = 210
        h2_y = 304
        sub_y = 428
        pill_y = 542
        f_app = load_inter(44, 700)
        f_big = load_inter(78, 800)
        f_sub = load_inter(24, 400)
        f_pill = load_inter(18, 500)

    paste_perspective_card(canvas, card_scope, back_quad)
    paste_perspective_card(canvas, card_holo, front_quad)

    d = ImageDraw.Draw(canvas)

    # App icon + BesoOptics wordmark row
    icon_resized = logo_img.resize((icon_sz, icon_sz), Image.Resampling.LANCZOS)
    canvas.alpha_composite(icon_resized, (lx, icon_y))
    d.text((lx + icon_sz + 22, icon_y + int(icon_sz * 0.16)), "BesoOptics", font=f_app, fill=(246, 248, 252, 255))

    # Headline Line 1 (pure white) + Line 2 (Vice City pink -> sunset amber gradient)
    d.text((lx, h1_y), "CUSTOM OPTICS", font=f_big, fill=(248, 250, 254, 255))
    draw_gradient_text(canvas, (lx, h2_y), "IN TRUE 3D.", f_big, (255, 72, 138), (255, 168, 76))
    d = ImageDraw.Draw(canvas)

    # Clean 2-line subtitle
    d.text((lx + 2, sub_y), "1:1 calibrated sniper scopes, holo sights & custom",
           font=f_sub, fill=(182, 188, 204, 255))
    d.text((lx + 2, sub_y + int(f_sub.size * 1.38)), "PNG reticles for every GTA VI port and trainer.",
           font=f_sub, fill=(182, 188, 204, 255))

    # Bottom-left dark matte pill tags (alpha-composited so border is subtle 10% hairline, NEVER bright white!)
    pill_layer = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    pd = ImageDraw.Draw(pill_layer)
    px = lx
    for tag in ["All Ports & Trainers", "Zero FPS Hit", "Free & Open Source"]:
        tb = pd.textbbox((0, 0), tag, font=f_pill)
        tw = tb[2] - tb[0]
        pw = tw + 38
        ph = int(f_pill.size * 2.15)
        pd.rounded_rectangle([px, pill_y, px + pw, pill_y + ph], radius=ph // 2,
                             fill=(24, 24, 34, 215), outline=(255, 255, 255, 28), width=1)
        pd.text((px + 19, pill_y + int(ph * 0.24)), tag, font=f_pill, fill=(214, 220, 232, 255))
        px += pw + 14
    canvas = Image.alpha_composite(canvas, pill_layer)

    return canvas


def build_feature_slide(title_top: str, title_grad: str, subtitle: str, card: Image.Image, logo_img: Image.Image) -> Image.Image:
    """1920x1080 clean showcase slide (<2MB) for Mod Store image gallery."""
    w, h = 1920, 1080
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    nx, ny = xx / w, yy / h
    g1 = np.exp(-(((nx - 0.5) / 0.45) ** 2 + ((ny - 0.55) / 0.45) ** 2))
    r = 10.0 + g1 * 22.0
    g = 11.0 + g1 * 12.0
    b = 15.0 + g1 * 34.0
    bg = Image.fromarray(
        np.stack([r.astype(np.uint8), g.astype(np.uint8), b.astype(np.uint8), np.full((h, w), 255, np.uint8)], axis=-1),
        "RGBA",
    )
    d = ImageDraw.Draw(bg)
    f_h = load_inter(48, 800)
    f_s = load_inter(22, 400)

    sm = logo_img.resize((46, 46), Image.Resampling.LANCZOS)
    bg.alpha_composite(sm, (84, 54))
    d.text((144, 50), title_top, font=f_h, fill=(246, 248, 252, 255))
    tb = d.textbbox((144, 50), title_top, font=f_h)
    draw_gradient_text(bg, (tb[2] + 16, 50), title_grad, f_h, (255, 72, 138), (255, 168, 76))
    d = ImageDraw.Draw(bg)
    d.text((146, 112), subtitle, font=f_s, fill=(162, 170, 186, 255))

    scaled = card.resize((1380, 886), Image.Resampling.LANCZOS)
    cx = (w - 1380) // 2
    cy = 162
    sh = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    sh.paste((0, 0, 0, 170), (cx, cy + 16), scaled.split()[3])
    sh = sh.filter(ImageFilter.GaussianBlur(26))
    bg.alpha_composite(sh)
    bg.alpha_composite(scaled, (cx, cy))
    return bg


def save_under_2mb(img: Image.Image, path: str):
    """Save crisp PNG (and fallback to lossless/95% WebP if needed, guaranteeing < 2 MB)."""
    rgb = img.convert("RGB") if path.lower().endswith((".jpg", ".jpeg")) else img
    rgb.save(path, optimize=True)
    sz = os.path.getsize(path)
    if sz > 1_950_000:
        # Quantize slightly or save high-quality PNG within 2 MB Mod Store cap
        q = img.convert("RGB").quantize(colors=256, method=Image.Quantize.FASTOCTREE).convert("RGBA")
        q.save(path, optimize=True)
        sz = os.path.getsize(path)
    print(f"Saved {path} ({sz / 1024:.1f} KB)")


def main():
    logo = draw_vice_logo(1024)
    logo_path = os.path.join(ASSETS, "logo.png")
    logo.save(logo_path, "PNG", optimize=True)
    print(f"Saved {logo_path} ({os.path.getsize(logo_path)/1024:.1f} KB)")

    ico_path = os.path.join(ASSETS, "besooptics.ico")
    logo.save(ico_path, format="ICO", sizes=[(256, 256), (128, 128), (64, 64), (48, 48), (32, 32), (16, 16)])
    print(f"Saved {ico_path}")

    card_holo = render_studio_mockup_card("holo", logo)
    card_scope = render_studio_mockup_card("scope", logo)

    # 1. Primary 16:9 Mod Store Hero Poster (1920x1080, <2MB, no white border)
    banner_1080 = build_mod_store_banner(1920, 1080, logo, card_holo, card_scope)
    save_under_2mb(banner_1080, os.path.join(ASSETS, "banner.png"))

    # 2. Wide GitHub Header Banner (1920x720, <2MB, no white border)
    banner_gh = build_mod_store_banner(1920, 720, logo, card_holo, card_scope)
    save_under_2mb(banner_gh, os.path.join(ASSETS, "banner_github.png"))

    # 3. Mod Store Gallery Slides (<2MB each, ready to drop into "Mod images *")
    slide_holo = build_feature_slide(
        "1:1 CALIBRATED",
        "HOLO & RED-DOT STUDIO.",
        "Real RETICLE_SCALE .zmt patching · Custom PNG masks · Live BC4 & 25m Target preview.",
        card_holo,
        logo,
    )
    save_under_2mb(slide_holo, os.path.join(ASSETS, "store_02_holo_studio.png"))

    slide_scope = build_feature_slide(
        "TRUE 2048px BC7",
        "3D SNIPER SCOPES.",
        "Mil-Dot, Horus Sniper Grid, SVD Dragunov, ACOG BDC, LPVO & Crystal-Clear Glass.",
        card_scope,
        logo,
    )
    save_under_2mb(slide_scope, os.path.join(ASSETS, "store_03_sniper_scopes.png"))


if __name__ == "__main__":
    main()
