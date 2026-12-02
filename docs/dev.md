# Development notes

This page is for developers and maintainers: build instructions, dev data,
performance notes, and implementation context. User-facing documentation lives
in [`docs/usage.md`](usage.md).

## Build

```sh
cargo build --release
./target/release/dtui
```

Requirements: Rust 1.89+, Linux or macOS, a UTF-8 terminal.

The package name is `dtui` but the binary is also named `dtui` via an explicit
`[[bin]]` entry in `Cargo.toml`, so `cargo install --path .` produces a `dtui`
executable.

### Git hooks

The repo ships a tracked pre-commit hook that blocks a commit unless
`cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` both pass.
Enable it once per clone:

```sh
git config core.hooksPath .githooks
```

Bypass a single commit (emergency only) with `git commit --no-verify`.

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

## Performance notes

| Scenario | Target | Measured (Linux, release) |
|---|---|---|
| Layout of 240 tiles | < 5 ms | < 1 ms |
| Redraw at 120×40 | < 16 ms | layout is cached; no queries during draw |
| Scan 100k files (warm SSD) | < 1 s | ~0.60 s for /usr (115k files, 4.8 GB) |
| Peak RSS during a 1M-entry scan | < 150 MiB | ~28 MiB |

Two changes make the scan fast: the reducer buffers 8,192 rows per insert
transaction, and the four query indexes are created *after* the bulk insert and
reduction. Maintaining sorted indexes while appending every node cost ~2 s of
the 2.5 s original scan.

The scanner runs in parallel (4 worker threads by default) with a single reducer
writing to a temporary SQLite index, so memory stays bounded by the current page
and the 240-node map preview rather than by the whole tree.

Reproduce scan timing:

```sh
cargo build --release
./target/release/dtui --scan-only /usr     # prints totals and phase timings
```

The UI never queries SQLite while drawing: the current page and a bounded map
preview (at most 240 nodes) are fetched on navigation, metric, depth, filter, or
hidden-file changes.

## Documentation

- [`docs/usage.md`](usage.md) — user-facing keymap, safety model, platform notes
- [`docs/architecture.md`](architecture.md) — architecture and algorithms
- [`docs/ux.md`](ux.md) — terminal UX specification
- [`docs/plan.md`](PLAN.md) — product plan and parity matrix
- [`docs/phases.md`](phases.md) — phased implementation plan
- [`docs/qa.md`](qa.md) — manual QA checklist
- [`docs/research.md`](research.md) — research notes
