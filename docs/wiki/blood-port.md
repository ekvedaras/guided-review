# Blood port

The rewrite of the app in [Blood](https://github.com/anomalyco/blood), on the branch `blood-rewrite`. What each feature's port stands at is in [Blood parity](blood-parity.md). The Rust code stays as the reference until its Blood replacement passes the ported tests.

## What was proven first (2026-12-30, Blood 0.0.28, Omarchy on x86_64)

| Risk | Result |
| --- | --- |
| A `ui` window | A Wayland window opens in a headless sway and draws a diff coloured by tree-sitter. Typed text, `é` included, reaches a `ui` text field through `wtype`. |
| Scrolling | A wheel event scrolls 200 rows in a scene test. Not tried with a pointer in a real window: the headless sway seat has none. |
| tree-sitter | The C library 0.27.1 and the Rust grammar 0.24.2 build through Blood's FFI from the sources the crates ship, and the grammar's own highlight query runs. The other grammars and the queries in `queries/` are not tried yet. |
| Child processes | `gh api` output is read, a failing `gh` is caught as a failure, and rust-analyzer answers an LSP `initialize` over its pipes. |
| macOS | Blood does not link for macOS from Linux: that needs Apple's linker and SDK. The `Blood` workflow builds and draws it on a macOS runner. |

## Decisions

- **`ui` is vendored** in `vendor/blood` as workspace members. Blood refuses a fetched package that reads headers outside its own folder, and `ui` on Linux needs wgpu-native's. The app also needs changes in `ui` (below).
- **A release needs no wgpu on the user's machine.** `scripts/fetch-native` unpacks wgpu-native v29.0.1.1 without its shared library and `scripts/blood-cc` points the linker at it, so it is linked in. The spike's picture was byte for byte the one drawn with the shared library.
- **tree-sitter is the C library, not Blood's `tree_sitter`**, which bundles an external scanner for JavaScript only. Rust, PHP, Python, TypeScript, Bash, CSS, HTML, YAML, SQL and Markdown need theirs.
- **Commands run through `scripts/blood`**, which fetches the native code and sets the compiler wrapper.

## Gaps in Blood 0.0.28 that the app needs filled

- **SVG pictures.** Blood's `svg` painted 0 pixels for a `<text>` and for a radial gradient; its README also lists dashes, `<style>`, clip paths, masks, patterns, filters, markers and images as missing. The app draws all SVGs with resvg.
- **Screen readers on Linux.** `ui` turns them off there (`linux/a11y_linux.c`: the capability is off until the objects are registered). gpui exposes the app through AccessKit.
- **Mouse side buttons**, which are Back and Forward: `linux/wayland_linux.c` passes on left, right and middle only.
- **Picking a folder on Linux**: `ui.desktop` returns `Unsupported`.
- **Wayland input method**: the code is in `ui`, but off, as its protocol files are not shipped. They are added in `vendor/blood`; composing text with an input method is not tried yet.
- **Clang 23.1.5**, Arch's current one, miscompiles some loops at `-O2` according to a warning from Blood, which asks for 23.1.8. Release builds must not use it.
