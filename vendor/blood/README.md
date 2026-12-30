# Vendored Blood packages

`ui` and the packages it needs (`abi`, `color`, `gpu`, `motion`), copied from https://github.com/anomalyco/blood at v0.0.28 (MIT, see LICENSE).

They are copied because Blood refuses a fetched package that reads C headers outside its own folder, and `ui` on Linux needs wgpu-native's. As workspace members they may.

Changes against v0.0.28:

- The `*_tests.blood` files, `ui`'s Android, web, terminal, desktop and example packages, and `ui`'s test dependency on `verify` are left out.
- `ui/linux/third_party/text-input-unstable-v3-*` is added, made with `wayland-scanner` from wayland-protocols. `ui` uses the Wayland input method only when these files exist.
