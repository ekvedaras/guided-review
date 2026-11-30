# macOS look

2026-11-30. Plan for one PR on the branch `macos-native-look`, cut from `main` at `a6ac374c`: on macOS the app looks like a SwiftUI app; on Linux it looks as it did at `a6ac374c`. The maintainer picked one PR with sizes included over a colours-only first step, and this page over a GitHub issue. Steps below are done in order, each one gated green before the next starts.

## Facts this plan stands on (as of `a6ac374c`)

- Colours, shadows and radii are in one place: `src/app/components/palette.rs`, as the roles of `Colors`, picked by `Theme` (`Own(Appearance)` or `Omarchy(palette)`). Components read roles, not ladders.
- Fonts come from the platform adapter (`src/platform/macos.rs`: Helvetica Neue and Menlo). This gpui rev knows `.SystemUIFont` (SF Pro).
- Sizes are not in one place: about 515 `px(..)`, 196 text-size calls and 563 padding, margin and gap calls under `src/app`.
- Gradients (`Gradient`: sidebar, raised controls, icon tiles) are drawn by about 32 call sites in components.
- gpui at the pinned zed rev has `WindowBackgroundAppearance::Blurred` on macOS (`gpui_macos/src/window.rs`).
- gpui gives no accent colour. macOS keeps it in the global preference `AppleAccentColor`: -1 graphite, 0 red, 1 orange, 2 yellow, 3 green, 4 blue, 5 purple, 6 pink; absent means Multicolor.

## Decisions

- **The Mac look is a third `Theme`**, beside `Own` and `Omarchy`, carrying its appearance and its accent. macOS starts with it; Linux never picks it. `Own` keeps the exact look of `a6ac374c`, so the Linux look is the `Own` theme and can still be drawn by the snapshot scripts on a Mac.
- **Sizes are named roles, like colours.** A `Sizes` value (text sizes, control heights, spacing steps) named by role, not by value. `Colors` carries it beside `radii`, for the reason `Colors` carries the radii (see [Omarchy theme](omarchy-theme.md#corners)). Known open: `Colors` then names only part of what it holds; a rename is its own change.
- **The `Own` sizes are today's pixels.** Moving call sites to named sizes changes no pixel of the `Own` theme; snapshots of `main` and the branch for `Own` are the proof.
- **Clippy refuses a text size set directly** outside the palette module (`clippy.toml` `disallowed-methods`, as for `gpui::deferred` in [floating panels](floating-panels.md)), so new code takes a named size.
- **Mac theme values follow Apple's system colours and metrics**: system greys for grounds, labels and separators, system blue as the default accent, SF Pro for text, Menlo or SF Mono for code, smaller radii, flat fills (a `Gradient` whose ends are one colour), soft shadows, 13 pt body text and Mac control heights. Diff green and red stay apart and pass the contrast check `tests/it/contrast.rs` runs for Omarchy.
- **Accent**: read `AppleAccentColor` from macOS preferences; Multicolor (absent) and any unknown value give system blue. Read without starting a process where the platform crates allow it.
- **Frosted sidebar**: on macOS the window is `Blurred`; the sidebar paints a translucent ground and everything else stays opaque.

## Steps

1. **Named sizes.** Add `Sizes`, move every text size, control height and spacing step under `src/app` to it, add the clippy rule. No pixel changes for `Own`.
2. **Mac theme.** Third `Theme` kind, picked on macOS; Mac colours, fonts, radii, flat fills, shadows, sizes. Snapshots can stage `Own` and the Mac theme.
3. **Accent colour** from `AppleAccentColor`, blue fallback.
4. **Frosted sidebar.**
5. **Docs and evidence.** Glossary (`Theme`, `Sizes`), this page rewritten as decisions, change notes, PR with before and after pictures.

## Tests

Tests in `tests/it` cover the logic: which theme each OS starts with, each accent value and the fallback, contrast of the Mac colours. Pictures cover the look: `scripts/snapshot` of `main` and the branch, `Own` unchanged, Mac theme changed.
