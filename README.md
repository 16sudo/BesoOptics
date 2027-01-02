<p align="center">
  <img src="assets/banner_github.png" alt="BesoOptics" width="100%" />
</p>

# BesoOptics

Custom scopes, holos, and red dots for GTA VI (1.0.2.1).

BesoOptics writes native `DGTX v2` textures and patches the reticle color and scale values in your game's `weapon_surface_presets.zmt` instead of drawing a 2D overlay. The sights stay 3D, so sway, parallax, and depth work like stock. No FPS cost.

## Download

Grab `BesoOptics-v3.1.0.zip` from the [Releases](../../releases) page (or [beso.wtf](https://beso.wtf)). Everything you need is in the archive. No game assets are bundled.

## Requirements

- A GTA VI PC runner (VODKA Continued, Darner, Tequila, Victory, LARP, Suspect, Coroq, Kelvaroq, Pengvin, CNF, etc.)
- [VISE](https://github.com/letilav0/VISE) (`plugins\vise-textures.asi` + `plugins\vise-vfs.asi`) — **or click `You Do It` inside BesoOptics to auto-install VISE with SHA-256 verification and automatic offline fallback.**
- A legal copy of GTA VI 

## Install

1. Extract the zip anywhere.
2. Run `BesoOptics.exe`. It looks for your VODKA Continued, Darner, Tequila, Victory, LARP, Suspect, Coroq, Kelvaroq, Pengvin, or CNF folder automatically; click **Browse** if it misses.
3. If VISE isn't installed in the selected port yet, click **`You Do It`** right next to the orange warning (or **`Fix All (You Do It)`** in Settings → Troubleshooting).
4. Pick a reticle, build one in **Sandbox**, or drop a PNG onto the window.
5. The first time you change color or size, click **`You Do It`** to auto-find your vanilla `weapon_surface_presets.zmt` across detected ports (or **Browse** once). It keeps a `.vanilla` backup next to it.
6. Click **Apply**, then restart GTA VI.

If you'd rather skip the GUI, `Install-BesoOptics.cmd` does a prompt-based CLI install with the bundled presets.

## What it does

- **1-click "You Do It" auto-setup & fallbacks**: downloads and SHA-256 verifies the latest [VISE](https://github.com/letilav0/VISE) bundle (with `curl.exe` → PowerShell fallback and automatic offline local-port cloning if GitHub is unreachable), backs up pre-existing `xinput1_4.dll` for 1-click rollback, preserves `ViceHook.dll`/`vise.ini`, auto-finds vanilla `.zmt` across ports, and repairs `xinput1_4.dll.off` / stale plugins.
- **Holo and red-dot sights**: built-in shapes (EOTech ring, dot, chevron, crosshair, arcs, T-post) or your own PNG. Per-sight scale from 0.50x to 3.00x, RGB color, and glow.
- **3D scope reticles**: 2048x2048 BC7 presets (Mil-Dot, ACOG BDC, LPVO, Clean Precision) or a custom PNG. Optional clear scope glass and EOTech/Vortex housing markings.
- **Crosshair Sandbox**: build a reticle from layers or draw on the mirrored pad (`Brush`, `Line` with `Shift` 45° snap, `Ring`, `Eraser`, 24-step `Ctrl+Z`/`Ctrl+Y` undo/redo). Save and load `.beso` presets, share `BESO1-...` crosshair codes, or export a PNG.
- **3D preview with real GTA VI game meshes**: the 3D OpenGL stage renders the real `w_at_optic_*` / `w_at_pi_optic_*` models read from your own local game install (zero bundled game assets) — or the built-in procedural optic as automatic fallback when the game folder isn't found — with Cook-Torrance PBR, an analytic studio IBL, ACES filmic tone mapping and a subtle studio vignette. Lens glass is drawn in a second transparent pass with grazing-angle green/blue anti-reflective Fresnel tint, optical-infinity parallax and a 5-tap additive glow around the live reticle. Orbit the sight, scroll-zoom, switch between 3D and 2D, test ADS breathing (`Sway`) and recoil (`Fire`), and check alignment against a range target.
- **Diagnostics & updates**: built-in runner health check in Settings (detects running game locks, corrupted `.dgtex` headers, missing VISE, `.off` proxy, stale plugins, and `.zmt` cache) with an expandable Troubleshooting & Fallbacks Guide, 1-click `Rollback xinput`, Copy Support Report, and silent GitHub release update checks.
- **Themes**: Obsidian (clean monochrome) by default. Midnight Blue, Graphite, Miami Teal, and Vice Sunset are in Settings.

## Real Game-Mesh Preview (Method 1 — zero bundled game assets)

The 3D stage reads the optic meshes directly from your own GTA VI `1.0.2.1` install:

- **Game folder auto-detect:** Darner (`%LOCALAPPDATA%\darner\game-folder.txt`), VODKA Continued (`%APPDATA%\app.skuza.vodka\launcher-config.json` → `gameDir`), or set `BESO_GAME_DIR`.
- **Extraction:** `data.rpf` → `models/weapons.rpf` → the `.zdr`/`.zft` resource is decoded in-process (RSC8 system + graphics blocks, `Drawable → LOD0 → Model → Geometry`, 52-slot vertex declaration for packed positions, octahedral normals and UV0, cluster index buffer). The solid housing and the transparent lens are split by shader render group.
- **Optics covered:** Stiff Tip Dot (`w_at_optic_dot_02`), EOTech Holo (`w_at_optic_holo_01`), Pistol Reflex (`w_at_pi_optic_holo_01`), Rifle Dot 01 (`w_at_optic_dot_01`), 8x Sniper (`w_at_optic_scope_04`), 1–6x LPVO (`w_at_optic_scope_02`), 4x ACOG (`w_at_optic_scope_01`).
- **Cache:** each normalized mesh is cached under `%LOCALAPPDATA%\BesoOptics\mesh-cache\`; later launches load from cache in well under 10 ms. Corrupt or truncated resources fail closed to the procedural `mesh3d.rs` optic.
- **Backdrop:** embedded compressed 1280×720 indoor range plate (`gui/assets/range_backdrop.jpg`, generated by `tools/gen_range_backdrop.py`) with camera-tied parallax, plus procedural Vice Beach / Leonida Sunset / Night Street environments inside the classic 3-pane Obsidian studio UI.

## Troubleshooting & Fallbacks

Open **Settings (gear icon) → Troubleshooting & Health Check** inside `BesoOptics.exe`:

| Issue | Fix / Fallback |
| --- | --- |
| Missing VISE / reticles not showing | Click **`You Do It`** on the Game Folder card or **`Fix All (You Do It)`** in Settings, then restart GTA VI. |
| Offline / GitHub unreachable during `You Do It` | Automatically clones VISE from any other healthy local port (e.g. VODKA Continued → Darner). If none exist, click **Manual VISE DL**. |
| Game won't boot after VISE install | Click **`Rollback xinput`** in Settings → Troubleshooting to restore `xinput1_4.dll.pre-vise.bak`, or exclude the runner folder in Windows Security. |
| Color / size not changing | Click **`You Do It`** next to the `.zmt` warning to scan all detected ports, or **Browse** once for vanilla `weapon_surface_presets.zmt`. |
| File locked error | Close `vodka.exe` / `darner.exe` / `tequila.exe` first, then retry `You Do It`. |

## Uninstall

Open `BesoOptics.exe` and click **Reset to Default** in the bottom-left. That removes all custom `.dgtex` files and `.zmt` overrides.

## Frame Generation Note

If your red-dot or holo crosshair stutters or shows a sideways double-image when panning left/right, that is a GTA VI engine + Frame Generation limitation (not a BesoOptics bug). GTA VI's holo sight shader does not output per-pixel motion vectors for the parallax reticle, so DLSS/FSR Frame Generation smears it across interpolated frames. Turning **Frame Generation OFF** eliminates it completely.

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
