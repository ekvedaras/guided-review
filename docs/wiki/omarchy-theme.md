# Omarchy theme

2026-11-29. On an Omarchy desktop the app always takes the colours of the desktop's theme; there is no setting. Code: `src/platform/linux/omarchy.rs` reads, `src/app/omarchy_theme.rs` follows, `src/app/components/palette/omarchy.rs` makes the `Colors`. Checked against Omarchy's `omarchy-theme-set` of that date.

- **What marks Omarchy** is the folder `~/.local/state/omarchy/current`, which its scripts use whatever `XDG_STATE_HOME` says. Without it, and on macOS, nothing is watched.
- **The app reads `theme/colors.toml` twice a second.** It is one small file, off the main thread. A file watch would need a new dependency and would have to be set up again after each switch, which deletes the `theme` folder and moves the next one in.
- **A missing file keeps the colours.** It is missing for a moment in every switch, and always for a theme that ships none. A broken file keeps them too and says why on stderr once.
- **Two forms of the file are read.** Themes name their colours; for a theme with only an `alacritty.toml`, Omarchy writes `color0` to `color15` instead.
- **Light or dark is the background's lightness against the text's**, not the file's `mode`, which the numbered form lacks. The desktop's own light or dark setting does not matter then.
- **Every text colour is moved towards white or black until it reads at 4.5:1 on its grounds**, since a terminal theme promises no contrast.
- **The theme's red and green are taken only when they are a red and a green, and only together.** Several themes call grey, blue or amber by those names (stock ones: white, vantablack, lumon, matte-black), and the app's diff would not tell added from removed. Then both are the app's own. Warning falls back the same way, alone.
- `tests/it/contrast.rs` holds invented palettes of each kind.

## Corners

2026-11-29. The app's corners follow Hyprland's `decoration:rounding`, which a theme, the corner toggle or the reader's own config sets; Omarchy's shell mirrors the same option. Code: `src/platform/linux/hyprland.rs`, `Radii::of_windows`.

- **Asked over Hyprland's socket at each look**, so no `hyprctl` is started twice a second. No theme file holds the value. Without `HYPRLAND_INSTANCE_SIGNATURE` the app keeps its own radii.
- **A radius is the window's, but no rounder than fits**: cards up to 16, controls and pill labels up to 8, what sits inside a control up to 6, check boxes and inline code up to 4. Rounding 0 makes all of them square.
- **Discs, dots, meters and avatars stay round.**
- `Colors` carries the radii, since everything that paints a surface already takes its `Colors`.

Not followed: Omarchy's font, since fonts are picked once per process.
