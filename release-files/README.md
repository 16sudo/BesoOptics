# BesoOptics v2.5.0

Custom 3D scopes, holos, and red dots for GTA VI (1.0.2.1).

The archive is self-contained. Keep `BesoOptics.exe` next to the `presets` folder.

## Requirements

- A GTA VI PC runner (VODKA Continued, Darner, Tequila, Victory, LARP, Suspect, Coroq, Kelvaroq, Pengvin, CNF, etc.)
- [VISE](https://github.com/letilav0/VISE) (`plugins\vise-textures.asi` + `plugins\vise-vfs.asi`) — **or just click `You Do It` inside BesoOptics to auto-install it with SHA-256 verification.**

## Quick start

1. Extract the entire zip into its own folder.
2. Double-click `BesoOptics.exe`. The app finds your VODKA Continued, Darner, Tequila, Victory, LARP, Suspect, Coroq, Kelvaroq, Pengvin, or CNF folder automatically, or click **Browse**.
3. If the Game Folder card shows a warning (missing VISE or disabled `xinput1_4.dll.off`), click **`You Do It`** right next to it.
4. For holo and red-dot sights:
   - Pick a built-in shape or drag a PNG onto the window.
   - Choose the preview sight (Stiff Tip, EOTech, Pistol, Rifle Dot) and toggle 1:1 / 2.25x to compare in-game size against alignment.
   - Adjust **In-Game Optical Scale** (0.50x to 3.00x), **Reticle RGB**, and **Glow Intensity**.
   - First time with custom RGB or scale: click **`You Do It`** to auto-find your vanilla `weapon_surface_presets.zmt` across detected ports (or **Browse** to select it once). A `.vanilla` backup is saved next to it.
   - Click **Apply**.
5. For 3D scopes: open the **3D Scopes** tab, pick Mil-Dot, ACOG BDC, LPVO Holo, Clean, or a custom PNG. Crystal-Clear Scope Glass and Real-Brand Markings are optional. Click **Apply**.
6. Restart GTA VI.

## CLI installer

Double-click `Install-BesoOptics.cmd` for a prompt-based install using the bundled presets. Files go to `<runner>\mods\textures\custom-optics`.

## Themes

Click the gear icon in the top-right of the app to switch between Vice Sunset, Midnight Blue, Miami Teal, and Graphite.

## Uninstall

Click **Reset to Default** in the bottom bar of `BesoOptics.exe`. It removes all custom `.dgtex` files and `.zmt` overrides. Or run `Install-BesoOptics.cmd` and choose **U**.

## Troubleshooting & Fallbacks

Click the gear icon in the top-right of `BesoOptics.exe` (or **Help** on the Game Folder card) to open **Troubleshooting & Health Check**. Click **`Fix All (You Do It)`** to resolve all auto-fixable issues at once.

- **Reticle didn't change in-game**: click **`You Do It`** next to the VISE warning so `xinput1_4.dll`, `vise_core.dll`, `vise-textures.asi`, and `vise-vfs.asi` are installed, then restart GTA VI.
- **Shape changed but color or size is still vanilla**: click **`You Do It`** on the `.zmt` warning to auto-find your vanilla `weapon_surface_presets.zmt` across detected ports, or click **Browse** to pick it once (cached globally in `%LOCALAPPDATA%\BesoOptics`).
- **Offline or GitHub blocked when clicking `You Do It`**: BesoOptics automatically falls back to cloning VISE locally from any other healthy detected port on your PC (e.g. VODKA Continued → Darner). If no other port has VISE, click **Manual VISE DL** in Settings → Troubleshooting.
- **Game won't boot after installing VISE**: open Settings → Troubleshooting and click **`Rollback xinput`** to restore your saved `xinput1_4.dll.pre-vise.bak`, or add a Windows Security exclusion for your runner folder.
- **Running Darner + Kerosene / other mods**: `You Do It` preserves your existing `ViceHook.dll`, `vise.ini`, and Kerosene files automatically. Close GTA VI before clicking `You Do It` so files aren't locked.
- **Custom PNG is clipped at the edges**: turn on **Guides** and keep the drawing inside the center box. Use **Size Inside Sight** (1.5x to 2.5x) to enlarge it inside the lens.
