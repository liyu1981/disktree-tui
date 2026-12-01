# Using disktree-tui

A keyboard-first disk-space explorer. Every action is reachable from the keyboard; the mouse
mirrors it. This page is the user-facing reference: keymap, safety model, platform notes, and
known limitations.

---

## 1. Launch and scan

```sh
disktree-tui                # saved path, $DISKTREE_ROOT, or $HOME
disktree-tui ~/projects     # scan a specific directory
disktree-tui --scan-only .  # print totals and errors, then exit
```

The path is chosen in this order: command-line argument, `DISKTREE_ROOT`, the last successful path
in the state file, `$HOME`, then `/`.

The scan runs in a background thread and reports live progress (folders, files, bytes, elapsed,
current path, errors). `Esc` cancels a scan and keeps the previous snapshot; `Ctrl+R` rescans the
current root.

Useful flags:

| Flag | Meaning |
|---|---|
| `--metric disk\|apparent\|files` | Initial metric |
| `--depth 1..3` | Initial map depth |
| `--hidden` / `--no-hidden` | Show (default) or hide dot-prefixed entries |
| `-t, --threads N` | Scanner reader threads (0 = automatic) |
| `--theme disktree\|ansi\|light\|mono` | Color theme |
| `--no-color`, `--ascii`, `--no-mouse` | Terminal fallbacks |
| `--config PATH`, `--state PATH` | Override config/state locations |
| `--scan-only` | Scan without the UI |

## 2. Keymap

`mod` means `Ctrl`; terminals do not receive `Cmd` reliably.

### Global

| Key | Action |
|---|---|
| `q` / `Ctrl+C` | Quit. With marks present, asks you to type `QUIT` |
| `?` / `F1` | Help (scroll with `j`/`k`, `PgUp`/`PgDn`) |
| `Esc` | Close the topmost modal; else clear the filter, cancel a scan, fit the map, or reset the selection |
| `r` / `Ctrl+R` | Rescan the current root |
| `p` / `Ctrl+L` | Edit the scan path |
| `m` | Cycle metric: disk → apparent → files |
| `H` | Toggle dot-prefixed entries (shown by default; the header flags `hidden off` when they are excluded) |
| `1` / `2` / `3` | Map depth |
| `s` / `S` | Cycle sort / reverse it |
| `/` | Filter direct children — the box in the header; typing filters live, `Enter` applies, `Esc` clears |
| `v` | Toggle map / list |
| `t` | Toggle the sidebar (overlay on narrow terminals) |
| `Tab` / `Shift+Tab` | Cycle the sidebar page: Contents → Details → Disk |
| `c` | Color mode: size / kind |
| `y` | Copy the selected path (OSC 52) |
| `e` | Show unreadable paths, when the scan had errors |

### Navigation

| Key | Action |
|---|---|
| `←` `→` `↑` `↓` / `h` `j` `k` `l` | Move the selection (spatial in the map, linear in the list) |
| `Enter` | Open the selected folder |
| `Backspace` | Parent folder |
| `Alt+←` / `Alt+→` | History back / forward |
| `PgUp` / `PgDn`, `Ctrl+U` / `Ctrl+D` | Page / half-page |
| `g` / `G` | First / last |
| `+` `=` / `-` `_` / `0` | Zoom in / out / fit |
| `Shift+arrows` | Pan the map while zoomed |

### Marks and removal

| Key | Action |
|---|---|
| `Space` | Mark / unmark the selection |
| `u` / `U` | Unmark the selection / clear all marks |
| `R` | Review marked items |
| `Enter` (in Review) | Move the reviewed items to Trash |
| `x` / `Delete` (in Review) | Exclude the focused item |
| `D` (in Review) | Switch to permanent deletion, then type `DELETE` |
| `E` | Empty the system Trash; type `EMPTY` to confirm |

### Mouse

Everything that is drawn as a control is clickable. Each frame rebuilds a list of hit regions in
paint order, so whatever is on top (a modal, the context menu, the sidebar overlay) receives the
click and nothing leaks through to the view underneath.

| Gesture | Action |
|---|---|
| Left click | Select a list row, map tile, or sidebar contents row |
| Header metric tabs | Switch disk / apparent / files |
| Header filter box | Focus the filter; `✕` clears it |
| Sidebar border tabs | Switch Contents / Details / Disk |
| Double click | Open a folder (list row or map tile) |
| Right click | Context menu: open, mark/unmark, review, copy path, parent |
| Wheel | Scroll the list; `Ctrl`+wheel zooms the map (a plain wheel over the map does nothing) |
| Drag | Pan the map while zoomed; a press that does not move is still a click |
| Breadcrumb segment | Jump to that ancestor |
| Sidebar tabs | Switch Contents / Details / Disk |
| Review rows / buttons | Focus an item, `x` exclude, `Enter` Trash, `D` permanent, `Esc` back |
| Confirm buttons | Submit the typed word, or cancel |
| Removal report / Help | Click anywhere in the panel to dismiss |

Mouse capture is on by default. Shift+drag still selects text in most terminals; `--no-mouse`
disables capture entirely and leaves the app fully usable.

### Reading the map

Tiles are squarified: each row of tiles is laid along the shorter side of the space left, so the
map grows columns and horizontal bands as needed and tiles stay close to square. (If it ever looks
like every tile is a full-width stripe, that is a layout bug, not a setting.)

Every tile is a flat card rather than a nested box:

