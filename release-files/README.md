# BesoOptics v2.2.0

Custom 3D scopes, holos, and red dots for GTA VI (1.0.2.1).

The archive is self-contained. Keep `BesoOptics.exe` next to the `presets` folder.

## Requirements

- A GTA VI PC runner (VODKA, Tequila, Victory, LARP, etc.) with [VISE](https://github.com/letilav0/VISE) installed:
  - `plugins\vise-textures.asi` loads custom scopes, holo masks, clear glass, and housing markings.
  - `plugins\vise-vfs.asi` loads custom RGB colors and in-game optical scale.

## Quick start

1. Extract the entire zip into its own folder.
2. Double-click `BesoOptics.exe`. The app finds your VODKA or Tequila folder automatically, or click **Browse**.
3. For holo and red-dot sights:
   - Pick a built-in shape or drag a PNG onto the window.
   - Choose the preview sight (Stiff Tip, EOTech, Pistol, Rifle Dot) and toggle 1:1 / 2.25x to compare in-game size against alignment.
   - Adjust **In-Game Optical Scale** (0.50x to 3.00x), **Reticle RGB**, and **Glow Intensity**.
   - First time with custom RGB or scale: click **Browse .zmt** and select your vanilla `weapon_surface_presets.zmt`. A `.vanilla` backup is saved next to it.
   - Click **Apply**.
4. For 3D scopes: open the **3D Scopes** tab, pick Mil-Dot, ACOG BDC, LPVO Holo, Clean, or a custom PNG. Crystal-Clear Scope Glass and Real-Brand Markings are optional. Click **Apply**.
5. Restart GTA VI.

## CLI installer

Double-click `Install-BesoOptics.cmd` for a prompt-based install using the bundled presets. Files go to `<runner>\mods\textures\custom-optics`.

## BesoOptics Live

The app installs the `CustomOpticsLive` plugin automatically unless you turn it off in Settings.

- `F9`: next reticle color (8 presets)
- `F11`: size inside the sight
- `Shift+F11`: glow brightness
- Menyoo DX12: open **Plugins > BesoOptics Live** for color, scale (0.50x to 3.00x), and glow sliders.
- Themes: click the gear icon in the top-right of the app to switch between Vice Sunset, Midnight Blue, Miami Teal, and Graphite.

## Uninstall

Click **Restore Vanilla** in the bottom bar of `BesoOptics.exe`. It removes custom `.dgtex` files, `.zmt` overrides, and the live plugin. Or run `Install-BesoOptics.cmd` and choose **U**.

## Troubleshooting

- **Reticle didn't change in-game**: make sure `vise-textures.asi` is in `<runner>\plugins` and that `xinput1_4.dll` is enabled (not `.off`). Restart the game after applying `.dgtex` files.
- **Shape changed but color or size is still vanilla**: make sure `vise-vfs.asi` is installed and select your vanilla `weapon_surface_presets.zmt` once in the app.
- **Custom PNG is clipped at the edges**: turn on **Center Alignment & Clip Guide** and keep the drawing inside the faint circle (the 128x128 UV boundary). Use **In-Game Optical Scale** (1.5x to 2.5x) to enlarge it inside the lens.
