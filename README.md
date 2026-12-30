<p align="center">
  <img src="assets/banner_github.png" alt="BesoOptics" width="100%" />
</p>

# BesoOptics

Custom scopes, holos, and red dots for GTA VI (1.0.2.1).

BesoOptics writes native `DGTX v2` textures and patches the reticle color and scale values in your game's `weapon_surface_presets.zmt` instead of drawing a 2D overlay. The sights stay 3D, so sway, parallax, and depth work like stock. No FPS cost.

## Download

Grab `BesoOptics-v2.3.0.zip` from the [Releases](../../releases) page. Everything you need is in the archive. No game assets are bundled.

## Requirements

- A GTA VI PC runner (VODKA, Tequila, Victory, LARP, etc.)
- [VISE](https://github.com/letilav0/VISE) installed in your runner folder:
  - `plugins\vise-textures.asi` for custom scope and holo textures
  - `plugins\vise-vfs.asi` for custom RGB colors and optical scaling

## Install

1. Extract the zip anywhere.
2. Run `BesoOptics.exe`. It looks for your VODKA or Tequila folder automatically; click **Browse** if it misses.
3. Pick a reticle, build one in **Sandbox**, or drop a PNG onto the window.
4. The first time you change color or size, point it at your vanilla `weapon_surface_presets.zmt`. It keeps a `.vanilla` backup next to it.
5. Click **Apply**, then restart GTA VI.

If you'd rather skip the GUI, `Install-BesoOptics.cmd` does a prompt-based CLI install with the bundled presets.

## What it does

- **Holo and red-dot sights**: built-in shapes (EOTech ring, dot, chevron, crosshair, arcs, T-post) or your own PNG. Per-sight scale from 0.50x to 3.00x, RGB color, and glow.
- **3D scope reticles**: 2048x2048 BC7 presets (Mil-Dot, ACOG BDC, LPVO, Clean Precision) or a custom PNG. Optional clear scope glass and EOTech/Vortex housing markings.
- **Crosshair Sandbox**: build a reticle from layers or draw on the mirrored pad (`Brush`, `Line` with `Shift` 45° snap, `Ring`, `Eraser`, 24-step `Ctrl+Z`/`Ctrl+Y` undo/redo). Save and load `.beso` presets, share `BESO1-...` crosshair codes, or export a PNG.
- **3D preview**: orbit the sight on a slotted Picatinny rail / handgun slide, switch between 3D and 2D, check alignment against a range target, test ADS breathing (`Sway`) and recoil (`Fire`), and preview BC4 quantization in four lighting setups.
- **Diagnostics & updates**: built-in runner health check in Settings (with 1-click fixes for `xinput1_4.dll.off` and stale files, plus Copy Support Report), global vanilla `.zmt` caching across ports, and silent GitHub release update checks.
- **Themes**: Vice Sunset by default. Midnight Blue, Miami Teal, and Graphite are in Settings.

## Uninstall

Open `BesoOptics.exe` and click **Restore Vanilla** in the bottom-left. That removes the custom `.dgtex` files and `.zmt` overrides.

## Build from source

Rust stable with the MSVC toolchain on Windows.

```powershell
cd gui
cargo test
cargo build --release
```

## Notes

- `.zmt` patching runs against your own local `weapon_surface_presets.zmt` only after checking the parameter hashes (`0x587B7F6D`, `0x6F235650`, `0x5BB20A63`). On a different game build it stops and leaves the file untouched.
- Tested with Menyoo DX12, Kerosene, VISE, and standalone ASI setups.

## License

MIT. See [LICENSE](LICENSE).
