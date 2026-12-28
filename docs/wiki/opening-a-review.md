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

- 2026-12-01, switching back and forth ("the loading screen shows for way too long"): see the next section.

## Switching between PRs (2026-12-01)

The app log had no timing lines, so the cause was measured by building the maintainer's PRs from a copy of their tours and state files (release build, no app, nothing sent to the host). Each open now writes one line per phase to the app log, `open <subject>: <phase> at <total> ms (+<since the last phase> ms)` (`src/open_clock.rs`).

The phases of a switch, in order, and what each waits on:

1. `asked where the open came from`: herdr (`hc`), only when a terminal sent the open; a pick in the switcher asks nothing.
2. `kept review found`, or `build started`: a stat of six files (the kept-review rule below).
3. `window raised`.
4. Inside the build, off the UI thread: `basic tour made` (only with no tour; the one step that asks the host), `tour read`, `code source found` (the clone and two `git cat-file -e`, 40-110 ms), `tour kept for the next open`, `findings followed`, `files read and cut` (the PR's cut, then one cut per older head a step or file was read at), `review set up`, `folder remembered`, `agents and IDE set up`.
5. `review ready`, `window swapped` (the old layout set aside, the new one made), `first frame painted`, and `code coloured` when the colours land.

There is no minimum veil time or timer; the veil shows while `ActivePr` names a PR it switches to.

What blocked: step 4's cuts from older read heads. A PR read before its branch merged the default branch has read heads whose diff to the tour's head holds every file the merge brought: 931-946 files for each of seven read heads of a 21-file PR, each cut in full, one after another. Measured "files read and cut", three runs each:

| PR | before | after |
|---|---|---|
| 21 files, 7 older read heads | 21.5-43.5 s | 0.26-0.32 s |
| 27 files, 8 older read heads | 6.7-7.1 s | 0.49-0.56 s |
| 30 files, no older read head | 0.31-0.33 s | 0.20-0.24 s |

Whole build (step 4) after: 0.31-0.38 s, 0.54-0.62 s and 0.25-0.31 s. The fix: an older head's cut reads only the review's own files (`pieces::cut_only`, `git diff -- <paths>` through `CodeSource::diff_of_files`), since only those get "since you read" labels, and the heads are cut on threads of their own. Moved out of the way of the first frame: the working-copy check (`git status`, 33-130 ms), now only the `CheckWorkingCopy` job the agenda runs right after the open, and the let-go of a moved local review's snapshots, now on a thread beside the build. Not measured: steps 5's window work, since the app was not run on real PRs; the new log lines will show it.

### Kept reviews

The last 4 reviews the window showed (`REVIEWS_KEPT`, `src/viewer/kept_reviews.rs`) are kept whole in memory: the `ReviewSession` with its review, rows, colours, scroll and the IDE link. Switching back to one shows it with no build and no veil; it then reads the host and the clone again as an open does (PR head and new commits, threads, viewed marks, status, working copy), and follows its agents again.

- Set aside (`ReviewSession::set_aside`, `Review::set_aside`): typing is saved, the reviewing mark comes off as on a close, the work timer, the window-focus reads and the tour and review agent follows stop, and the agenda starts no new work. Work already running lands in the kept review, since it may have sent something (a hand-off, a queued comment) whose record must not be lost or sent twice. Back on screen (`Review::back_on_screen`), the reviewing mark goes on again by the open's rule and every host read is due.
- Not kept: a review whose session runs a replacing job (re-pin, Refresh, reload, switch to the guided tour, move, drop) or types hand-offs into its agent, as those land on the session they started from; the review a reopen after Save builds again; a review whose tours are gone.
- Let go when its files changed: a kept review carries a stamp (modified time and size) of its guided and basic tour files, findings file, state file, `config.toml` and `summary.md` (`DiskStamp`). On the switch back the stamp is taken again; any difference lets it go and the PR is built as before, since its memory would write an old state over what another writer saved, and a new tour or config has to be built in. A change of the kept review's own state file by work that landed after it was set aside also lets it go: that costs one ordinary open, never a stale screen. An agent reply, fix reply, Ask-why reply or findings-done for a kept PR lets it go before the command writes its files, and Drop review lets it go at once.
- Toasts: a toast belongs to the review on screen. A kept review's notes (a comment sent, a failed job) wait in `ReviewToasts` (`src/viewer/toasts.rs`) and show when it is back on screen, oldest first. Toasts of the window, not of a review (settings saved, updates, language servers), show at once.
- Memory: a kept review holds its files' text, pieces and colours, a few MB for a big PR. Language servers are the app's, one set for every review, so keeping starts none.

## Open

- A PR with no tour at all (first open) still fetches before the first screen: the basic tour is pinned to the host's tips, so there is nothing earlier to show. The window is up with its veil meanwhile: `guided-review open` hands the PR to the app before anything is read from the host (2026-12-28; it used to make the basic tour itself first, so a click showed nothing until GitHub had answered). For a local review the CLI still makes the tour, from git alone, so a folder with nothing to review is refused in the terminal.
- Until the Reload lands, the state file may hold marks of the newer pin; the old screen can label a piece changed that is not.
- A clone that lacks the tour's commits still fetches them before the first screen; no local source has them.
- Every open cuts the diff again; nothing caches pieces between opens or across the CLI and the app.
- File reads spawn one `git` process each; one `git cat-file --batch` reader would save most of the 100-150 ms.
- An older head's cut still runs `git diff` once per head before the first frame; for a PR read at many heads it could move behind the first frame with its labels arriving later.

## Big files (2026-12-17)

The maintainer: opening a file of tens of thousands of lines halts the whole app. Four causes, each growing with the file:

- **The cut** looked through every symbol of the file for each line, and through every line for each symbol. `Symbols`, `SymbolChange`, `Hunk` and `FileBlock` now look things up: by slot (`SlotKey`), by line (`InnermostSpans`), and by binary search in a hunk. Nothing that runs per line or per piece may search the file's lines or pieces.
- **Every row was laid out before the first frame**, on the UI thread, so that the scrollbar is exact (`e27fd3db`). `ScreenList` (`src/app/screen_list.rs`) still does that up to 1,000 rows. In a longer page a row not drawn yet counts as high as the usual row in view, and gets its real height when drawn, so the thumb can drift by the few rows that are not code.
- **The focus rebuilt the page**: it follows the scroll, so a big page was built again every few lines. A move of the focus now keeps the rows (`Review::focus_on`).
- **A sideways scroll measured every line.** It now measures the line of most characters and the line of most bytes (`Page::widest_codes_of`).

Measured with release builds on Linux, generated files, the app in a headless session, its scroll script on a 30,000-line file with every tenth line changed (27,001 rows):

| | before | after |
|---|---|---|
| page built | 88 ms | 20-25 ms |
| first frames of the file | 1.5 s blocked | no block seen |
| each move of the focus while scrolling | about 320 ms blocked | no rebuild |
| work per frame while scrolling, p50 / max | not reached in 65 s | 1.8 / 4.5 ms |

A TypeScript or PHP file opened in time that grew with the cube of its length: 21.6 s at 6,000 lines before, 0.09 s after, and 1.1 s at 30,000 lines.
