# GTA VI 1.0.2.1 — long / sniper scopes: files and textures

Reference for `w_at_optic_scope_01..04` and `w_at_optic_scopeinner_01`.
All texture keys are in `data\ttdb\weapons\ttdb_weapons.ttpf`; all models are in
`data.rpf/models/weapons.rpf/`.

## Short version

- The four scopes are **housings only**. The reticle plane, lens glass and inner tube
  are the single shared model `w_at_optic_scopeinner_01` (there is no `scopeinner_02..04`).
- Every scope LOD binds the same texture keys, so one `.dgtex` replaces the texture everywhere.
- Reticle key: `0x77C57BD636C982CB` (2048x2048 BC7_UNORM_SRGB, 10 mips, mode 0, 64 KiB tile).
  Glass key: `0x6D26F6D6E053DD4E` (2048x512 BC7_UNORM_SRGB, 8 mips, mode 0, 64 KiB tile).
- BesoOptics already ships presets for both keys, so the existing 3D scope reticle, glass
  and `scope_01` Vortex marking presets already apply to all four sniper scopes.
- Per-scope reticles are not a texture-level thing: all four share one inner model and one
  reticle key. Different reticles per scope would need a model/feature edit, not a new .dgtex.

## Models

| model | files | glTF size (X × Y × Z) | role |
|---|---|---|---|
| `w_at_optic_scope_01` | `.zft` + `_hi`, `_mid` | 0.157 × 0.069 × 0.045 m | housing, carries FLEXOR decals |
| `w_at_optic_scope_02` | `.zft` + `_hi`, `_mid` | 0.218 × 0.073 × 0.061 m | housing, no decals |
| `w_at_optic_scope_03` | `.zft` + `_hi`, `_mid` | 0.254 × 0.064 × 0.057 m | housing, no decals |
| `w_at_optic_scope_04` | `.zft` + `_hi`, `_mid` | 0.356 × 0.068 × 0.062 m | housing, no decals |
| `w_at_optic_scopeinner_01` | `.zdr` + `_hi`, `_mid` | 0.151 × 0.0145 × 0.0145 m | inner tube + reticle + lens |

`names.txt` has exactly these models (plus `_hi` / `_mid`); `vicerpf refs` shows every
scope model used by `models/weapons.rpf/weapons.zmt`, `_common/weaponmodinfo.zmt` and the
weapon interaction-bounds metadata.

## w_at_optic_scopeinner_01

Drawable `w_at_optic_scopeinner_01.#dr`, three shaders / three primitives:

| shader | hash | primitive | material |
|---|---|---|---|
| 0 | `0x9A1C2A40` | tube, 1656 verts / 809 tris, x = 0..149.4 mm | inner tube |
| 1 | `0x706A491E` | 75 verts / 50 tris, x = 149.3..149.4 mm, r ≈ 4.9 mm | **reticle plane** |
| 2 | `0x706A491E` | 318 verts / 106 tris, x = 148.5..149.4 mm, r = 7.2 mm | **objective lens glass** |

### Shader 1 — reticle

| param | key | format | size | mips | mode | note |
|---|---|---|---|---|---|---|
| `0xC8E8C282` | `0x77C57BD636C982CB` | BC7_UNORM_SRGB | 2048x2048 | 10 | 0 | **reticle** (alpha crosshair, duplex posts) |
| `0x739E3D0D` | `0x59932052CC65CBEE` | BC1_UNORM | 4x4 | 1 | 2 | dummy |
| `0x2F4646CF` | `0x5D7A3A87CC19967D` | — | — | — | — | not in any `.ttpf` (engine fallback) |
| `0xC6F46E79` | `0x83A749F8266C8342` | BC7_UNORM | 4x4 | 1 | 2 | dummy |
| `0x1E77BF4C` | `0x984614F3CA6C6FD5` | BC1_UNORM | 4x4 | 1 | 2 | dummy |
| `0x7F794826` | `0x3FB347DACE547EF9` | format 65 | 4x4 | 1 | 2 | dummy |

### Shader 2 — lens glass

