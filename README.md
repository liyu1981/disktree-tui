# disktree-tui

A keyboard-first terminal disk-space explorer with a nested treemap, built with
Rust, [ratatui](https://ratatui.rs/), and crossterm.

`disktree-tui` is a terminal re-imagining of
[huacnlee/disktree](https://github.com/huacnlee/disktree): scan a directory, see
a nested treemap sized by real disk usage, inspect what is large, mark items,
review the full paths, and move them to the system Trash without leaving the
terminal.

> Status: Phase 2 (explorer shell and directory list). The scanner, SQLite
> index, list/map views, filtering, sorting, and persistent state are working.
> Treemap interaction, marks/removal, and release hardening follow. See
> [`docs/phases.md`](docs/phases.md) for the execution plan.

## Build

```sh
cargo build --release
cargo run
```

Requirements: Rust 1.89+, Linux or macOS, a UTF-8 terminal.

## Keys

| Key | Action |
|---|---|
| `q` / `Ctrl+C` | Quit |
| `?` / `F1` | Help |
| `v` | Toggle map / list |
| `↑` / `↓` / `j` / `k` | Move selection |
| `PgUp` / `PgDn` | Page |
| `g` / `G` | First / last |
| `Enter` | Open folder |
| `Backspace` | Parent folder |
| `Alt+←` / `Alt+→` | History back / forward |
| `Tab` / `Shift+Tab` | Cycle sidebar page |
| `m` | Cycle metric (disk / apparent / files) |
| `s` / `S` | Sort / reverse |
| `H` | Toggle hidden files |
| `1` / `2` / `3` | Map depth |
| `/` | Filter direct children |
| `p` / `Ctrl+L` | Scan another path |
| `Ctrl+R` | Rescan root |
| `Esc` | Cancel scan / clear filter |

## Documentation

- [`docs/PLAN.md`](docs/PLAN.md) — product plan and parity matrix
- [`docs/phases.md`](docs/phases.md) — phased implementation plan
- [`docs/architecture.md`](docs/architecture.md) — architecture and algorithms
- [`docs/ux.md`](docs/ux.md) — terminal UX specification
- [`docs/research.md`](docs/research.md) — research notes

## License

MIT. See [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
