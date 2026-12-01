# Dark neutrals

2026-11-12, commit c0ac79a. Code: `Colors::dark` in `src/app/components/palette.rs`.

## Dark neutrals

Dark greys carried a blue cast (OKLCH chroma about 0.025 to 0.04 at the brand's hue) where light mode's greys sit at about 0.007 to 0.017. Each dark neutral kept its lightness and its chroma was cut to 30 percent (grounds, surface, overlay, raised, inset, hover, pressed, borders, text, sidebar text, muted text, code comment), so contrast against the grounds is unchanged. The quiet page wash stays a faint cool tint on purpose (`page_wash`). Accent, state and trail colours and the `ink` ladder (which light mode shares) are untouched; dark roles hold their own values instead of reading `ink` steps.

The 30 percent figure is one number from one script run, judged by the maintainer by hand. Another step is a cheap change per role.

## Darker dark grounds (2026-12-01)

The maintainer found the dark Mac theme washed out: the PR description card, the sidebar and the comment box read light and blue-grey against the text. Dark Mac page `#151a24` to `#11151d`, sidebar `#1c2230` to `#171c27`, card `#212837` to `#1a202c` (blue still leads red by at least 0.04); the label alpha 0.847 to 0.92, so text and sidebar text reach about 14:1 on the sidebar. A text field in the dark is `Fills::well`, black at 0.28 over its card, darker than the card, not the label at 0.07 (`well_fill`; the light keeps 0.07). The light slate box of the maintainer's picture was the focus ring: a spread `BoxShadow` paints under the whole field, and the see-through well let its accent through, so a focused field turned light. The ring is now a 3 px edge drawn outside the field only (`Field` in `text_box.rs`). `Own` dark: `sidebar_text` `#dddde0` to `#e6e6e9`; its grounds are untouched. Chosen by eye, not from a script; one constant per role.

Colour space: from 2026-12-01 the palette is written in OKLCH ([oklch-palettes.md](oklch-palettes.md)); the values are the same colours as before. Mixes are still in sRGB.

## The Ask panel's look (removed)

The Ask panel was removed on 2026-11-27 ([agent-threads.md](agent-threads.md)); `ask_panel.rs` is gone. Two rules from its look still apply to any panel that sits beside the page:

- It lies on the page as the page lies on the sidebar (38a3dd5): rounded corners on the side that faces the page (`radii.card`), a hairline `subtle_border` and the leftwards `page_shadow`, one shadow for every such layer. Because gpui clips children to a rectangle, a wrapper with the page's `background` goes under the rounded corners, so they cut into the page and not into the sidebar's ground.
- Rejected: letting the page run under the panel with a negative margin. It hides the page's right edge, scrollbars included.
