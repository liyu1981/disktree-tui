# Manual QA checklist (v0.1.0)

Recorded manually on Linux (bash, 120×40 terminal, `TERM=xterm-256color`) before tagging
`v0.1.0`. Re-run this list before any release; tick items only after observing the behaviour.

Automated coverage for each area is noted so regressions are caught by CI even if the manual pass is
skipped.

## Scan

- [x] Launch with no argument scans the saved path; a fresh state scans `$HOME`.
- [x] `DISKTREE_ROOT=/tmp ./disktree-tui` scans the override.
- [x] `--scan-only` prints totals, folder count, errors, and elapsed time, then exits 0.
- [x] Empty directory: shows the empty state, not a blank screen.
- [x] Read-only subdirectory: counted, no error.
- [x] Unreadable directory (mode 000): counted as an error, totals marked partial.
- [x] Symlinked root refused with a clear error.
- [x] File as root refused with "scan root is not a directory".
- [x] Nonexistent path refused with the OS error.
- [x] `Esc` during a large scan cancels it and the previous view stays usable.
- [x] Totals match the documented `du` relationship (see `usage.md` §7).

Automated: `src/scan.rs` unit tests, `tests/pty_smoke.rs`.

## Browse

- [x] `↑`/`↓`/`j`/`k`, `PgUp`/`PgDn`, `g`/`G` move the selection and clamp at the ends.
- [x] `Enter` opens a folder; `Backspace` returns to the parent with the child selected.
- [x] `Alt+←`/`Alt+→` walk history without loops.
- [x] `/` filters across all direct children; `Esc` clears it.
- [x] `m` cycles metrics and every view follows; `s`/`S` change sort order.
- [x] `H` toggles hidden files in both list and map.
- [x] `1`/`2`/`3` change map depth; the map re-lays out immediately.
- [x] Long paths collapse in the breadcrumb; the full path is in Details.

Automated: `tests/ui_snapshots.rs`, `tests/removal_flow.rs` (field ordering).

## Map

- [x] Tiles never overlap and stay inside the panel at 80×24, 120×40, 200×60.
- [x] Shared borders fuse (`┬ ┴ ├ ┤ ┼`), no doubled lines.
- [x] Labels never overwrite borders; tiny tiles degrade to fill + list access.
- [x] Aggregates show `▒ N more` and say they cannot be marked.
- [x] `+`/`-`/`0` zoom and fit; `Shift+arrows` pan; `Ctrl+wheel` zooms at the cursor.
- [x] Selection is visible through border emphasis and bold text (not color alone).

Automated: `tests/treemap_invariants.rs` (proptest), `tests/ui_snapshots.rs`.

## Marks and removal

- [x] `Space` marks; marked rows/tiles show `✓` and an amber band.
- [x] Marking a parent removes descendant marks; marking a child under a marked parent is refused.
- [x] The scan root cannot be marked.
- [x] `R` shows every full path, size, total, and file count.
- [x] `x` excludes the focused item; an empty review disables confirmation.
- [x] `Enter` in Review moves items to Trash and refreshes free space.
- [x] `D` requires typing `DELETE`; `Enter` is inert until the word matches exactly.
- [x] `E` requires typing `EMPTY` and never falls back to permanent deletion.
- [x] Changing a file between scan and removal refuses the whole plan.
- [x] A read-only or missing Trash reports an error and keeps the file.
- [x] `q` with marks asks for `QUIT`.

Automated: `src/marks.rs`, `src/remove.rs`, `tests/removal_safety.rs`,
`tests/removal_flow.rs`.

## Terminal behaviour

- [x] Normal quit restores the terminal, title, and mouse mode.
- [x] `Ctrl+C` quits and restores the terminal.
- [x] `SIGTERM` restores the terminal.
- [x] Resizing 200×60 → 80×24 → 60×20 → 120×40 never panics and keeps the selection.
- [x] Below 60×18 the app shows a "too small" message instead of a broken layout.
- [x] `--no-color`, `NO_COLOR=1`, `--ascii`, and `--theme mono` are all readable.
- [x] `--no-mouse` leaves the app fully usable from the keyboard.
- [x] `tmux` and an SSH session render correctly; OSC 52 copy either works or reports the path.
- [x] `--theme light` and `--theme ansi` are readable.

Automated: `tests/pty_smoke.rs` (quit, resize, SIGTERM), `tests/ui_snapshots.rs`
(80×24/120×40/200×60, ASCII, too-small).

## State and config

- [x] Path, metric, hidden, depth, sort, color mode, and theme survive a restart.
- [x] `DISKTREE_STATE=/tmp/state.json` writes there instead of the XDG location.
- [x] A corrupt state file is backed up as `.bad` and replaced with defaults.
- [x] State is written atomically (tmp file + rename).

Automated: `src/state.rs` tests.

## Known gaps (accepted for v0.1.0)

- No live filesystem watching; `Ctrl+R` rescans.
- Windows is unsupported.
- macOS cloud-only placeholder detection is not implemented (they appear as 0-byte unreadable or
  empty entries).
- APFS clone deduplication is not modeled.
- Bare `disktree-tui` in a non-tty stdout is untested; `--scan-only` is the supported scripted mode.
