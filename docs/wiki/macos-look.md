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

## Notes from step 1

2026-11-30, last code commit `ceb0ab1d`.

- `Sizes` is in `src/app/components/palette/sizes.rs` and is the field `Colors::sizes`; `Sizes::OWN` holds today's values and both light and dark use it. `Theme::activate` keeps `radii` across a switch and takes `sizes` from `self.colors()`, so the Mac theme sets its sizes where it builds its `Colors`.
- Text sizes (`TextSizes`): `caption` (12 px), `body` (14), `heading` (16), `veil` (18), `title` (24), `branch` (13 px, the one size in pixels, a branch name in the code font), `prose` (a paragraph of written text; markdown headings are `prose_scaled(factor)`). All but `branch` are in rems, as gpui's `text_xs` ... `text_2xl` were. Set a size with `with_text_size(colors.sizes.text.caption)` (`WithTextSize`); `clippy.toml` refuses `text_xs` ... `text_3xl` and `text_size`.
- Control heights (`ControlHeights`): `large` 40, `regular` 32, `small` 26 (the three `ButtonSize`s), `field` 36, `row` 28, `compact` 24, `mini` 22, `key` 18. `ButtonSize` now lives in `sizes.rs` and `button.rs` re-exports it.
- Spacing (`Spacing`): the usages were gpui's step scale (0.5 to 10), not roles, so the fields are named by the step: `s0p5` ... `s10`. 547 `gap_N`, `p*_N` and `m*_N` calls became `.gap(colors.sizes.space.s2)` and the like. Two calls stay, `px_0` in `button.rs` and `gap_0` in `page.rs`, since zero is no size. No clippy rule refuses the old spacing methods; step 2 may add one.
- `scripts/deslop` reports a `field-leak` when code outside `Colors` calls a method on, or passes whole, `colors.sizes`. Plain leaf reads such as `colors.sizes.text.caption` pass. So `Colors` has `button_height(ButtonSize)`, `prose_size(factor)` and `body_text_pixels(rem_size)`; the Mac theme's sizes need no new method unless a caller does more than read a leaf.
- Not moved, because they are layout, not theme: widths and max widths, icon sizes (`sized_icon(.., px(11.))`), the minimum heights of text areas (56 to 64 px), `LINE_HEIGHT`, `LINE_GUTTER`, `TILE_SIZE` and the other module constants, `ButtonSize::padding` (still literal pixels). `TLDR_LINE` in `step_notes.rs` (26 px) is the line height of the old `text_base` and must follow `heading` if the Mac theme changes it.
- `scripts/check` stops at the change-notes rule on this branch (no note, no PR). It ended `ALL GREEN` with `CHANGELOG_NONE=1`. The notes belong to step 5.
- Proof for `Own`: `scripts/snapshot` of `a6ac374c` and of `ceb0ab1d`, public PR 12's tour, light and dark, 104 pictures each. Compared by pixels, every picture is identical except the version label in the sidebar's foot (it shows the commit) and `22-pr-switcher` and `75-pr-switcher-end`, which gain a row for this checkout's local review. A byte comparison alone fails on the label, so compare by pixels and ignore the box around it. Cargo does not rerun the build script when only the commit changes, so a snapshot taken without a rebuild can show a stale sha.
