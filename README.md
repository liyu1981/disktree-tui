# dtui

A keyboard-first terminal disk-space explorer with a nested treemap, built with
Rust, [ratatui](https://ratatui.rs/), and crossterm.

`dtui` is a terminal re-imagining of
[huacnlee/disktree](https://github.com/huacnlee/disktree): scan a directory, see
a nested treemap sized by real disk usage, inspect what is large, mark items,
review the full paths, and move them to the system Trash without leaving the
terminal.

![ui demo](assets/ui_demo.png)

> Status: `v0.1.0`. Scan, browse, map, mark, review, Trash, permanent deletion,
> Empty Trash, themes, color modes, mouse support, clickable breadcrumbs and
> status bar, and responsive layouts — all covered by tests.

## Install

### From source

```sh
cargo install --path .   # produces the `dtui` binary
```

### Prebuilt binaries (one-liners)

Replace `<TAG>` with the release tag (e.g. `v0.1.0`).

**Linux (bash):**

```sh
TAG=<TAG>; curl -fsSL "https://github.com/liyu1981/disktree-tui/releases/download/$TAG/dtui-$TAG-x86_64-unknown-linux-gnu.tar.gz" | tar -xz -C ~/.local/bin && chmod +x ~/.local/bin/dtui
```

**macOS (bash):**

```sh
TAG=<TAG>; curl -fsSL "https://github.com/liyu1981/disktree-tui/releases/download/$TAG/dtui-$TAG-aarch64-apple-darwin.tar.gz" | tar -xz -C ~/.local/bin && chmod +x ~/.local/bin/dtui
```

**Windows (PowerShell):**

```powershell
$TAG="<TAG>"; Invoke-WebRequest -Uri "https://github.com/liyu1981/disktree-tui/releases/download/$TAG/dtui-$TAG-x86_64-pc-windows-msvc.zip" -OutFile dtui.zip; Expand-Archive dtui.zip -DestinationPath .; Remove-Item dtui.zip
```

Release tarballs for `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin` are produced by CI for
every `v*` tag, with a SHA-256 checksum next to each archive.

## Quick start

```sh
dtui                   # scan $HOME (or the last path in the state file)
dtui ~/projects        # scan a specific directory
dtui --scan-only .     # print totals and errors, then exit
```

### Everyday workflow

1. **Scan** a directory — `dtui` walks it in the background and shows a treemap.
2. **Browse** with arrow keys / `hjkl`, or click tiles and rows with the mouse.
3. **Mark** items you want to remove with `Space`.
4. **Review** with `R` — every marked path is listed with its full path and size.
5. **Remove** — `Enter` in Review moves items to Trash; `D` then type `DELETE` for
   permanent removal. `E` empties the Trash (type `EMPTY` to confirm).

Marking never deletes anything; every item is re-validated against the live
filesystem immediately before removal.

## Features

| Area | What you get |
|---|---|
| **Scan & browse** | Background scan with live progress; treemap and list views; zoom/pan/fit; map depth 1–3 |
| **Navigation** | Arrow keys / `hjkl`, `Enter` to open, `Backspace` for parent, `Alt+←`/`→` history |
| **Filtering** | `/` filters direct children live; `Enter` applies, `Esc` clears |
| **Metrics** | Cycle disk / apparent / files with `m`; size- or category-colored tiles |
| **Marking** | `Space` mark/unmark, `u`/`U` unmark selection or clear all |
| **Review & removal** | `R` opens the review modal (always, even with no marks); Trash or permanent deletion |
| **Clipboard** | `y` copies the selected path (OSC 52); click `⧉` in the breadcrumb bar to copy the current path |
| **Mouse** | Click rows, tiles, breadcrumbs, sidebar tabs, metric tabs, filter box, modal buttons; right-click context menu; wheel scrolls/zooms; drag pans |
| **Safety** | Every item re-validated (device, inode, size, mtime, kind) before removal; no symlink following; no mount crossing; root and overlapping marks refused |
| **Themes** | `disktree` (default), `ansi`, `light`, `mono`; color mode size/kind; `--no-color`, `--no-mouse`, `--ascii` |

See [`docs/usage.md`](docs/usage.md) for the complete keymap, safety model, and platform notes.

## Documentation

- [`docs/usage.md`](docs/usage.md) — user guide: launch, keymap, safety, platforms, troubleshooting
- [`docs/dev.md`](docs/dev.md) — build, dev data, performance notes (maintainer info)
- [`docs/architecture.md`](docs/architecture.md) — architecture and algorithms
- [`docs/ux.md`](docs/ux.md) — terminal UX specification
- [`docs/plan.md`](PLAN.md) — product plan and parity matrix
- [`docs/phases.md`](phases.md) — phased implementation plan
- [`docs/qa.md`](qa.md) — manual QA checklist
- [`docs/research.md`](research.md) — research notes

## License

MIT. See [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