- the card's top row is a thin **trim** line in a lighter tint of its fill;
- the bold name sits under the trim, with the active metric right-aligned when it fits;
- leaves add one dimmed `category · N files` line, containers spend their body on their children;
- containers are darkened so the cards they hold stand out; their header, a one-row gap, and one
  cell of padding on the other sides frame their children, and a nested card's trim row floats on
  the parent's surface instead of punching a hole through it;
- side-by-side tiles keep a one-cell gutter painted in the surface behind them, so gaps always read
  as the container (or the map canvas), never as the terminal background.

The selected tile is brightened and its trim turns accent-colored; a marked tile gets an amber trim
and a `✓` prefix. `--ascii` draws the trim with `_`. The legend on the bottom row maps colors to
size bands; `c` switches to category colors instead.

## 3. Safety model

Removal is review-first and deliberately hard to trigger by accident.

1. **Marking never deletes.** `Space` only records a mark. The status bar shows the mark count and
   total size.
2. **Review lists every path.** `R` shows each marked item with its full path, size, the total, and
   the file count.
3. **Trash is the default.** One `Enter` in Review moves items to the system Trash. Trash does not
   free space until it is emptied, and the app says so.
4. **Permanent deletion is typed.** `D` then `DELETE` (exact, case-sensitive). Empty Trash is a
   separate flow with its own `EMPTY` confirmation. Neither can be reached from a single keypress.
5. **Identity checks on every item.** Immediately before acting, the app re-stats each target and
   compares device, inode, size, modification time, and kind with the scan. Any mismatch aborts the
   whole plan with "Selection changed since scan. Press Ctrl+R to rescan." Nothing is partially
   deleted after a validation failure.
6. **No symlink following.** Permanent deletion opens directories with `O_NOFOLLOW` and unlinks
   relative to the parent descriptor; symlinks are removed, never traversed.
7. **No mount crossing.** Every directory is checked against the scan's device; the scan itself
   never descends into another filesystem.
8. **Ancestor checks.** Every ancestor from the root down to the item must be a real directory on
   the root device, so a symlink swapped in after the scan is refused.
9. **Root and overlaps.** The scan root can never be marked, and overlapping marks (parent plus
   child) are rejected. Marking a parent replaces its marked descendants.
10. **Partial failures are reported per item.** Items that were removed update the index and free
    space; the rest stay marked so you can retry or rescan.
11. **Trash failures never fall back to deletion.** If the Trash is unavailable, the app reports the
    error and keeps the file.

## 4. Performance notes

| Scenario | Target | Measured |
|---|---|---|
| Layout of 240 tiles | < 5 ms | < 1 ms |
| Redraw at 120×40 | < 16 ms | layout is cached; no queries during draw |
| Scan 100k files (warm SSD) | < 1 s | scanner is parallel with a single reducer |
| RSS after a 1M-entry scan | < 150 MiB | index lives in a temporary SQLite database |

The UI never queries SQLite while drawing: the current page and a bounded map preview (at most 240
nodes) are fetched on navigation, metric, depth, filter, or hidden-file changes.

## 5. Platform notes

### Linux

- Allocated size comes from `st_blocks × 512`; apparent size from `st_size`.
- Free space comes from `statvfs`.
- Trash follows the Freedesktop specification via the `trash` crate: the home Trash, or a
  per-filesystem `.Trash-$uid`. Empty Trash lists and purges the Trash the user can see.

### macOS

- The same metadata applies; APFS clones report independent allocated sizes (like Finder's
  "purgeable" accounting, the totals are physical blocks).
- Empty Trash asks Finder via `osascript -e 'tell application "Finder" to empty trash'`.
- Full Disk Access may be required to scan `~/Library`, `~/Documents`, or `~/Desktop`. Missing
  permissions show up as unreadable paths; totals are then partial.

### Both

- Symbolic links contribute 0 bytes and 0 files and are never followed.
- Hard-linked files count their bytes once, but each link counts as a file.
- Sparse files report their real allocated size, which can be far below their apparent size.
- Paths that are not valid UTF-8 are skipped and counted as unreadable.
- The terminal is restored on quit, `Ctrl+C`, panic, and `SIGTERM`.

## 6. Known limitations

- **Windows is not supported.** Linux and macOS only.
- **No live watching.** A scan is a snapshot; external changes need `Ctrl+R`.
- **Marks are not persisted.** Quitting with marks asks for confirmation.
- **No in-App Trash browser.** Trash is the undo; restore from your desktop environment.
- **No file preview or external opening.** The app inspects sizes, not content.
- **APFS clone deduplication is not modeled.** Clones are counted as independent blocks.
- **Non-UTF-8 paths are skipped.** They are reported, not stored.
- **Deep zoom is cell-based.** Text is not re-laid out for every zoom level; very small tiles
  remain reachable through the list.

## 7. Troubleshooting

| Symptom | Fix |
|---|---|
| "Terminal too small" | Resize to at least 60×18 |
| Colors look wrong | Try `--theme ansi` or `--no-color`; check `NO_COLOR` |
| Boxes render oddly | Use `--ascii` |
| Trash action fails | Check that a Trash implementation exists; the app will not fall back to deletion |
| Totals disagree with `du` | Expected. The scanner sums allocated blocks of regular files and deduplicates hard links; `du` also adds each directory's own blocks (typically 4 KiB per directory). Compare `find . -type f -printf '%b\n'` instead |
| Text selection is captured by the mouse | Shift+drag, or start with `--no-mouse` |
