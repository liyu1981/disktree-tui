# disktree-tui

A keyboard-first terminal disk-space explorer with a nested treemap, built with
Rust, [ratatui](https://ratatui.rs/), and crossterm.

`disktree-tui` is a terminal re-imagining of
[huacnlee/disktree](https://github.com/huacnlee/disktree): scan a directory, see
a nested treemap sized by real disk usage, inspect what is large, mark items,
review the full paths, and move them to the system Trash without leaving the
terminal.

> Status: Phase 5 (polish). Scanner, SQLite index, list/map views, filtering,
> sorting, persistent state, marks, Review, Trash, permanent deletion, Empty
> Trash, themes, color modes, mouse support, and responsive layouts are working.
> Release hardening follows. See [`docs/phases.md`](docs/phases.md) for the
> execution plan.

## Build

```sh
cargo build --release
cargo run
```

Requirements: Rust 1.89+, Linux or macOS, a UTF-8 terminal.

## Keys

| Key | Action |
|---|---|
| `q` / `Ctrl+C` | Quit (asks for `QUIT` if marks exist) |
| `?` / `F1` | Help |
| `v` | Toggle map / list |
| `arrows` / `hjkl` | Move selection (spatial in the map) |
| `PgUp` / `PgDn` | Page |
| `g` / `G` | First / last |
| `Enter` | Open folder |
| `Backspace` | Parent folder |
| `Alt+←` / `Alt+→` | History back / forward |
| `Tab` / `Shift+Tab` | Cycle sidebar page |
| `t` | Toggle sidebar |
| `m` | Cycle metric (disk / apparent / files) |
| `s` / `S` | Sort / reverse |
| `c` | Color mode: size / kind (code, caches, builds, ...) |
| `H` | Toggle hidden files |
| `1` / `2` / `3` | Map depth |
| `+` / `-` / `0` | Zoom in / out / fit |
| `Shift+arrows` | Pan the map when zoomed |
| `/` | Filter direct children |
| `p` / `Ctrl+L` | Scan another path |
| `Ctrl+R` | Rescan root |
| `e` | Show unreadable paths (when the scan had errors) |
| `Space` | Mark / unmark the selection |
| `u` / `U` | Unmark selection / clear all marks |
| `R` | Review marked items |
| `Enter` (in Review) | Move reviewed items to Trash |
| `D` (in Review) | Permanent deletion (type `DELETE`) |
| `E` | Empty the Trash (type `EMPTY`) |
| `y` | Copy the selected path (OSC 52) |
| `Mouse`: click / double-click | Select / open |
| `Mouse`: right click | Context menu (open, mark, review, copy, parent) |
| `Mouse`: wheel, Ctrl+wheel | Scroll the list / zoom the map |
| `Mouse`: breadcrumb | Jump to that ancestor |
| `Esc` | Cancel scan / clear filter / fit map |

## Safety model

- Marking never deletes. `R` opens a review screen listing every marked path, its
  size, and the total.
- Trash is the default and needs one `Enter` from Review. Trash does not free
  space until it is emptied.
- Permanent deletion requires typing `DELETE`. Empty Trash requires typing
  `EMPTY`.
- Every item is re-validated against the live filesystem (device, inode, size,
  mtime, kind) immediately before removal; if anything changed, removal is
  refused with "Selection changed since scan. Rescan before removing."
- Permanent deletion is `openat`/`unlinkat` relative, never follows symlinks,
  reads each directory fully before unlinking, and refuses to cross a mount
  point.
- The scan root can never be marked or removed, and parent/child mark conflicts
  are rejected (marking a parent replaces its marked descendants).

## Performance

Measured on an ordinary development machine in debug builds (release is
faster):

| Scenario | Result |
|---|---|
| Layout of 240 tiles at 120×40 | < 1 ms per layout (target < 5 ms) |
| Scan of a small fixture (3 files) | < 10 ms |
| Map redraw | cached layout, no SQLite queries during draw |

The scanner runs in parallel (4 worker threads by default), with a single
reducer writing to a temporary SQLite index so memory stays bounded by the current
page and map preview.

## Themes

`--theme disktree` (default), `ansi`, `light`, or `mono`. `--no-color` and
`NO_COLOR` force `mono`; `--ascii` replaces box-drawing with `+ - |`. The chosen
theme and color mode persist in the state file.

## Known limitations

- Windows is not supported in v1 (Linux and macOS only).
- A scan is a snapshot: external changes are not watched. Press `Ctrl+R` to
  rescan.
- Symbolic links and other filesystems are not traversed; hard-linked bytes are
  counted once.
- Paths that are not valid UTF-8 are skipped and reported as unreadable.
- Marks are not persisted; quitting with marks asks for confirmation.

## Documentation

- [`docs/PLAN.md`](docs/PLAN.md) — product plan and parity matrix
- [`docs/phases.md`](docs/phases.md) — phased implementation plan
- [`docs/architecture.md`](docs/architecture.md) — architecture and algorithms
- [`docs/ux.md`](docs/ux.md) — terminal UX specification
- [`docs/research.md`](docs/research.md) — research notes

## License

MIT. See [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
