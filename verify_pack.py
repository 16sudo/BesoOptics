#!/usr/bin/env python3
"""Verify every generated .dgtex in release-files/presets against stock ttdb_weapons.ttpf."""

from __future__ import annotations

import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT / "tools"))

import dgtex  # noqa: E402
import ttpf  # noqa: E402

STOCK_POOL = pathlib.Path(r"D:\Games\Grand Theft Auto VI\game\data\ttdb\weapons\ttdb_weapons.ttpf")
PRESETS = ROOT / "release-files" / "presets"

EXPECTED = {
    "reticles/01_Tactical_MilDot/scope_reticle_custom.dgtex": 0x77C57BD636C982CB,
    "reticles/02_ACOG_BDC_Chevron/scope_reticle_custom.dgtex": 0x77C57BD636C982CB,
    "reticles/03_LPVO_Razor_Holo/scope_reticle_custom.dgtex": 0x77C57BD636C982CB,
    "reticles/04_Clean_Precision/scope_reticle_custom.dgtex": 0x77C57BD636C982CB,
    "optional_clear_glass/scope_glass_crystal_clear.dgtex": 0x6D26F6D6E053DD4E,
    "optional_real_brands/optic_holo01_eotech.dgtex": 0xD428217E824F0A5D,
    "optional_real_brands/optic_scope01_vortex.dgtex": 0x152091A95541DA1B,
    "optional_real_brands/optic_dot02_vortex.dgtex": 0x24D78443894225EA,
}


def main() -> int:
    pool = ttpf.read_pool_directory(STOCK_POOL)
    expected_rel = r"data\ttdb\weapons\ttdb_weapons.ttpf"
    for rel, expected_key in EXPECTED.items():
        path = PRESETS / rel
        assert path.is_file(), f"Missing .dgtex: {path}"
        parsed = dgtex.read_dgtex(path)
        assert parsed["action"] == dgtex.REPLACE, f"{rel}: wrong action {parsed['action']}"
        assert parsed["key"] == expected_key, f"{rel}: key mismatch 0x{parsed['key']:016X}"
        assert parsed["pool_rel"] == expected_rel, f"{rel}: wrong pool_rel {parsed['pool_rel']}"
        assert expected_key in pool["index_of"], f"{rel}: key missing in stock pool"
        info = ttpf.descriptor_fields(pool["records"][pool["index_of"][expected_key]])
        layout = ttpf.Layout(info["width"], info["height"], info["mips"], info["format"], parsed["align"])
        assert len(parsed["data"]) == layout.size, f"{rel}: size {len(parsed['data'])} != {layout.size}"
        print(f"  [VERIFIED] {rel:58s} 0x{expected_key:016X} {info['width']}x{info['height']} ({path.stat().st_size:,} B)")
    print(f"\nPASS: all {len(EXPECTED)}/{len(EXPECTED)} .dgtex files verified.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
