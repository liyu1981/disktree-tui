# disktree-tui — Implementation Plan

**Status:** implemented (v0.1.0); see [`usage.md`](usage.md) for the shipped behaviour  
**Date:** 2026-12-01  
**Reference:** [huacnlee/disktree](https://github.com/huacnlee/disktree) at commit `aa89f6b` (2026-11-25), MIT  
**Target:** a keyboard-first, mouse-friendly terminal disk-space explorer for Linux and macOS, written in Rust.

---

## 1. Executive summary

`disktree-tui` is a terminal re-imagining of huacnlee/disktree: scan a directory, see a nested
treemap sized by real disk usage, inspect what is large, mark items, review the full paths, and
move them to the system Trash (or delete permanently) without leaving the terminal.

The upstream project is a native GUI built with `nsh`/TSX plus an in-process Rust scanner. It is
visually rich (treemap transitions, pinch gestures, native window chrome), but its core value is
not the window: it is the combination of

- a fast, parallel, same-filesystem scanner that measures **allocated blocks**, **apparent size**,
  and **file count**;
- a nested treemap that makes large directories obvious at a glance;
- a bounded, paged directory browser with filtering and aggregate tiles;
- a careful, review-first removal workflow with system Trash, permanent deletion, and Empty Trash.

This plan keeps that feature set and replaces the GUI shell with a modern TUI:

- **Rust + ratatui + crossterm**, single binary, no daemon, no network, no JS runtime.
- **SQLite-backed temporary index** so a multi-million-entry scan does not have to live in RAM and
  the UI only ever reads bounded pages and a bounded map preview.
- **Squarified treemap with terminal-cell aspect correction**, fused box-drawing borders, truecolor
  with 256/16/no-color fallbacks, and a list view that is always available when the map is too small.
- **Keyboard-first navigation** (arrows/Vim keys, spatial movement in the map, breadcrumbs, filter,
  metrics, depth) with mouse support (click, double-click, right-click, wheel, drag).
- **Safety-first removal**: marking never deletes; review shows every full path; Trash is the
  default; permanent deletion requires typing a confirmation word; Empty Trash is a separate flow.
- **Persistent, predictable state**: last directory, metric, hidden-files setting, depth, sort,
  theme, and layout preferences survive restarts.

The plan is intentionally staged so the riskiest parts (scanner/index and treemap rendering) are
validated by small spikes before the full UI is built.

**Recommended stack:** Rust 2024 edition, MSRV 1.89, `ratatui` 0.30.2, `crossterm` 0.29,
`rusqlite` 0.43 (bundled SQLite), `trash` 5.4, `clap` 4.6, `serde`/`toml`/`serde_json`.

---

## 2. Goals and success criteria

### 2.1 Product goals

1. **Answer “what is filling this disk?” in seconds.** Launch, scan the saved or requested
   directory, and show a readable map without a setup wizard.
2. **Make the terminal feel intentional, not like a GUI squeezed into text.** Responsive layout,
   clear hierarchy, good default colors, no flicker, no giant empty boxes, no unreadable slivers.
3. **Make cleanup safe and reviewable.** Nothing is removed until the user sees the full paths,
   the total, and an explicit confirmation. Trash is the default; permanent deletion is a separate,
   typed confirmation.
4. **Stay responsive on large trees.** The UI must remain interactive while scanning and after a
   multi-million-entry scan; memory must be bounded by the index cache and the current view, not by
   the whole tree.
5. **Be usable over SSH and in ordinary terminals.** No GPU, no image protocol, no Nerd Font
   requirement, graceful behavior at 80×24 and in `NO_COLOR`/ASCII environments.

### 2.2 Functional success criteria (definition of done)

- [ ] Launch with no arguments scans the saved directory, or `$HOME` if none, or `DISKTREE_ROOT`.
- [ ] Scan reports live progress (folders, files, bytes, elapsed, current path, errors) and can be
      cancelled; cancelling keeps the previous snapshot.
- [ ] Treemap shows nested rectangles sized by the selected metric, colored by size, with a legend,
      depth control (1–3), and an aggregate tile for items not displayed.
- [ ] Directory list is scrollable, sorted by the selected metric, filterable across **all** direct
      children (not only the visible page), with size bars and a total count.
- [ ] Selecting a tile or row updates the sidebar details; `Enter` enters a directory; breadcrumbs
      and parent/history navigation work; long paths collapse without breaking the layout.
- [ ] `Space` marks/unmarks; parent/child marking conflicts are prevented; aggregate tiles cannot be
      marked; marked items are visually distinct without relying on color alone.
- [ ] Review shows every marked full path and size; items can be excluded; moving to Trash works;
      permanent deletion requires typing `DELETE`; Empty Trash is a separate typed confirmation.
- [ ] Removal validates device/inode/size/mtime before acting and refuses if the tree changed since
      the scan; symlinks are never followed; permanent deletion never crosses a mount point.
- [ ] Disk free/total/used is shown and refreshed after removal.
- [ ] State (path, metric, hidden, depth, sort, theme) persists; `DISKTREE_STATE` and
      `DISKTREE_ROOT` override it.
- [ ] Works at 80×24 and 200×60; resizing never panics; terminal is restored on quit, `Ctrl+C`,
      panic, and `SIGTERM`.
- [ ] Keyboard-only workflow covers every action; mouse workflow covers select, open, context menu,
      scroll, zoom, pan, breadcrumb, and modal buttons.
- [ ] `--no-color`, `NO_COLOR`, and `--ascii` produce a readable UI.
- [ ] Automated tests cover scanner semantics, index queries, treemap invariants, removal safety,
      and UI snapshots; a PTY smoke test launches the binary and completes a scan.

### 2.3 Performance targets (to validate, not promises)

| Scenario | Target |
|---|---|
| Startup to first frame | < 100 ms |
| Scan 100k files (warm cache, SSD) | < 1 s |
| Scan 1M files (warm cache, SSD) | < 10 s |
| UI interaction after scan | < 50 ms per action |
| Treemap layout for 240 tiles | < 5 ms |
| Redraw (120×40, 240 tiles) | < 16 ms |
| RSS after 1M-entry scan | < 150 MiB (index cache + UI) |
| Removal throughput | ≥ 5k files/s on SSD (single worker; tune later) |
| Scan progress updates | 10 Hz |
| Redraw while scanning | 10–20 fps, no input lag |

### 2.4 Non-goals for v1

- Pixel parity with the GUI. The TUI will not reproduce native window chrome, pinch gestures, or
  animated layout transitions. It adapts those ideas to keyboard/mouse and instant redraw.
- Built-in SSH transport. Running the TUI over SSH already covers remote use; the original
  `tobi/disktree` SSH helper is out of scope.
- Self-update, website, installers, GUI assets, and app-store packaging. Distribution is a binary
  tarball plus `cargo install`/package-manager recipes.
- Windows support in v1. The architecture keeps a platform layer, but Windows is a follow-up.
- Undo/restore of deleted files. Trash is the undo; permanent deletion is explicit and final.
- Cloud/remote index storage, telemetry, daemons, or background scanning.

---

## 3. Scope

### In scope

- Linux and macOS, local filesystems.
- Parallel directory scan with allocated/apparent/file metrics, hardlink deduplication, symlink and
  mount-boundary rules, error collection, cancellation.
- SQLite temporary index with bounded directory pages and a bounded treemap preview.
- Nested treemap, directory list, details sidebar, breadcrumbs, filter, sort, hidden files, depth.
- Marking, review, move to Trash, permanent deletion, Empty Trash, progress, index refresh.
- Keyboard and mouse interaction, responsive layout, themes, no-color/ASCII modes.
- State/config persistence, CLI flags, help overlay, crash-safe terminal handling.
- Unit, integration, snapshot, property, benchmark, and PTY smoke tests.

### Out of scope (v1)

- Windows, iOS, Android, web.
- SSH/SFTP/remote scanning, network shares with special semantics.
- File preview, opening files in external apps, image/thumbnail rendering.
- Compression/archive inspection, duplicate-file detection, APFS clone deduplication.
- Scheduled scans, history snapshots, diffing two scans.
- Self-update and crash reporting services.

### Assumptions

- The user has read access to the scanned tree. Unreadable paths are reported and excluded from
  totals, matching upstream behavior.
- The terminal supports ANSI escape sequences (any modern terminal, tmux, screen, SSH session).
  Truecolor is optional; 256/16/no-color fallbacks are required.
- The system Trash is available and follows the Freedesktop Trash spec on Linux; on macOS, Finder’s
  Trash is used. If Trash is unavailable, the app reports the error and does not silently fall back
  to permanent deletion.
- The app may run as root, but it warns and keeps all confirmation safeguards.

---

## 4. Feature parity matrix

Legend: **P0** = required for v1; **P1** = important polish; **P2** = optional follow-up.

| # | Upstream behavior (huacnlee/disktree) | TUI implementation | Phase |
|---|---|---|---|
| 1 | Scans immediately on launch; remembers last directory | Launch → saved state or `$HOME`/`DISKTREE_ROOT`; scan runs in background; last successful path saved | P0 |
| 2 | Edit folder path and rescan | `p`/`Ctrl+L` opens an inline path editor with completion of `~`; `Enter` scans; `Esc` cancels | P0 |
| 3 | Refresh button / rescan | `r` or `Ctrl+R` rescans the current root; scan generation prevents stale results | P0 |
| 4 | Parent folder navigation | `Backspace`, `Alt+Left`, or `-` goes to parent; breadcrumb click too | P0 |
| 5 | Nested treemap colored by size | Squarified nested treemap, log-scale size colors, 1–3 levels, aggregate tile | P0 |
| 6 | Details classify code, Git, caches, builds, toolchains, media, etc. | Port the path/extension classification rules; show category in details and optional kind-color mode | P0 |
| 7 | Native treemap transitions | Instant redraw; optional subtle “settle” redraw is not required; no animation dependency | P0 |
| 8 | Pinch gestures, mouse drag, keyboard zoom | `+`/`-`/`0` zoom/fit; `Shift+arrows` pan; mouse wheel + Ctrl zooms; drag pans; hit-testing respects camera | P0 |
| 9 | Click to select; click selected folder again to enter | Click selects; double-click or click-again enters; `Enter` enters; `Tab` switches focus | P0 |
| 10 | Breadcrumbs; long paths collapse into a menu | Single-line breadcrumb with `…` overflow popup; clickable; `Alt+Left/Right` history | P0 |
| 11 | Space toggles removal mark | `Space` toggles mark on selection/hovered tile; `u` unmark, `U` clear all | P0 |
| 12 | Amber fill and check badges for marked items | Amber tint/hatch + `✓` badge + “MARKED” label; selected border stays visible | P0 |
| 13 | Review full paths before Trash | Review modal lists full paths, sizes, total, category; `x` excludes; `Enter` confirms Trash | P0 |
| 14 | Permanent deletion and Empty Trash require separate confirmation | Permanent: type `DELETE`; Empty Trash: type `EMPTY`; both separate from Trash flow | P0 |
| 15 | Large indexes stay in Rust; bounded directory pages and map previews | SQLite temp index; UI queries windowed pages (viewport + overscan) and a 240-node map preview | P0 |
| 16 | 80 items/page; filter searches all direct children; aggregate preserves hidden weight | Virtualized list with windowed queries; filter runs over all direct children; aggregate tile preserves remainder | P0 |
| 17 | Aggregate tiles cannot be marked | Aggregate tile flagged non-markable; attempts show a message and offer to enter the directory/filter | P0 |
| 18 | Hidden files toggle | `H` toggles dot-prefixed direct children; applies to list and map | P0 |
| 19 | Map depth 1–3 | `1`/`2`/`3` sets depth; details level can auto-expand when zoomed (optional) | P0 |
| 20 | Metrics: disk size, apparent, files | `m` cycles Disk / Apparent / Files; all views and sorting use the active metric | P0 |
| 21 | Free disk space sidebar | Fixed “DISK SPACE” panel with free/used/total and a bar; refreshed after removal | P0 |
| 22 | Scan progress, errors, partial totals | Progress card/status line; error count + first 100 messages; “totals exclude unreadable items” | P0 |
| 23 | Symlinks/other devices not followed; hardlinks counted once; APFS clones independent | Same semantics; hardlink dedupe by `(dev, ino)`; same-device traversal; no symlink traversal; document APFS clone behavior | P0 |
| 24 | Cloud-only placeholders skipped (macOS) | Detect dataless/evicted entries on macOS and skip traversal; report as error/skip | P1 |
| 25 | Full Disk Access note (macOS) | README/help note; permission errors surfaced with path and hint | P1 |
| 26 | State file paths and env overrides | `$XDG_STATE_HOME/disktree-tui/state.json` or macOS Application Support; `DISKTREE_STATE`, `DISKTREE_ROOT` | P0 |
| 27 | Check for updates / updater | Out of scope; distribution via package managers/tarball; optional `--check-update` later | P2 |
| 28 | GUI window/website/installers | Out of scope; terminal-first distribution | P2 |
| 29 | — | **TUI additions:** sort modes, history, copy path (OSC 52), themes, help overlay, responsive layout, PTY tests | P1 |
| 30 | — | **TUI additions:** command palette, export/import index, exclude rules, bookmarks, duplicate finder | P2 |

---

## 5. Product decisions (decision log)

### D1 — Rust + ratatui + crossterm

Use Rust for the scanner and UI in one process. `ratatui` gives a mature immediate-mode widget model,
`crossterm` gives cross-platform input/mouse/resize, and a single binary is easy to ship. The
reference scanner is already Rust; this keeps the performance-sensitive parts in the same language.

**Rejected:** Go/Bubble Tea (good, but less direct reuse of Rust filesystem/`statvfs` patterns),
C/ncurses (more code and less safe), a web UI (not a TUI).

### D2 — SQLite temporary index, not an in-memory tree

A full in-memory tree is simple but memory grows with every file. Upstream deliberately keeps a
temporary SQLite index and serves bounded pages. We will do the same:

- one temporary database per scan, deleted on completion/exit;
- nodes inserted by a single reducer; workers only read directories and send batches;
- subtree totals reduced bottom-up after insertion;
- the UI reads a directory window and a bounded map preview, never the whole tree.

This makes the “million files” case a disk/index-size problem rather than an OOM problem. The cost
is insert throughput; batching and `PRAGMA` tuning keep it acceptable (see architecture doc).

**Contingency:** if SQLite insert throughput is a bottleneck on small scans, add an in-memory
`Index` backend behind the same query trait and use it below a configurable node threshold. Do not
build two backends up front.

### D3 — Squarified treemap with cell-aspect correction

Upstream uses balanced binary subdivision. For a terminal, squarified layout (Bruls et al.) gives
better aspect ratios and fewer unreadable strips. Terminal cells are roughly twice as tall as they
are wide, so layout is done in “square units” (`height_units = rows × 2`) and mapped back to cells.
A balanced binary fallback handles degenerate cases.

### D4 — Fused borders, not a grid of boxes

Drawing a full border around every tile produces double lines and wastes cells. The renderer will
collect border edges into a grid, resolve each cell to the right box-drawing glyph, and draw text
after borders. This is the same idea used by terminal treemap tools such as diskbloom.

### D5 — Keyboard-first, mouse-enhanced

Every action must be reachable from the keyboard. Mouse support is additive: click, double-click,
right-click context menu, wheel, drag. `--no-mouse` and terminals without mouse remain fully usable.
Text selection in the terminal should still work (mouse capture is optional; Shift+drag remains the
terminal’s selection gesture).

### D6 — Trash by default; permanent deletion is typed

- `Space` marks; `R` reviews; `Enter` moves reviewed items to Trash.
- Permanent deletion is a separate choice inside Review and requires typing `DELETE`.
- Empty Trash is a separate flow and requires typing `EMPTY`.
- The scan root can never be marked or deleted.
- Overlapping marks (parent + child) are rejected.
- Identity (device, inode, size, mtime) is checked immediately before removal.

This is stricter than a single “confirm” button and appropriate for a keyboard-driven tool where a
stray keypress is easy.

### D7 — No animation dependency

TUI animations are usually flicker or wasted CPU. The app redraws instantly. The only motion is a
spinner/progress bar during work. This also keeps tests deterministic.

### D8 — Config TOML + state JSON

State is machine-written and small: JSON with atomic replace. Config is human-written: TOML with
comments, validated on load, CLI overrides. Unknown keys warn rather than fail.

### D9 — Linux/macOS first; Windows behind a platform layer

The scanner and deletion code use Unix metadata (`st_blocks`, `st_dev`, `st_ino`, `statvfs`,
`openat`/`unlinkat`). Linux and macOS share most of it. Windows needs different allocation/free-space
APIs and Recycle Bin behavior; keep `platform/` isolated so it can be added later.

### D10 — MIT license and attribution

The reference projects are MIT. If any scanner code is ported rather than independently
implemented, retain the copyright notice and add attribution in `NOTICE`/README. Prefer a clean-room
implementation guided by documented behavior and tests.

---

## 6. TUI concept (short)

### 6.1 Wide layout (≥ 110 columns)

```text
┌ disktree-tui ───────────────────────────────────────────────────────────────────────────────┐
│ /home/yli › projects › disktree-tui                    12.4 GB · 48,201 files   [Disk size] │
│ [disk] [apparent] [files]    hidden: off    depth: 2    filter: …                           │
├──────────────────────────────────────────────────────────────┬──────────────────────────────┤
│  ┌───────────────────────┬──────────────────────┐            │ SELECTION                    │
│  │ node_modules          │ target               │            │ disktree-tui                 │
│  │ 4.2 GB                │ 2.1 GB               │            │ /home/yli/projects/...       │
│  ├───────────────────────┼──────────────────────┤            │ 2.1 GB    17.4% of scan      │
│  │ .git                  │ src                  │            │ 4,201 files                  │
│  │ 1.1 GB                │ ┌──────────┐         │            │ modified 2026-11-30          │
│  │                       │ │ main.rs  │         │            │ kind: Code                   │
│  │                       │ └──────────┘         │            │ [Open] [Mark] [Copy path]    │
│  └───────────────────────┴──────────────────────┘            │ CONTENTS · 42 items          │
│  █ 1MB  █ 10MB  █ 100MB  █ 1GB  █ 4GB  █ 10GB+               │ ▸ node_modules      4.2 GB   │
│                                                              │ ▸ target            2.1 GB   │
│                                                              │ ▸ .git              1.1 GB   │
│                                                              │ …                            │
│                                                              │ DISK SPACE                   │
│                                                              │ 128 GB free                  │
│                                                              │ ███████░░░  412 GB used      │
├──────────────────────────────────────────────────────────────┴──────────────────────────────┤
│ READY · 2 unreadable paths    ↑↓ select  Enter open  Space mark  R review  ? help           │
└─────────────────────────────────────────────────────────────────────────────────────────────┘
```

### 6.2 Narrow layout (80×24)

- Top line: breadcrumb (collapsed) + active metric.
- Second line: `[map]`/`[list]` toggle hint, hidden/depth/filter state.
- Main: map or list (not both), full width.
- Sidebar becomes an overlay toggled by `Tab`/`i`; Review and Help are full-screen modals.
- Disk space moves to the status line (`128G free / 412G used`).
- Legend collapses to `1M · 10M · 100M · 1G · 4G · 10G+` or is hidden below 20 rows.

### 6.3 Interaction model

- **Focus** cycles between Map, List, Sidebar, and Breadcrumb with `Tab`/`Shift+Tab`.
- **Selection** is a node; moving the selection in the map is spatial, in the list linear.
- **Enter** enters the selected directory; **Backspace/Alt+Left** goes up; **Alt+Right** goes forward
  in history.
- **Space** marks; **R** reviews; **?** help; **q** quits.
- **Mouse**: click selects, double-click/click-again enters, right-click opens a context menu, wheel
  scrolls the list, Ctrl+wheel zooms the map, drag pans when zoomed.

Full keymap, wireframes, visual rules, and flows are in [`ux.md`](ux.md).

---

## 7. Architecture (short)

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ UI thread (ratatui + crossterm)                                              │
│  - poll events (50 ms tick), resize, mouse, keys                             │
│  - App::update(action) -> state + effects                                    │
│  - draw: top bar / breadcrumbs / treemap / list / sidebar / status / modals  │
└───────────────┬──────────────────────────────────────────────┬───────────────┘
                │ effects                                      │ queries
                ▼                                              ▼
┌───────────────────────────────┐                  ┌───────────────────────────┐
│ Scanner thread                │                  │ Index (SQLite temp DB)    │
│  - reducer owns writer        │  inserts         │  - nodes(parent, name, …) │
│  - N reader workers           │ ───────────────► │  - subtree totals         │
│  - progress atomics/channel   │                  │  - bounded page queries   │
│  - cancellation token         │                  │  - bounded map preview    │
└───────────────────────────────┘                  └───────────────────────────┘
                │ ScanComplete(IndexHandle)
                ▼
┌───────────────────────────────┐
│ Removal thread                │
│  - validate identities        │
│  - trash / permanent / empty  │
│  - progress channel           │
│  - index update + free space  │
└───────────────────────────────┘
```

**Main components**

| Component | Responsibility |
|---|---|
| `cli` | Parse path, metric, depth, hidden, threads, theme, state/config paths, `--no-color`, `--ascii`, `--no-mouse`. |
| `app` | State machine: screen, focus, selection, marks, history, modals, message, effects. |
| `event` | Crossterm key/mouse/resize/paste mapping; tick; worker event drain. |
| `scan` | Parallel walker, metadata normalization, hardlink dedupe, errors, progress, cancellation. |
| `index` | SQLite schema, insert, reduce, lookup, listing, preview, delete subtree, free space. |
| `model` | `Node`, `Metric`, `Sort`, `View`, `Tile`, `Mark`, formatting. |
| `treemap` | Squarified layout, aspect correction, aggregation, camera, hit testing, spatial navigation. |
| `ui` | Layout, theme, treemap widget, list, sidebar, breadcrumbs, status, modals, help, input. |
| `remove` | Validation, Trash, safe permanent deletion, Empty Trash, progress, index update. |
| `state`/`config` | Atomic JSON state, TOML config, env overrides, XDG/macOS paths. |
| `platform` | Linux/macOS metadata, `statvfs`, Trash/empty behavior, cloud-only detection. |

Full data model, schema, scanner algorithm, treemap algorithm, and removal safety design are in
[`architecture.md`](architecture.md).

---

## 8. Implementation phases

Effort is relative (S/M/L) for one experienced Rust developer. The ordering is dependency-driven;
do not start the full UI before the scanner/index contract is stable.

### Phase 0 — Spikes and skeleton (S, 2–3 days)

**Goal:** prove the two riskiest pieces and set up a clean project.

- Create the Cargo project, CI (`fmt`, `clippy -D warnings`, `test`, `build --release`), MSRV 1.89,
  `rust-toolchain.toml`, license, README skeleton.
- **Spike A (treemap):** render a static nested treemap from fake data at 80×24 and 120×40; validate
  squarified layout, aspect correction, fused borders, text clipping, selected/marked/aggregate
  styles. Compare with binary subdivision; pick squarified.
- **Spike B (scanner/index):** scan a synthetic 100k-file fixture with 4 workers into a temp SQLite
  index; measure insert throughput, reduce time, page query time, RSS; confirm the schema.
- Terminal lifecycle: raw mode, alternate screen, mouse capture, panic/signal restore, resize.
- App reducer skeleton with a help overlay and a “no scan yet” screen.

**Exit:** both spikes have numbers and a decision; terminal restores cleanly on panic.

### Phase 1 — Scanner and index (M, 3–5 days)

**Goal:** a correct, cancellable scan that produces a queryable index.

- Metadata abstraction: allocated (`st_blocks × 512`), apparent, files, mtime, dev/ino/nlink,
  directory/symlink/file flags.
- Parallel walker: DFS queue, N readers, single reducer, bounded batches, same-device rule,
  no symlink traversal, hardlink dedupe, cloud-only skip (macOS), error collection.
- SQLite schema, prepared inserts, batched transactions, `PRAGMA` tuning, bottom-up reduce.
- Root validation, path normalization (`~`, relative paths, `.`/`..`), `statvfs` free/total.
- Progress: counters, current path, monotonic percent estimate, elapsed; cancellation.
- CLI `--scan-only` debug mode (optional) to print totals/errors without UI.
- Tests: hardlinks, symlinks, hidden, unreadable, sparse files, empty dirs, cancellation, root
  symlink rejection, non-UTF-8 skip, same-device behavior.
- Benchmark: 100k/1M synthetic files; record RSS and timings.

**Exit:** scan of a real home directory completes, totals match `du -s` within expected
allocated/apparent differences, and the index answers listing/preview queries.

### Phase 2 — Explorer shell and directory list (M, 3–4 days)

**Goal:** browse the scan without the treemap yet.

- App state: snapshot, current node, selection, focus, history, marks (empty), message.
- Layout: top bar, breadcrumbs, list, sidebar, status bar; responsive breakpoints.
- List: windowed query, size bars, directories first? (sort by metric), selection, scroll, Home/End,
  PgUp/PgDn, filter input, hidden toggle, depth, metric, sort.
- Sidebar: Contents page, Details page, Disk Space panel.
- Breadcrumbs: collapse, click, keyboard navigation.
- State load/save; first-launch fallback; path editor.
- Tests: UI snapshots at 80×24/120×40/200×60; navigation/filter/sort state tests.

**Exit:** a user can scan, browse, filter, switch metrics, and see details entirely from the list.

### Phase 3 — Treemap (L, 4–6 days)

**Goal:** the signature view.

- Squarified layout with aspect correction, min tile sizes, depth 1–3, aggregate remainder.
- Fused border grid; fills; labels; sizes; selected/marked/aggregate styles; contrast-aware text.
- Map preview query: top children + recursive children within a 240-node budget.
- Hit testing, click/double-click, hover (if mouse), spatial navigation, selection sync with list.
- Zoom/pan/fit: camera transform, clipping, keyboard and mouse; reset on directory/metric change.
- Legend; color modes (size default, kind optional); truecolor/256/16/no-color/ASCII.
- Performance: cache layout, invalidate on resize/metric/depth/hidden/filter; no per-frame queries.
- Tests: layout invariants (area, overlap, bounds, determinism), snapshots, hit-test property tests.

**Exit:** at 80×24 and 120×40 the map is readable, selection works, and the list remains the fallback
for tiny tiles.

### Phase 4 — Marking and removal (M, 3–5 days)

**Goal:** safe cleanup end to end.

- Marks: toggle, parent/child conflict rules, root/aggregate rejection, status count/size, clear all.
- Review modal: full paths, sizes, total, exclude, Trash confirmation.
- Trash: per-item `trash::delete`, progress, partial failure reporting, index subtree removal,
  ancestor total recompute, free-space refresh.
- Permanent deletion: safe fd-relative recursive delete with identity checks, no symlink following,
  no cross-device; typed `DELETE` confirmation; progress.
- Empty Trash: Linux `trash::os_limited::list` + `purge_all`; macOS Finder/osascript; typed `EMPTY`.
- Stale-index handling: if the filesystem changed, refuse and prompt rescan; partial removal updates
  what succeeded and reports the rest.
- Tests: fixtures for Trash and permanent; identity-change refusal; overlapping marks; root refusal;
  symlink swap; mount-boundary simulation; index totals after removal.

**Exit:** a complete mark → review → Trash → map refresh flow works on a disposable fixture, and
permanent deletion refuses unsafe cases.

### Phase 5 — Polish and “modern TUI” pass (M, 3–4 days)

- Mouse: context menu, wheel, drag, breadcrumb clicks, modal buttons.
- Themes: `disktree` dark, `ansi`, `light`, `mono`; config overrides; `NO_COLOR`; ASCII.
- Help overlay, key hints, toasts, empty states, error cards, scan cancellation UX.
- Copy path (OSC 52), terminal title, optional clipboard fallback.
- Responsive refinements: sidebar overlay, legend collapse, tiny-terminal message.
- State/config polish; CLI completions; man page.
- Performance tuning: query plans, cache sizes, redraw throttling; memory regression test.

**Exit:** the app feels deliberate at common terminal sizes, and all P0/P1 parity items are done.

### Phase 6 — Hardening and release (S–M, 2–3 days)

- Property/fuzz tests for layout and path handling; PTY end-to-end tests.
- Benchmarks recorded in README; performance regression gate in CI (optional).
- Docs: README, keymap, safety model, platform notes, limitations.
- Packaging: release tarball, `cargo install` instructions, shell completions, checksums.
- CI matrix Linux + macOS; clippy/fmt/test; release build.
- Manual QA checklist on real home directories, `/`, external drives, read-only dirs, SSH/tmux.

**Exit:** tagged `v0.1.0`, reproducible release build, known limitations documented.

### Suggested schedule

| Week | Focus |
|---|---|
| 1 | Phase 0 spikes, project skeleton, terminal lifecycle |
| 2 | Phase 1 scanner/index + tests/benchmarks |
| 3 | Phase 2 explorer shell/list/sidebar/state |
| 4–5 | Phase 3 treemap, rendering, navigation |
| 6 | Phase 4 marking/removal/safety |
| 7 | Phase 5 polish, themes, mouse, docs |
| 8 | Phase 6 hardening, packaging, release |

This is a realistic single-developer estimate; the treemap and safe deletion are the most likely to
expand.

---

## 9. Testing and quality gates

### 9.1 Test pyramid

| Layer | What | Tools |
|---|---|---|
| Unit | Formatting, path normalization, classification, metric/sort logic, breadcrumb collapse | `cargo test` |
| Scanner | Hardlinks, symlinks, devices, hidden, errors, cancellation, sparse files, root rules | `tempfile`, fixture builders |
| Index | Insert/reduce/lookup/listing/filter/pagination/aggregate; totals invariants | `rusqlite`, property tests |
| Treemap | Area conservation, no overlap, bounds, min sizes, determinism, hit testing, spatial nav | `proptest` |
| Removal | Validation, Trash in isolated XDG dirs, permanent safe delete, symlink swap, identity change | `tempfile`, serial tests |
| UI | Layout snapshots, key sequences, modal flows, no-color/ASCII, resize | `ratatui::backend::TestBackend`, `insta` |
| End-to-end | Launch binary in a PTY, scan fixture, navigate, quit, terminal restored | `portable-pty`, `vt100` |
| Benchmarks | Scan 100k/1M, layout 240 tiles, query latency, memory | `criterion`, allocator stats |

### 9.2 CI gates

- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test` on Linux and macOS
- `cargo build --release`
- MSRV check (`cargo +1.89 check`)
- `cargo deny` (licenses/advisories) — optional but recommended
- Snapshot tests fail on unreviewed UI changes

### 9.3 Manual QA checklist

- Scan `$HOME`, `/usr`, a large external drive, an empty directory, a read-only directory.
- Cancel a scan midway; verify previous view remains and no temp DB leaks.
- Resize from 200×60 to 80×24 and back; verify no panic and readable layout.
- Mark parent and child; verify conflict message; mark aggregate; verify rejection.
- Review → exclude → Trash; verify full paths and progress; verify free space updates.
- Permanent deletion on a disposable fixture; verify typed confirmation and refusal on changed file.
- Empty Trash on a disposable XDG trash; verify separate confirmation.
- `NO_COLOR`, `--ascii`, 256-color terminal, tmux, SSH session.
- Kill with `SIGTERM`/`SIGINT`; verify terminal restored; check crash log.

---

## 10. Risks and mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| SQLite inserts slow down scans | Poor first impression | Prepared statements, batched transactions, `synchronous=OFF`, benchmark early; fallback in-memory index behind a trait if needed |
| Terminal treemap unreadable at small sizes | Core value lost | Min tile sizes, aggregate tiles, list fallback, depth control, half-block mode as follow-up |
| Color/contrast varies by terminal | Unreadable UI | Truecolor detection, 256/16 fallback, luminance-based text, `NO_COLOR`, ASCII mode, themes |
| Deletion TOCTOU / symlink races | Data loss | Identity checks immediately before action, fd-relative `openat`/`unlinkat`, no symlink following, no cross-device, typed confirmation |
| Trash behavior differs by platform/desktop | Removal fails | Use `trash` crate; test isolated XDG trash; macOS Finder fallback; clear error, never silent permanent fallback |
| Huge directories (millions of direct children) | UI stalls | Windowed queries, indexes, debounce filter, aggregate tile, background query with spinner |
| Non-UTF-8 paths | Skipped entries / confusing totals | Match upstream: skip and report; document; optional BLOB storage later |
| macOS metadata differences (clones, cloud-only, Full Disk Access) | Wrong totals / skipped data | Document semantics; detect evicted files; platform tests; permission hints |
| Scope creep (SSH, images, updater, Windows) | Missed release | Explicit non-goals; P2 backlog; keep platform layer clean |
| Terminal left broken on panic | User frustration | Panic hook + signal handlers; PTY test; restore cursor/mouse/alternate screen |
| Mouse capture blocks text selection | Annoyance | Enable mouse by default; provide `--no-mouse`; document Shift+drag for terminal selection |

---

## 11. Open questions

1. **Index backend:** confirm SQLite as the default. Recommendation: yes; benchmark in Phase 0 and
   keep the in-memory fallback as a contingency, not a second implementation.
2. **Platform scope:** Linux + macOS for v1. Is Windows required soon? If yes, add a platform spike
   before Phase 1.
3. **Binary/package name:** `disktree-tui` (crate and binary) with optional `dt` alias. Confirm.
4. **Permanent deletion availability:** keep it, but behind Review + typed `DELETE`. Confirm that
   this is acceptable for the target users.
5. **Self-update:** out of scope. Confirm package-manager distribution is acceptable.
6. **Default mouse capture:** enable by default (modern TUI expectation) with `--no-mouse`; confirm.
7. **Config/keybinding customization:** v1 exposes theme/scan settings, not arbitrary key remaps.
   Confirm this is enough.
8. **Minimum terminal size:** 60×20 with a “terminal too small” message below that. Confirm.
9. **Naming of the “Files” metric:** upstream uses “Files”; keep it, with a tooltip “weight the map by
   file count.”
10. **Should marks persist across restarts?** Recommendation: no. Marks are a safety-sensitive,
    short-lived selection; confirm on quit if marks exist.

---

## 12. References

### Upstream and inspiration

- huacnlee/disktree — <https://github.com/huacnlee/disktree> (MIT; commit `aa89f6b`, 2026-11-25)
  - `src/App.tsx`, `src/disk.ts`, `src/ui.tsx` — UI, treemap, categories, layout.
  - `ext/disktree-native/src/scanner.rs` — walker, progress, removal, Trash.
  - `ext/disktree-native/src/scanner/index.rs` — SQLite index, pages, reduce.
  - `ext/disktree-native/src/scanner/remove.rs` — safe permanent deletion.
  - `docs/USAGE.md` — behavior and controls.
- tobi/disktree — <https://github.com/tobi/disktree> (MIT; GPUI original, broader scope)
- Original README performance notes and index-memory regression test.

### Prior art and UX references

- diskonaut — <https://github.com/imsnif/diskonaut> — Rust terminal treemap, live scan.
- diskbloom — <https://github.com/Zingzy/diskbloom> — squarified treemap, cell-aspect correction,
  fused borders, spatial navigation, Trash safety.
- darya — <https://github.com/mrkatebzadeh/darya> — Rust ratatui disk explorer, config, filters.
- dua-cli — <https://github.com/Byron/dua-cli> — multi-stage deletion, progress, list UX.
- ncdu — <https://dev.yorhel.nl/ncdu> — classic TUI, scan/delete workflow.
- gdu — <https://github.com/dundee/gdu> — parallel scanning, TUI patterns.
- lintree — <https://github.com/PatchMon/lintree> — terminal treemap, file-type colors, sidebar.
- dusk — <https://github.com/lostf1sh/dusk> — tree/treemap/bar views, fuzzy search, filters.
- Squarified treemaps — Bruls, Huizing, van Wijk, “Squarified Treemaps” (2000).

### Crates and terminal references

- ratatui 0.30.2 — <https://ratatui.rs/> (modular crates, `ratatui-crossterm` 0.1.2)
- crossterm 0.29 — <https://docs.rs/crossterm/>
- rusqlite 0.43 — <https://docs.rs/rusqlite/>
- trash 5.4 — <https://docs.rs/trash/>
- clap 4.6 — <https://docs.rs/clap/>
- unicode-width 0.2 — <https://docs.rs/unicode-width/>
- Freedesktop Trash specification — <https://specifications.freedesktop.org/trash-spec/latest/>

Detailed research notes: [`research.md`](research.md)  
Phased execution breakdown: [`phases.md`](phases.md)  
UX specification: [`ux.md`](ux.md)  
Architecture and algorithms: [`architecture.md`](architecture.md)

---

## 13. Next step

Review and confirm the decisions in §11, then start **Phase 0** with the two spikes:

1. static treemap rendering at 80×24/120×40 with fused borders and aspect correction;
2. 100k-file scan into a temp SQLite index with measured insert/query/RSS numbers.

No application code should be written before those spikes produce numbers and a go/no-go decision.
