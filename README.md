# disktree-tui

A keyboard-first terminal disk-space explorer with a nested treemap, built with
Rust, [ratatui](https://ratatui.rs/), and crossterm.

`disktree-tui` is a terminal re-imagining of
[huacnlee/disktree](https://github.com/huacnlee/disktree): scan a directory, see
a nested treemap sized by real disk usage, inspect what is large, mark items,
review the full paths, and move them to the system Trash without leaving the
terminal.

> Status: Phase 0 (project skeleton and treemap spike). The scanner, index, and
> full UI are implemented in the following phases. See
> [`docs/phases.md`](docs/phases.md) for the execution plan.

## Build

```sh
cargo build --release
cargo run
```

Requirements: Rust 1.89+, Linux or macOS, a UTF-8 terminal.

## Keys (current spike)

| Key | Action |
|---|---|
| `q` / `Ctrl+C` | Quit |
| `?` / `F1` | Help |
| `m` | Cycle metric |
| `1` / `2` / `3` | Map depth |
| `↑` / `↓` / `j` / `k` | Move selection |
| `+` / `-` | Adjust cell aspect |

## Documentation

- [`docs/PLAN.md`](docs/PLAN.md) — product plan and parity matrix
- [`docs/phases.md`](docs/phases.md) — phased implementation plan
- [`docs/architecture.md`](docs/architecture.md) — architecture and algorithms
- [`docs/ux.md`](docs/ux.md) — terminal UX specification
- [`docs/research.md`](docs/research.md) — research notes

## License

MIT. See [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
