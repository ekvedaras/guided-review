# Opening a review

2026-12-01, batch ask 13: "opening a PR, even one with a tour and earlier reading, takes too long; nothing on the host may block the first screen". Code: `build_and_show` and `start_build` in `src/app/mod.rs`, `open_review` in `src/open_review.rs`, `OpenedSubject::open_review` in `src/opened_subject/mod.rs`, `ReviewBuilder::build` in `src/viewer/review_builder.rs`, `ReviewCore::open` in `src/viewer/review.rs`, `pieces::cut` in `src/pieces.rs`.

## What runs before the first screen

For a PR whose tour and state file are on disk, in order:

1. The app takes the request, claims the terminal off the UI thread, and asks herdr whether an agent it started sent the open (`origin_of`, awaited, 6-11 ms).
2. The build starts off the UI thread, then the window is raised (or, with no window, a placeholder opened). Before 2026-12-01 the build started only after that window was there.
3. The build (`open_review`): load the tour; find the clone (`[clones]` in the config) and check that it holds both pinned commits (`git cat-file -e`, about 35 ms); state file; findings catch-up; `git diff` base..head; read both sides of every file cut by symbols (8 `git` processes at once); cut every file into pieces; one more cut from each older head a step or file was read at; then the clone's folder is remembered.
4. `ReviewSession::new` (language servers set up, under 25 ms), then the first frame, 12-15 ms after the window.

No host read runs in steps 1-4. Every read of the host (PR head, description, issues, origin, threads, pending review, reviews, status, viewed sync) is a `WorkAgenda` job that starts when the session is made and lands 0.35-1.9 s after the first screen, each filling in its part. The one host-dependent step is `git fetch` in `LocalGit::fetch_missing_commits`, which runs only when the clone lacks the tour's commits and the first screen cannot be shown from the last shown tour (see Decisions); with no clone at all the code comes from the host's API.

## Measured

Release builds on the maintainer's Mac, the app already running, another PR on screen; one or two runs each, so read them as ±30 ms. "Build" is `open_review`; "screen" is the open request to the window shown.

| PR | build before | build after | screen before | screen after |
|---|---|---|---|---|
| 16 files, this repo | 97-102 ms | 102 ms | 116-140 ms | 97-117 ms |
| 15 files, large PHP repo | 353 ms | 238 ms | | |
| 23 files, large PHP repo | 359-371 ms | 231 ms | 403 ms | 242 ms |
| 28 files, large PHP repo | 484-509 ms | 279 ms | 555 ms | |

Inside the 23- and 28-file builds before the change: finding the clone 15 / 8 ms, commit checks 33 ms, `git diff` 14 / 18 ms, file reads about 100-150 ms (376 / 453 ms one after another), and the symbol cut itself 175 / 300 ms of CPU with every file already read. After: the cut 83 / 81 ms.

Started cold (no app running), `guided-review open` took 1725 ms on the first run of a new binary, of which 764 ms passed between the herdr check and the build's start while the first window opened; later cold runs took 772 and 447 ms. Part of the first run is likely macOS checking the new binary (see [agent builds](agent-builds.md); not checked).

## Decisions

- 2026-12-01: the ask's premise, that host data blocks the first screen, did not hold: no host read ran before it in any run. The work went to what did run first: the cut of each file now runs on up to 8 threads (`cut_each`, results in diff order), and the build starts before the window that waits for it is opened or raised (`start_build`).

- 2026-12-01, ask 16: a PR's clone that lacks the commits of the tour on disk (an agent or the CLI re-pinned it elsewhere) no longer fetches before the first screen. `ReviewBuilder::build` keeps a copy of every PR tour it builds from (`<n>.last-shown.json`, `Tour::last_shown_path_for`); `OpenedPr::first_screen_of` builds from that copy when the clone holds its commits and the tour's are missing (`clone_that_holds`, no network), and the app then starts the Reload job, which reads the tour on disk, fetches and swaps the review in with what the reviewer did carried over. A copy, not a cache of cut pieces, since the cut is about 250 ms and the old tour is what makes the old pieces meaningful. `TourReloader` reads the shown tour (basic or guided), not only the guided one.

## Open

- A PR with no tour at all (first open) still fetches before the first screen: the basic tour is pinned to the host's tips, so there is nothing earlier to show.
- Until the Reload lands, the state file may hold marks of the newer pin; the old screen can label a piece changed that is not.
- A clone that lacks the tour's commits still fetches them before the first screen; no local source has them.
- Every open cuts the diff again; nothing caches pieces between opens or across the CLI and the app.
- File reads spawn one `git` process each; one `git cat-file --batch` reader would save most of the 100-150 ms.
- The cuts from older read heads run one after another.
