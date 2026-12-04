# Guided review

Rust 2024 gpui app.

## The gate

`scripts/check` is the gate before every commit: change notes (`scripts/changes-check` against the open PR's base, else `origin/main`; `CHANGES_BASE=<ref>` overrides, `changelog: none` in the PR body skips the missing-note rule), fmt, clippy (which also fails when cargo warns that a dependency has code a future Rust will reject), `scripts/deslop`, tests, stopping at the first failure, ending on `ALL GREEN`. CI runs the same script. It finds `cargo` itself, rustup's (`~/.cargo/bin`) before any other, since a distro's cargo may be older than the pin. `rust-toolchain.toml` pins Rust for both, so CI's clippy is never newer than yours; raise it in its own commit.

- Start it with `run_in_background` and read only until it ends. A commit stages what is on disk, so edit nothing while it runs, and stage first or check `git diff` against what you commit.
- Agent sessions, worktrees included, share the main checkout's `target` folder (a git-ignored `.claude/.cargo/config.toml` in the main checkout with `[build] target-dir = "../target"`, which cargo reads from every worktree below it), since a `target/` per worktree (3-5 GB each) filled the disk on 2026-11-16. Two builds at once wait for each other's cargo lock. The gate builds through `scripts/cargo`, which runs cargo through [cargo-gc](https://cargo-gc.leostera.dev/) and removes what recent builds no longer use from that folder.
- One agent builds at a time. Never delete `target/` while a build runs. On 2026-11-17 two agents' gates after a wiped `target/` overloaded the maintainer's Mac, since macOS checks every new test binary (`syspolicyd`); see `docs/wiki/agent-builds.md`.
- Inner loop: `scripts/check <test-name-filter>` runs only matching tests. Clippy denies warnings, so while code is half-written, see a red test with `cargo test <filter>`. Run `cargo fmt` and `cargo clippy --all-targets -- -D warnings` first, and the full `scripts/check` once, when the change is done, not after every fix.
- Change files with the Edit and Write tools, not shell edits. In an agent worktree the sandbox has refused heredocs, `sed -i` without a backup suffix, and chained commands (2026-11-06).

## Module structure

`scripts/deslop` runs [deslop-please](https://github.com/deterministic-machines/deslop-please), a linter for deep modules and narrow interfaces, on this machine's target with all features. `.deslop-please/<target>.allow` lists the errors that existed when it came in, one file per target, since code behind a `cfg` differs per OS (`docs/wiki/deslop-please.md`). A listed error does not fail; a new one does.

- Fix a new error from first principles, not with a move that only hides it.
    - `module-cycle` and `tangle`: what layer of abstraction is each module? Which one belongs below the other?
    - `field-leak` and `shallow-module`: why do these fields or functions exist? How are they used? Fix the leaks of one type together, behind a narrow interface, not one leak at a time.
    - Draw a diagram of the structure before and after, for the maintainer.
- Never add lines to an allow list to pass the gate. A rename changes a key and may need one; say so in the PR.
- When the run says allowed errors are fixed, run `scripts/deslop --update-allow`, not the `deslop-please --update-allow` it prints: that one forgets `--all-features` and the other target.
- Outside CI, `scripts/check` warns, without failing, about lines the change adds to an allow list against the changes base (`scripts/deslop-added <base>`), so a reviewer sees new debt. Each one needs its reason in the PR.

## Tests

- Test data, scenes, fixtures, examples, docs and commit messages use invented names (`acme/shop`, `Order`, `Cart`), never names copied from the maintainer's PRs, screenshots, terminals or other repos, even ones an agent saw during the task. No word list: the check is where the name came from.
- All integration tests are one crate, `tests/it/main.rs`, one module per topic. A new file needs a `mod` line there.
- `tests/it/support/` holds the fixture repo, CLI runner and fake ports (`fake_ports.rs`). `tests/fixtures/` holds recorded data.
- `src/viewer/` is the window-free core and is tested through those fakes. `src/app/` is gpui with no window tests, so put logic behind a viewer method.
- New behaviour is test-first, one test at a time: write the test, stub the new code so it returns a wrong but plausible value (not `todo!()`: a panic is not an assertion failing, and one `todo!()` in a shared function fails every test that reaches it), run `scripts/red <full test name>` to see it fail on its assertion and record that in `.git/red-log`, then implement. A test that was never red proves nothing.
- A test that passes on the first run is broken on purpose, seen red with `scripts/red`, then restored. A "nothing happens" test (no event, no change) is red only after you make it happen in the code.
- `scripts/check` warns, without failing, about `#[test]` functions the change adds that `.git/red-log` lacks (not in CI). Judge each one; do not record a red you did not see.

## Install

The maintainer tries changes by hand with the installed binary (`~/.cargo/bin/guided-review`), run by its full path: a plain `guided-review` is the release install in `~/.local/bin`, which comes first on PATH, so `/tour` and normal use never run a trial build. Once the gate is green, run `cargo install --path . --locked` and check that `~/.cargo/bin/guided-review --version` shows HEAD's short sha with no `-dirty`. Commit first, since the sha names the commit. Do it yourself without asking, every time a change is ready for the maintainer to try; then tell them it is installed.

## Seeing the app

The snapshot scripts work on macOS only, and say so elsewhere: pictures need gpui's `render_to_image`, which this gpui has only on macOS, and `snapshot-compare` draws with Swift and AppKit. On Linux, a PR's pictures come from a Mac.

`scripts/snapshot <pr-url> [out-dir] [--only <name-start>,...] [--light|--dark]` writes PNGs of the app to `<out>/light` and `<out>/dark` (default `/tmp/guided-review-snapshots`): `NN-top`/`NN-end` of every tour screen, then the scenes from `20-settings` on, staged in `src/app/layouts/one_step/scenes.rs`. To check one change, take only the pictures it shows, e.g. `--only 00-top --dark`; the full run takes minutes. It builds the `snapshots` feature, runs on a throwaway HOME with only that PR's tour, and draws on a timer, so it works with the screen locked. A scene is taken once its picture is unchanged for 1s (20s cap), so finite animations end first. The PR needs a tour where `guided-review tour-path <pr-url>` says; use public PRs only (ekvedaras/guided-review#12 has one) for pictures that leave the machine. `screencapture` is blocked in auto mode.

`scripts/snapshot-compare <before-dir> <after-dir> <out-dir> [markers.json]` puts each scene side by side, before left. Markers number spots on the after picture, in its pixels: `{ "21-jump-palette": [{ "x": 640, "y": 260, "n": 1 }] }`.

Scenes show invented names only (see Tests): a picture goes into a PR and leaves the machine.

A PR that changes what the app shows puts before and after pictures in its Evidence: snapshot `main` and the branch, run `snapshot-compare`, and upload with `gh attach`. When the change is a small part of the window, crop both pictures to that part and a little around it before comparing (`sips -c <h> <w> --cropOffset <y> <x>`), one picture per changed spot. Open every picture with the Read tool before you upload it: on 2026-11-17 six crops with a wrong offset showed a file header instead of the title bar and went into a PR. When no scene shows the change, stage one in `scenes.rs` in the same PR, so the next change to it has a picture too.

## Change notes

Every change a user can see adds a note to `changes/`, in the same commit as the change: `changes/<added|changed|fixed|removed>-<slug>.md`, one or two sentences written for a user. A PR with many changes adds many notes. Read `changes/README.md` before writing one. The `change-notes` workflow fails a PR that touches `src/` or `skills/` with no new note; a line `changelog: none` in the PR body lets it pass.

## Releasing

Bump the version in `Cargo.toml` and `Cargo.lock`, then push the tag `v<version>`. The release workflow builds the archives and creates a draft release whose notes are the change notes added to `changes/` since the previous `v*` tag, grouped by kind, with the commit subjects folded under them. Review the draft on GitHub and publish it. A build that fails, or a draft that needs a fix, is fixed on `main` and the tag moved to the fix, before publishing. Publishing runs `release-published`, which deletes the release's notes from `main` in a commit of its own, so pull before you work on. Preview the notes locally with `scripts/release-notes <from-tag-or-empty> <to-ref>`, e.g. `scripts/release-notes "" main`.

## herdr

- herdr-core (`hc`) and herdr-app run the maintainer's live terminals. `.claude/settings.json` denies driving them directly. To try herdr, use `scripts/herdr-probe`: `start` gives a throwaway terminal, every other verb works only on those, and `clean` removes them when done.
- `herdr-app commands` gives each command's arguments; `herdr-app do <cmd> --help` does not. macOS has no `timeout`; use `perl -e 'alarm 10; exec @ARGV' -- <cmd>`.

## Read before changing code

- `CODING_STANDARDS.md`: the rules and lints.
- `GLOSSARY.md`: the domain words.
- `docs/wiki/index.md`: dated decisions, their reasons and what is known open. Check the cited commit before trusting a claim.
