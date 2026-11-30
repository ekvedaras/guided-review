# Files list

2026-11-26, issue #137 ("a key that shows the changed files as a tree"). Code: `src/viewer/files_list.rs`, `ReviewCore::files_list` in `src/viewer/review/files.rs`, drawing in `src/app/components/files_sheet.rs`. Tests: `tests/it/files_list.rs`.

## Decisions

- **A popup, opened with `T`** (also the sidebar foot's Files button, and "N files changed" on the summary and overview). A prototype showed three looks: a panel on the right that stays open, a popup over the page, and a Files tab in the sidebar. The maintainer picked the popup: it is a key that opens a list, like `C` and `F`, and it has room for the steps of a file that many steps show. The prototype pictures came from a PR where almost every file is in one step, so the many-steps case was picked without being seen.
- **A file lists every screen that shows it, in reading order.** Return goes to the first, `1`-`9` or a click to that one, and the page lands on the file's box. A click on a row only moves the cursor, so a reviewer can look at a file's steps before going.
- **One model for both tour kinds.** A basic tour's file has one place, its own screen. The tree is `FileTree`, the one the basic sidebar draws, so both order and join folders the same way.
- **Read means every step that shows the file is read**, the rule the carry of reads after a re-pin uses. The safety net is not ticked, so it does not count.
- **Left walks up the tree** (maintainer, 2026-11-26): Left on a file folds its folder and puts the cursor on the folder; Left on a folded folder moves the cursor to the folder it is in and folds that one (`FilesList::fold_under_cursor`), as an IDE's tree does. A file row takes the room of a folder's chevron as well (`CHEVRON_ROOM`, 20 px), so its icon sits a step in from its own folder and not at the folder's chevron, where it read as the folder's sibling.
- **`?` searches.** The box on the search row (`components::search_row`) keeps the files whose path every word typed matches (fuzzy, ignoring case; the tree keeps its order, since a folder's place is its structure), with their folders unfolded; the folds come back when the box is empty. Escape in the box empties it and gives the keys back to the tree. Up and Down still move the cursor while typing, and Return goes to the first screen of the file under it.
- **The cursor starts on the first file the screen on show shows**, and is kept by name, so a fold or a refresh while the list is open does not move it.

## Known open

- Folds are not kept between openings of the list.