| param | key | format | size | mips | mode | note |
|---|---|---|---|---|---|---|
| `0xC8E8C282` | `0x6D26F6D6E053DD4E` | BC7_UNORM_SRGB | 2048x512 | 8 | 0 | **glass** (brown dirt/frost overlay, alpha) |
| `0x739E3D0D` | `0x59932052CC65CBEE` | BC1_UNORM | 4x4 | 1 | 2 | dummy |
| `0x2F4646CF` | `0x5D7A3A87CC19967D` | — | — | — | — | engine fallback |
| `0xC6F46E79` | `0x0FDE9A46215585EC` | BC7_UNORM | 512x128 | 6 | 4 | glass specular strip |
| `0x1E77BF4C` | `0x05A3A0C1805784A5` | BC7_UNORM | 256x512 | 7 | 6 | glass normal |
| `0x7F794826` | `0xA5D64A3FA8469332` | BC1_UNORM | 128x256 | 6 | 4 | lens mask gradient |

### Shader 0 — inner tube

`0x4AFA6C525B955E6C` BC1_UNORM_SRGB 4x4 diffuse, `0x984614F3CA6C6FD5` BC1_UNORM 4x4 normal,
`0x59932052CC65CBEE` 4x4 param, `0x99FBFCA3392B242A` BC7_UNORM 256x256 6 mips specular.

`_hi` and `_mid` bind the exact same keys.

## Scope housings

Each housing has two shaders (`0xE68A4A98` and `0x348B6795`) with the same four texture slots:

| slot | scope_01 | scope_02 | scope_03 | scope_04 |
|---|---|---|---|---|
| `0xC6F46E79` surface / decal | `0x152091A95541DA1B` 1024x512 BC7 m8 mode 4 (FLEXOR + FXR0983797 in B) | `0x78F31B16017F7112` 2048x512 BC7 m8 mode 0 | `0x6C3D1368EFFA3C24` 2048x512 BC7 m8 mode 0 | `0xA7816FF64DD62778` 2048x512 BC7 m8 mode 0 |
| `0x1E77BF4C` normal | `0xA6DCE51D7FF651E3` 1024x512 BC7 m8 mode 4 | `0x37656B8BBF6E62AE` 2048x512 BC7 m8 mode 0 | `0x65DACD3EF64EBD0D` 2048x512 BC7 m8 mode 0 | `0x6800000BFDAC5B21` 2048x512 BC7 m8 mode 0 |
| `0x739E3D0D` surface detail | `0xA88D57B6D7C7C233` 1024x512 BC7 m8 mode 4 | `0xE3B743B3CA9AE3D2` 2048x512 BC7 m8 mode 0 | `0x54863D9BEF8A6E4A` 2048x512 BC7 m8 mode 0 | `0x5D0777448858978C` 2048x512 BC7 m8 mode 0 |
| `0x8ADB8480` mask | `0x4D353C1A3BB87C27` 1024x512 BC4 m8 mode 4 | `0x5D7A3A87CC19967D` shared fallback | same | same |

- Channel layout of the `0xC6F46E79` maps: R ≈ 0 (metallic/AO), G = body detail/cavity
  (mean ~110-139), B = decal channel (flat 127 ± 3).
- Only `scope_01` has decals: `0x152091A95541DA1B` has ~1.6k B-channel pixels at ~250
  (the `FLEXOR` badge, the `FXR0983797` serial, and a few marks). scope_02/03/04 have a
  flat B channel (max 130-132) and no text in R or G, so there is nothing to rebrand there.
- The `_hi` / `_mid` LODs of every scope bind identical keys.

## Attachment wiring (metadata)

`weaponmodinfo.zmt` entries that point at a scope model:

| model | mod hash | group | model id (`_0xE7CB9E1B`) | `_0x72F5E33E` |
|---|---|---|---|---|
| `w_at_optic_scope_01` | `0x04C2BB40`, `0x9B3B36B0` | `0xFD9DD34E` / `0x6E7C3917` | `0xB460DE62615DB0D7` | `0x50F3F6DC` |
| `w_at_optic_scope_02` | `0x8FE64F36`, `0xB374A6DF` | `0xFD9DD34E` / `0x6E7C3917` | `0x977D14C481819EF0` | `0xEFCB8402` |
| `w_at_optic_scope_03` | `0xB2DD324F`, `0x3955159C` | `0xFD9DD34E` | `0x74B49F3437F34E83` | `0x181A2012` / `0xF50447D6` |
| `w_at_optic_scope_04` | `0xEA30376E` | `0xFD9DD34E` | `0xD3EB07CB91513F75` | `0x208AC54E` |

