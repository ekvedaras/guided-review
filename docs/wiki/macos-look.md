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
- **Frosted sidebar** (replaced by step 4b): on macOS the window is `Blurred`; the sidebar paints a translucent ground and everything else stays opaque.

## Steps

1. **Named sizes.** Add `Sizes`, move every text size, control height and spacing step under `src/app` to it, add the clippy rule. No pixel changes for `Own`.
2. **Mac theme.** Third `Theme` kind, picked on macOS; Mac colours, fonts, radii, flat fills, shadows, sizes. Snapshots can stage `Own` and the Mac theme.
3. **Accent colour** from `AppleAccentColor`, blue fallback.
4. **Frosted sidebar.** Replaced by 4b on 2026-11-30: nobody can see the frost at 90% cover, and gpui blurs only the desktop behind the window, never the app's own content, which is what gives Mail and Finder their sidebar glow.
4b. **Calmer grounds and a flush sidebar** (2026-11-30, after the maintainer found the dark Mac theme hard on the eyes). Mac theme only; `Own` and Omarchy do not change.
    - Grounds: the neutrals lean cool, as Xcode's dark editor (`#1f1f24`) does, instead of AppKit's pure greys. The page is one step darker and cards and raised surfaces one step lighter, so a surface stands apart by its ground and leans less on borders. Light gets the same in proportion: a cool, near-white page, cards a step apart. Contrast tests pass for every accent.
    - The frost goes: the window is opaque for every theme.
    - Sidebar: flush with the window edges (no inset, no rounding, as Mail's), its own ground a step apart from the page in the same cool tint, a thin separator on the page side. The current row casts a faint, soft glow in the accent colour onto the sidebar around it (a large-blur shadow at low alpha): the part of Mail's colour-from-nearby look that can be drawn. The glow stays faint and text over it passes contrast.
4c. **Fills instead of borders, a larger toolbar** (2026-11-30, after the maintainer found 4b dated: small bordered buttons everywhere, too many borders and stacked grey boxes, the glow too strong, the header buttons too small, a hovered row barely visible). Mac theme only; `Own` and Omarchy keep their bordered style, which is part of Omarchy's look. The pictures are macOS 26 apps (Mail, System Settings).
    - No borders on controls. Buttons, chips, key caps, segmented controls and fields are told apart by a fill: a secondary button a grey, rounder fill; a primary one the accent fill; a tinted action accent text on an accent-tinted fill (Mail's "Unsubscribe"); an icon-only button a circle or rounded square with a grey fill. Cards keep at most a hairline where two equal grounds meet; a ground step is preferred.
    - Fewer boxes: where a card only frames content on the page, the frame goes and the content sits on the page; a ground step stays only for what floats or groups. "Less grey" means fewer stacked grey boxes, not colour on the grounds; the cool tint of 4b stays.
    - The title bar's controls grow to macOS 26 toolbar size (about 32-36 px tall, rounder) with more room between them. Other small controls keep their size where it fits the place.
    - Selection as Apple draws it: a content list (the review sidebar) takes a borderless rounded neutral fill a step lighter than the sidebar, its label bold (Mail); a settings list (the Settings window's page list, if it has one) takes the accent fill with white text (System Settings).
    - Hover on rows and list items is clearly visible in every list: a rounded fill about half as strong as the selection.
    - The current row's glow becomes at most a hint, or goes if it cannot be both visible and quiet.
    - An on/off setting drawn as a check box or a two-state control becomes a switch: an accent capsule with a white knob when on, a grey capsule when off.
    - The theme decides the shape through a narrow interface (a control style the components ask for), not a check for the Mac theme in each component; deslop stays clean without new allow-list lines.
    - `Own` stays pixel-identical to `a6ac374c` apart from the version label and fetched GitHub data; the few pixels from y 880 of dark `01-top` seen in 4b are explained, and fixed if they are a look change.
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


## Notes from step 2

2026-11-30, last code commit `87b9543a`.

- `Theme::Mac(Appearance)` is the third theme. `Theme::first(native, omarchy, appearance)` picks the theme the app opens in: an Omarchy palette first, then the OS's `NativeLook` (a field of the platform adapter, `Some(NativeLook::MacOs)` on macOS, `None` on Linux), else `Own`. `follow_window` moves `Own` and `Mac` between light and dark; `counterpart` pairs `Mac` light and dark. Tests: `tests/it/mac_theme.rs`. The accent is not in the theme yet; step 3 adds it.
- Where the Mac values come from, all in `src/app/components/palette/mac.rs`:
    - Colours: AppKit's named colours (`textBackgroundColor`, `underPageBackgroundColor`, `labelColor` and its secondary and quaternary alphas, `separatorColor`, `controlColor`, `unemphasizedSelectedContentBackgroundColor`, `selectedTextBackgroundColor`, `selectedContentBackgroundColor`, `linkColor`, `systemBlue`, `systemGreen`, `systemRed`, `systemOrange`), read in Aqua and Dark Aqua from AppKit itself on macOS 27 with a Swift script. Some differ from the values often quoted from older releases: `systemBlue` is `#0088ff` light and `#0091ff` dark (not `#007aff`), and the light window ground is white. A colour Apple gives with an alpha is laid over the page.
    - Code colours: Xcode's Default (Light) and Default (Dark) themes.
    - Where Apple's colour fails body contrast on a ground the app draws it on (`tests/it/contrast.rs` now checks the Mac theme too), it moves towards black or white until it reads, with the arithmetic the Omarchy theme uses, now shared in `palette/mixing.rs`. This moved `secondaryLabelColor` (3.95 on white), and green, orange and red as text. The merged and closed chips are `selectedContentBackgroundColor` and `systemRed` moved until white reads on them and they stand out from the page by 3.
    - Fills: every `Gradient` of the Mac theme has one colour at both ends; the page wash is the page. Shadows are black at lower alphas than the app's own.
    - Radii: 10 card, 6 control, 4 inner, 3 mark.
    - Sizes (`Sizes::MAC` in `palette/sizes.rs`): AppKit's 13 pt body (`NSFont.systemFontSize`) and its text styles: caption 11, heading 15 (title 3), veil 17 (title 2), title 22 (title 1), branch 12 px, prose 14. Controls: large 28, regular 22, small 20, field 28, row 24, compact 20, mini 18, key 16. Spacing is the app's own: it is a 4 px grid, as Apple's layout is.
- Line heights are named sizes now (`Sizes::line`: `body`, `prose`), since three bullet constants (`TLDR_LINE`, `SMALL_LINE`, `SUMMARY_LINE`) were 1.618 times a text size. The main window sets its text in `prose`, which was gpui's default of 1 rem; text that sets no size took that default, and in the Mac theme it now takes 14 px.
- **Fonts belong to the theme**, not the platform: one OS draws two themes in different fonts. A Mac shows the Mac theme in the system font, and the snapshot scripts draw the `Own` theme on a Mac in Helvetica Neue and Menlo, which must not change. So `Colors::fonts` (`Fonts { text, code, drawn_text }`) sits beside `sizes`. The platform adapter still picks the fonts of the `Own` theme (`OS_FONTS`), since what is installed differs by OS. The Mac theme sets text in `.SystemUIFont` and code in SF Mono when the font database finds a family of that name, else Menlo (`Fonts::mac`). macOS's own SF Mono (`SFNSMono.ttf`) is named `.SF NS Mono` and is not found by that name; SF Mono is installed by Xcode or Apple's download. The pictures of this step show Menlo. `drawn_text` is the text family as the font database names it, for diagrams: `System Font` (`SFNS.ttf`) for the Mac theme.
- `Theme::activate` keeps the radii of the theme shown before, so Omarchy keeps the desktop's window corners across a palette switch; the first theme brings its own. A theme never changes kind while the app runs, so the Mac theme keeps its radii.
- No clippy rule refuses gpui's numbered spacing methods: gpui generates them for 17 prefixes (`gap`, `gap_x`, `gap_y`, `p`, `px`, ..., `mr`) times 32 steps (`gpui_macros/src/styles.rs`), over 500 entries in `clippy.toml`. A check in `scripts/check` that greps `src/app` for `\.(gap|p|m)[xytblr]?_[0-9]` would do it in one line, if wanted.
- `scripts/snapshot --own` draws the `Own` theme on a Mac (`GUIDED_REVIEW_SNAPSHOT_THEME=own`); without it a Mac draws the Mac theme.
- Proof for `Own`: `scripts/snapshot --own` of `87b9543a`, PR 12's tour, compared by pixels with the step 1 pictures of `a6ac374c`: identical except the version label, `22-pr-switcher` and `75-pr-switcher-end` (the local review row), and light `56-basic-guided-ready`, where the title bar shows "2 issues" for "#6": data the run fetched from GitHub, not the look (dark `56` is identical).
- `scripts/deslop` found 12 allowed `field-leak`s of `Colors` fixed; `scripts/deslop --update-allow` removed them from both allow lists.
- Known open for the next steps:
    - Step 3: the roles that take the blue are `accent` (`linkColor`), `accent_border` and `trail` (`systemBlue`), `current`, `current_border` and `icon_tile` (tints of `systemBlue`), `accent_fill` and `merged_fill` (`selectedContentBackgroundColor`), `text_selection` (`selectedTextBackgroundColor`).
    - Step 4: the sidebar is `underPageBackgroundColor`, flat and opaque.
    - SVG pictures in a summary and changed SVG files still take `OS_FONTS` (Helvetica Neue on a Mac) in every theme; they are drawn once per process.
    - `base_branch_min_width` in `title_bar.rs` measures with a 12 px chip text, the `Own` caption; the Mac caption is 11, so the base branch keeps a little more room than it needs.
    - Code line heights (`LINE_HEIGHT`), icon sizes and `ButtonSize::padding` are still the `Own` pixels in the Mac theme.

## Notes from step 3

2026-11-30, last code commit `0c790ad2`.

- `Theme::Mac(Appearance, MacAccent)`. `MacAccent` (`palette/mac.rs`) has eight values; `MacAccent::from_preference(Option<i64>)` is the pure mapping (-1 graphite ... 6 pink; none and any other number give blue). Tests: `tests/it/mac_accent.rs`; `Theme::first` takes the accent as its fourth argument.
- The platform reads the preference: `Os::accent_preference()` (adapter field `accent_preference`; macOS `src/platform/macos/accent_color.rs` asks `NSUserDefaults`, no process; Linux none). `NSUserDefaults` gives the integer a later read sees changed, which a probe against a throwaway preference domain confirmed. An `-AppleAccentColor` command line argument does not exercise it: that domain holds strings.
- Colours per accent, in `mac.rs` as `Tint` (light and dark), read from AppKit on macOS 27 with `swift` and the argument `-AppleAccentColor=<n>` (`-AppleAccentColor -1` does not parse): `controlAccentColor` (`base` and `link`), `selectedContentBackgroundColor` (`fill`) and `selectedTextBackgroundColor` (`selection`). AppKit keeps `systemBlue` and `linkColor` blue whatever the accent, so blue keeps step 2's values (`systemBlue`, `linkColor`) and the other seven use `controlAccentColor` for both. Multicolor and blue draw the same.
- Roles: `accent` (text), `accent_border`, `trail`, `current`, `current_border` and `icon_tile` follow `base` and `link`; `accent_fill` (and its hover and pressed) and `merged_fill` follow `fill`; `text_selection` follows `selection`. Diff colours, success, warning and danger do not move.
- Contrast: `on_accent_fill` stays white, which `closed_fill` shares. AppKit's yellow, orange and green fills are too light under white, so `accent_fill` darkens until white reads at 4.5 (`moved`, as `strong_fill` does). Yellow becomes a dark gold, the visible cost. The alternative, black text on yellow, needs a second text role for the closed chip, so it was not taken. Graphite's dark selection (#696969) is too light for the text and moves towards the page. `tests/it/contrast.rs` runs every Mac check over all eight accents in both appearances.
- Refresh: `Theme::follow_window` also reads the accent, and the main window calls it when it becomes active, beside the existing calls at open and on an appearance change. Reading the preference again is a dictionary lookup, and becoming active is when a user returns from System Settings, so no timer or notification observer is needed. Windows are refreshed only when the accent changed. The Settings, switcher and writing windows have no activation call: they follow at the next activation of the main window.
- Diagrams: `DiagramDrawer` kept static drawers for `Own` and now caches the last drawer for any other theme (a Mac accent has eight values), so a changed accent draws diagrams again once.
- Snapshots: `scripts/snapshot --accent <n>` (`GUIDED_REVIEW_SNAPSHOT_ACCENT`) stages the accent; a run without it draws blue, whatever this Mac has.
- Pictures (PR 12's tour, `00-top`, `20-settings`, `23-finish-review`, `72-title-bar-merged`, light and dark): `Own` matches the step 1 pictures of `a6ac374c` except the version label and the title bar's "2 issues" for "#6" (fetched data, as in step 2); blue matches the step 2 Mac pictures except the label, and dark `72` differs beyond it, not examined, probably the same fetched data. Purple and yellow were opened and read well.
- Known open: the diagram palette and SVG fonts are unchanged by this step; the sidebar is still `underPageBackgroundColor` for step 4.

## Notes from step 4

2026-11-30, last code commit `e5e7974c`.

- `Theme::window_background()` is `WindowBackgroundAppearance::Blurred` for `Mac` and `Opaque` for `Own` and `Omarchy`. `open_window` (`src/app/mod.rs`) sets it on the review window only; Settings, the switcher and the writing window keep gpui's default, `Opaque`. Tests: `tests/it/mac_theme.rs`.
- **A switch of theme while running does not change the window's background.** The review window takes it when it opens, and a theme never changes kind while the app runs: `Theme::followed` keeps the kind, macOS never reads an Omarchy theme (`omarchy_theme` is `None` in `src/platform/macos.rs`), and Linux moves from `Own` to `Omarchy` at most, both opaque. A future switch between `Own` and `Mac` would need `window.set_background_appearance`.
- gpui's blur view (`blurred_view_init_with_frame` in `gpui_macos/src/window.rs`) is an `NSVisualEffectView` with the material `UnderWindowBackground`, whose tint gpui strips: what shows through is the desktop blurred, untinted. The sidebar's colour is the whole tint.
- The sidebar is `underPageBackgroundColor` at alpha 0.9 (`SIDEBAR_COVER`, `palette/mac.rs`); every other ground is opaque (test `the_sidebar_alone_lets_the_desktop_through_in_the_mac_theme`). The review window's root paints `sidebar_ground` under the whole window and the page covers it opaque, so the desktop shows through the sidebar and the page's rounded left corners only. Cards and rows on the sidebar (the AI review card, a hovered or current row) stay opaque, mixed over the page.
- Contrast: `reading` in `mac.rs` now reads text against the sidebar over a white and over a black desktop, and `shortfalls` in `tests/it/contrast.rs` checks every text role drawn on the sidebar over both, for every theme. At 0.9 no colour moved: the `Colors` of all 16 Mac themes print the same as before the change. At 0.7 the muted, accent and state colours fall short (seen red). The smallest ratios at 0.9 are light over black: pink accent 4.56, success 4.58.
- Pictures cannot show the frost: `render_to_image` draws the translucent sidebar over black, with no desktop and no blur, so a light Mac picture shows a grey sidebar (`#dddddd`), the black-desktop case. Snapshots of `e5e7974c`, PR 12's tour, `00-top`, `20-settings`, `23-finish-review`, `72-title-bar-merged`, light and dark: `Own` matches step 3's pictures except the version label; Mac blue differs from step 3's in the sidebar only, and in the title bar's linked issues (data). The live window on a desktop was not seen: screen capture is blocked in auto mode.
- Step 3's open question, dark `72-title-bar-merged` of step 2 against step 3: below the title bar and outside the version label the two pictures are pixel-identical. The title bar shows "2 issues" in step 2's run and "#6" in step 3's, which is what GitHub returned, not a look change.
- `scripts/named-spacing`, run by `scripts/check` after deslop, fails on gpui's numbered spacing methods under `src/app` (`gap_2`, `px_4`, `mt_neg_1`, `p_0p5`, `m_1_2`); zero passes. `CODING_STANDARDS.md` had no text-size rule; its new rule "Sizes come from the theme" names both.
- For step 5: before and after pictures of the Mac theme show the light sidebar over black. To show the frost, a snapshot run would need a staged desktop under the window; else the PR says what the pictures leave out.
- Known open: hovered and current rows on the sidebar are opaque, so they show no frost; Apple's are translucent too.

## Notes from step 4b

2026-11-30, last code commit `a99a9744`.

- The frost is gone. `Theme::window_background` and the `Blurred` window are removed; every window is opaque. The sidebar is opaque in every theme (test `no_theme_lets_the_desktop_through_the_sidebar`), so `SIDEBAR_COVER`, the white and black desktop grounds in `reading` and in `tests/it/contrast.rs` are gone too.
- Mac grounds (`System` in `palette/mac.rs`) lean cool, as Xcode's dark editor (`#1f1f24`) does. They are chosen by eye, not read from AppKit: dark page `#1a1a1f` (AppKit `#1e1e1e`), sidebar `#222228`, card `#25252a`; light page `#f8f8fc`, sidebar `#eeeef3`, card white (and the light raised control and overlay are white too). Pressed is `#dcdce2` light, `#45454c` dark. Inline code in the dark is the label colour at 0.17 over the page (was 0.12), since the lighter card left it too little contrast on the card.
- The page meets the sidebar by `Colors::page_edge` (`PageEdge::Lifted` for `Own` and Omarchy, `Flush` for Mac). `page_corner()` and `page_shadow()` answer from it, and the page keeps its 1 px `subtle_border` on the left as the separator. The sidebar itself was already flush; only the page's rounded corner and shadow changed.
- The current row glow: `Colors::current_glow` (the accent's base colour at `CURRENT_GLOW` = 0.3, transparent for `Own` and Omarchy) drawn by `current_row_shadow()` as a 24 px blur with no offset, set on the current `sidebar_row`. At 0.18 it could not be seen in the dark; at 0.3 it is faint in the dark and barely there in the light. The sidebar's step list scrolls and clips, so the glow is cut at the list's edges, and a hovered row below paints over it. Contrast: text on the sidebar is checked under the full glow (`tests/it/contrast.rs`, ground "sidebar ... under the current row's glow"), all accents pass.
- Pictures (PR 12's tour; `00-top`, `01-top`, `02-top`, `20-settings`, light and dark): Mac in `snapshots/step4b-mac`, `Own` in `snapshots/step4b-own`, both under this session's scratchpad. `Own` against `step1-main` (`a6ac374c`): identical except the version label at the foot of the sidebar; dark `01-top` also differs in a few pixels that start at y 880 (the crop shows no visible change, not examined further). The Mac pictures read calm: cool greys, the sidebar and page told apart by ground and one hairline, no muddy mixes.
- The gate ended `ALL GREEN` with `CHANGELOG_NONE=1`. Tests added in `tests/it/mac_theme.rs`, all seen red; the two for `Own` (page lifted, no glow) were seen red by breaking `Own` temporarily.
- Known open: hovered rows on the sidebar are opaque and cover the glow; the Mac light card is white on a near-white page and leans on its hairline and `card_shadow`.
