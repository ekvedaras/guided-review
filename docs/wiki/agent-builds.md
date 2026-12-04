# Agent builds and the maintainer's machine

On 2026-11-17 two background agents built at once after the coordinating session deleted `target/` (it had grown to 55 GB, 42 GB of it stale `target/debug/build`) while both were building. Both rebuilt everything from zero and each ran the full `scripts/check` several times. The maintainer's Mac reached load 20 with `syspolicyd` at 470% CPU, since macOS checks every new binary before it runs and each build and test run makes new ones. Other services failed (sketchybar could not start). Both agents were stopped.

The maintainer decided the same day, and wrote into [AGENTS.md](../../AGENTS.md) ("The gate"):

- One agent builds at a time. A coordinator runs build-heavy agents in sequence, not in parallel.
- Never delete `target/` while a build runs. Clean it only when no agent is building.
- Agents run `cargo fmt` and clippy first, filtered tests in the inner loop, and the full `scripts/check` once at the end, not after every fix.
- Agent sessions and worktrees share the main checkout's `target` folder (a git-ignored `.claude/.cargo/config.toml` in the main checkout with `[build] target-dir = "../target"`, which cargo reads from every worktree below it). Until 2026-12-04 this was `CARGO_TARGET_DIR` in `.claude/settings.json`, an absolute path that worked on one machine only and broke when the checkout moved, because a `target/` per worktree (3-5 GB each) filled the disk on 2026-11-16. Two builds at once then wait for each other's cargo lock.

On 2026-12-04 `target/` had reached 64 GB, 61 GB of it `target/debug`. The maintainer chose [cargo-gc](https://cargo-gc.leostera.dev/) over a periodic `cargo sweep`: it runs after each build, inside Cargo's lock on the profile folder, so it never removes units while another agent builds there, and it removes only units and incremental caches that the last 8 builds that used something new did not use. Its worst case is a rebuild.

- `scripts/check` and `scripts/red` build through `scripts/cargo`, which installs the pinned cargo-gc and runs `cargo gc <command>`. CI runs plain cargo: Swatinem/rust-cache trims its target.
- A plain `cargo test` outside the scripts is safe: cargo-gc counts what it built as used at its next run.
- Every worktree shares one target, and cargo-gc removes units of a package version no `Cargo.lock` lists. A branch that bumps a dependency therefore removes the old version's units, and other worktrees on `main` rebuild those crates.
- rust-analyzer's own `cargo check` (`target/flycheck0`) runs outside cargo-gc, so units only it uses age out and get rebuilt.
- One-off for a folder that grew before cargo-gc: run the gate once, then `scripts/cargo --unused --dry-run` and `scripts/cargo --unused`.