- All four sniper `weaponinfo.zmt` files (`weapon_sniper_service`, `weapon_sniper_heavy`,
  `weapon_sniper_country`, `weapon_sniper_hunter`) list the first hash of each scope:
  `0x04C2BB40`, `0x8FE64F36`, `0xB2DD324F`, `0xEA30376E`.
- Each one maps to a `_0xA5791C62` block keyed `0x42BC3946` / `0xEA02B564` / `0xDC1E3E4B`
  / `0xFA933EE2`, which sets `_0xF4E53011` = 0.035 / 0.04 / 0.045 / 0.05 and adds one
  `_0x80FEED23` entry: `0xCD719C96`, `0xFC6D72B8`, `0x23A99E1C`, `0xD6AB8DD1`.
- Each of those `_0x80FEED23` entries points at feature `0xF59220C7`, which
  `weaponfeatureinfos.zmt` resolves to `w_at_optic_scopeinner_01` (model id
  `0x784071D57EA83706`). Their `_0x4817BD79` values are 100 / 150 / 250 / 400. The same
  table also has `0xD28F1070` (250), not referenced by the sniper weaponinfo files.
- `weapon_heavy_gpmg` embeds its own `w_at_optic_scope_01` mod entry (`0xCC57AE73`,
  model id `0xB460DE62615DB0D7`), so it renders through the same scopeinner model.
- `0x5D7A3A87CC19967D` and `0x1E2C9340E14A7D07` are not present in any `.ttpf` under
  `data\ttdb`; they are engine fallbacks, not editable textures.

## What BesoOptics already covers

| preset file | key | target | ships for |
|---|---|---|---|
| `reticles/01..04/scope_reticle_custom.dgtex` | `0x77C57BD636C982CB` | scopeinner_01 reticle | all 4 sniper scopes |
| `optional_clear_glass/scope_glass_crystal_clear.dgtex` | `0x6D26F6D6E053DD4E` | scopeinner_01 glass | all 4 sniper scopes |
| `optional_real_brands/optic_scope01_vortex.dgtex` | `0x152091A95541DA1B` | scope_01 decal mask | scope_01 only |

No new keys are needed for the long scopes: reticle, glass and the only decalled housing
texture are already in `release-files/presets` and verified by `verify_pack.py`.
scope_02/03/04 have no decal channel content, so `optional_real_brands` is complete.

## Re-extract

```python
# loose RSC model (write stdout as bytes; PowerShell ">" would re-encode it)
import subprocess, pathlib
out = subprocess.run([r"D:\tools\vicerpf\bin\vicerpf-v0.16.0-windows-x64\vicerpf.exe",
                      "cat", "data.rpf/models/weapons.rpf/w_at_optic_scope_02.zft", "--loose"],
                     capture_output=True, check=True).stdout
pathlib.Path("w_at_optic_scope_02.loose.zft").write_bytes(out)
```

```python
# slot dump
import sys, struct, pathlib
sys.path.insert(0, "tools")
import zdr, rsc8, drawable_write as dw

raw = pathlib.Path("w_at_optic_scope_02.loose.zft").read_bytes()
r = zdr.Resource(raw[16:], struct.unpack_from("<I", raw, 8)[0] & rsc8.SYSTEM_SIZE_MASK)
dr = None
for off in range(0, len(r.sys) - 8, 4):
    q = struct.unpack_from("<Q", r.sys, off)[0]
    if not 0x50000000 <= q < 0x50000000 + len(r.sys):
        continue
    try:
        cand = zdr.Drawable(r, q - 0x50000000)
    except Exception:
        continue
    if cand.name == "w_at_optic_scope_02.#ft":
        dr = cand
        break
shaders = r.sp(dr.group + 16)
for i in range(dr.shader_count):
    for param, asset in dw.texture_records(r, r.sp(shaders + i * 8)).items():
        if asset:
            print(hex(dr.shader_names[i]), hex(param), hex(zdr.u64(r.sys, asset + 8)))
```

```powershell
# scope texture to PNG
vicerpf convert "D:\Games\Grand Theft Auto VI\game\data\ttdb\weapons\ttdb_weapons.ttpf\77c57bd636c982cb" -o out
```

Slot names used above (`0xC6F46E79`, `0x1E77BF4C`, `0x739E3D0D`, `0x8ADB8480`) are the raw
shader parameter hashes from `drawable_write.texture_records`; the 2048x2048 reticle's param
is `0xC8E8C282`.
