# disktree-tui

A keyboard-first terminal disk-space explorer with a nested treemap, built with
Rust, [ratatui](https://ratatui.rs/), and crossterm.

`disktree-tui` is a terminal re-imagining of
[huacnlee/disktree](https://github.com/huacnlee/disktree): scan a directory, see
a nested treemap sized by real disk usage, inspect what is large, mark items,
review the full paths, and move them to the system Trash without leaving the
terminal.

> Status: `v0.1.0`. Scan, browse, map, mark, review, Trash, permanent deletion,

![][ui_demo]

[ui_demo]: https://raw.githubusercontent.com/liyu1981/disktree-tui/main/assets/ui_demo.png
> Empty Trash, themes, color modes, mouse support, and responsive layouts are
> implemented and covered by tests. See [`docs/usage.md`](docs/usage.md) for the
> full keymap and safety model.

## Build

```sh
cargo build --release
cargo run
```

Requirements: Rust 1.89+, Linux or macOS, a UTF-8 terminal.

## Development data

`scripts/fake-data.sh` writes a throwaway developer tree that exercises every
category, nesting level, and scan hazard the UI handles (unreadable
directories, a broken symlink, a non-UTF-8 name, sparse files):

```sh
scripts/fake-data.sh --quick    # ./.fake-data, about 200 MB
scripts/fake-data.sh            # about 2 GB, for the size color bands
cargo run -- .fake-data
cargo run -- .fake-data --metric apparent   # the sparse files show up here
```

`--scale PCT` tunes every file size, `--large` (3x) reaches the big color bands.
The script refuses to overwrite a directory it did not create.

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
| `H` | Toggle dot-prefixed entries (shown by default) |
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
| `Mouse`: click / double-click | Select a row or tile / open a folder |
| `Mouse`: right click | Context menu (open, mark, review, copy, parent) |
| `Mouse`: wheel, Ctrl+wheel | Scroll the list / zoom the map |
| `Mouse`: drag | Pan the map when zoomed |
| `Mouse`: breadcrumb, sidebar tabs, modal buttons | All clickable |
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

Measured on a 10-core Linux machine with a release build (`v0.1.0`):

| Scenario | Result | Target |
|---|---|---|
| Scan `/usr` (115,062 files, 15,816 dirs, 4.8 GB) | **0.60 s** total (0.33 s walk + 0.27 s reduce) | 100k files < 1 s |
| Peak RSS during that scan | **28 MiB** | < 150 MiB @ 1M entries |
| Layout of 240 tiles at 120×40 | **< 1 ms** | < 5 ms |
| Map redraw | < 1 ms (cached layout, no queries during draw) | < 16 ms |

Two changes make the scan fast: the reducer buffers 8,192 rows per insert
transaction, and the four query indexes are created *after* the bulk insert and
reduction. Maintaining sorted indexes while appending every node cost ~2 s of the
2.5 s original scan.

The scanner runs in parallel (4 worker threads by default) with a single reducer
writing to a temporary SQLite index, so memory stays bounded by the current page
and the 240-node map preview rather than by the whole tree.

Reproduce:

```sh
cargo build --release
./target/release/disktree-tui --scan-only /usr     # prints totals and phase timings
```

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

## Install

```sh
cargo install --path .        # from a checkout
# or, from a release tarball:
tar -xzf disktree-tui-v0.1.0-<target>.tar.gz
install -m755 disktree-tui-v0.1.0-<target>/disktree-tui ~/.local/bin/
```

Release tarballs for `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin` are produced by CI for
every `v*` tag, with a SHA-256 checksum next to each archive.

## Documentation

- [`docs/usage.md`](docs/usage.md) — keymap, safety model, platform notes
- [`docs/qa.md`](docs/qa.md) — manual QA checklist
- [`docs/PLAN.md`](docs/PLAN.md) — product plan and parity matrix
- [`docs/phases.md`](docs/phases.md) — phased implementation plan
- [`docs/architecture.md`](docs/architecture.md) — architecture and algorithms
- [`docs/ux.md`](docs/ux.md) — terminal UX specification
- [`docs/research.md`](docs/research.md) — research notes

## License

MIT. See [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
