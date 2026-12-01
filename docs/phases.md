# Phased implementation plan — disktree-tui

**Status:** execution plan  
**Date:** 2026-12-01  
**Related:** [`PLAN.md`](PLAN.md), [`architecture.md`](architecture.md), [`ux.md`](ux.md),
[`research.md`](research.md)

This document is the working breakdown of the phases in `PLAN.md` §8. It defines what “done” means
for each phase, the order of work, the tests that must exist before moving on, and the risks that
should be retired early. It is intentionally more granular than the top-level plan; if the two
disagree, this document wins for sequencing and `PLAN.md` wins for product scope.

---

## 1. How to use this plan

- Work phases in order. Do not start the full UI before the scanner/index contract is stable.
- A phase is done only when its **exit criteria** are met, not when the code “mostly works.”
- Every phase ends with a short written note in the PR/commit message: what was built, what was
  measured, what was deferred, and which risks remain.
- Keep a running “decisions” log; when a spike changes a decision, update `PLAN.md` and
  `architecture.md` in the same change.
- No phase may add a new dependency without a one-line justification in the phase note.

### Effort legend

| Size | Meaning |
|---|---|
| S | 1–3 days |
| M | 3–5 days |
| L | 5–7 days |

Estimates are for one experienced Rust developer and assume no major platform surprises.

---

## 2. Phase map

```text
Phase 0  Foundation + spikes            S   2–3 days
   │
   ├──► Phase 1  Scanner + index        M   3–5 days
   │        │
   │        └──► Phase 2  Explorer shell + list   M   3–4 days
   │                 │
   │                 └──► Phase 3  Treemap        L   4–6 days
   │                          │
   │                          └──► Phase 4  Marks + removal   M   3–5 days
   │                                   │
   │                                   └──► Phase 5  Polish    M   3–4 days
   │                                            │
   │                                            └──► Phase 6  Hardening + release   S–M   2–3 days
```

Phases 1 and 2 can overlap slightly once the `Index` trait is stable: the shell can be built against
a fake index while the real scanner is finished. Do not overlap Phase 3 with Phase 1.

---

## 3. Phase 0 — Foundation and spikes

**Goal:** retire the two highest technical risks and establish a project that builds, tests, and
restores the terminal correctly.

**Duration:** S (2–3 days)

### Work

| ID | Task | Output |
|---|---|---|
| P0-1 | Create the Cargo project, `rust-toolchain.toml` (1.89), `Cargo.toml`, `src/main.rs`, `src/lib.rs` | Builds with `cargo check` |
| P0-2 | Add CI: `fmt --check`, `clippy -D warnings`, `test`, `build --release`, MSRV job | CI green on an empty project |
| P0-3 | Add `LICENSE` (MIT), `NOTICE` (upstream attribution), README skeleton | License files present |
| P0-4 | Terminal lifecycle: raw mode, alternate screen, mouse capture, panic hook, `SIGTERM` flag, resize handling | Quit/panic/signal restores the terminal |
| P0-5 | **Spike A — treemap:** render a static nested map from fake data at 80×24 and 120×40; squarified layout, cell-aspect correction, fused borders, labels, selected/marked/aggregate styles | Screenshots + a short comparison with binary subdivision |
| P0-6 | **Spike B — scanner/index:** scan a synthetic 100k-file fixture with 4 readers into a temp SQLite index; measure insert throughput, reduce time, page query, preview query, RSS | Numbers + schema confirmation |
| P0-7 | App reducer skeleton: `Action`, `Effect`, `App::update`, help overlay, “no scan yet” screen | A binary that opens, shows help, and quits cleanly |

### Exit criteria

- [ ] `cargo test` and `cargo clippy -- -D warnings` pass on a clean checkout.
- [ ] The terminal is restored after normal quit, `Ctrl+C`, panic, and `SIGTERM` (verified manually
      and with a minimal PTY test).
- [ ] Spike A produces a readable map at 80×24; the chosen layout algorithm is recorded with a
      rationale.
- [ ] Spike B produces numbers for 100k entries: scan time, insert rows/s, reduce time, page query
      p50/p95, RSS; the SQLite schema is either confirmed or revised.
- [ ] A go/no-go decision is written for: SQLite default, squarified layout, and the 240-node preview
      budget.

### Risks retired

- Terminal corruption on crash.
- Treemap unreadability at small sizes.
- SQLite insert throughput being unacceptable.

### Deferred

- Real filesystem semantics (Phase 1).
- Mouse interactions (Phase 5; only capture setup in Phase 0).

---

## 4. Phase 1 — Scanner and index

**Goal:** a correct, cancellable scan that produces a queryable index with bounded memory.

**Duration:** M (3–5 days)

**Depends on:** Phase 0 (schema decision, terminal lifecycle).

### Work

| ID | Task | Output |
|---|---|---|
| P1-1 | `model.rs`: `Node`, `Metric`, `Sort`, `Category`, `NodeKind`, totals, formatting | Domain types with unit tests |
| P1-2 | `platform/`: `statvfs`, `lstat` normalization, allocated/apparent/files, device/inode/mtime | Unix metadata layer |
| P1-3 | `scan/walker.rs`: root validation, FIFO queue, N readers, single reducer, bounded batches | Scan of a real tree |
| P1-4 | Semantics: same-device traversal, no symlink following, hardlink dedupe, hidden entries, unreadable errors, non-UTF-8 skip | Scanner tests |
| P1-5 | `index/schema.rs`: DDL, PRAGMAs, prepared inserts, explicit ids, batched transactions | Index created in a temp dir |
| P1-6 | `index/reduce.rs`: reverse-id bottom-up reduction, ancestor totals, `shrink_memory` | Correct subtree totals |
| P1-7 | `index/query.rs`: page, count, filter, path reconstruction, preview, disk space | Query API + tests |
| P1-8 | `scan/progress.rs`: counters, current path, monotonic percent, elapsed, phase, cancellation | Progress visible in a debug UI |
| P1-9 | CLI `--scan-only` (optional debug): print totals/errors and exit | Scriptable scan |
| P1-10 | Tests: hardlinks, symlinks, sparse files, empty dirs, unreadable dirs, non-UTF-8, cancellation, root symlink rejection, cross-device | `tests/scan_fixtures.rs` |
| P1-11 | Benchmarks: 100k and 1M synthetic entries; record RSS and timings | `benches/scan.rs` + numbers in README |

### Exit criteria

- [ ] A scan of a real home directory completes and totals match `du -s` within the documented
      allocated/apparent differences.
- [ ] Hard-linked bytes are counted once; file counts count each link.
- [ ] Symlinks are not followed and contribute 0 bytes/0 files.
- [ ] Another filesystem is not descended; the skip is reported.
- [ ] Unreadable paths are counted and sampled (first 100), and totals are marked partial.
- [ ] Cancelling a scan leaves the previous index usable and removes the temp DB.
- [ ] `children_page`, `child_count`, `path`, `preview`, and `disk_space` are covered by tests and
      return bounded results.
- [ ] 1M-entry scan stays under the RSS target or the target is revised with evidence.

### Risks retired

- Wrong totals (hardlinks, symlinks, devices, sparse files).
- Unbounded memory on large trees.
- Cancellation leaving a corrupt index.

### Deferred

- macOS cloud-only detection (P1; add if testing shows evicted iCloud files).
- Parallel permanent deletion (Phase 4).
- Category computation for directories (can be lazy; see architecture §13).

---

## 5. Phase 2 — Explorer shell and directory list

**Goal:** browse a completed scan entirely from the list, without the treemap.

**Duration:** M (3–4 days)

**Depends on:** Phase 1 (`Index` trait and real index).

### Work

| ID | Task | Output |
|---|---|---|
| P2-1 | `app/`: state, focus, selection, history, marks (empty), message, effects | Reducer skeleton wired to workers |
| P2-2 | `ui/mod.rs`: regions and responsive breakpoints (wide/medium/narrow/minimal) | Layout at 80×24, 120×40, 200×60 |
| P2-3 | `ui/topbar.rs` + `ui/breadcrumb.rs`: path, totals, metric, hidden/depth/filter, breadcrumb collapse | Header and breadcrumbs |
| P2-4 | `ui/list.rs`: windowed query, size bars, selection, scroll, Home/End, PgUp/PgDn, filter highlight | Scrollable list |
| P2-5 | Filter: `/` input, debounce, search all direct children, empty state, clear | Filter works beyond the window |
| P2-6 | Sort and metric: `m`, `s`, `S`; re-query; keep selection when possible | Sorting and metric switching |
| P2-7 | `ui/sidebar.rs`: Contents page, Details page, Disk Space panel | Sidebar pages |
| P2-8 | `ui/status.rs`: mode, hints, message/toast, error chip | Status bar |
| P2-9 | `state.rs` + `config.rs`: atomic JSON, TOML, XDG/macOS paths, env overrides | State survives restart |
| P2-10 | Path editor (`p`/`Ctrl+L`): expand `~`, validate, rescan; error stays in the input | Path change flow |
| P2-11 | Empty/loading/error states; scan progress card | No blank or broken screens |
| P2-12 | Snapshot tests for list, sidebar, breadcrumbs, states at three sizes | `tests/ui_snapshots.rs` |

### Exit criteria

- [ ] Launch scans the saved path, or `$HOME`/`DISKTREE_ROOT` if none, and shows progress.
- [ ] A user can browse, enter, go up, filter, sort, switch metric, and read details without the map.
- [ ] The list is virtualized and never queries more than the viewport + overscan.
- [ ] Filter searches all direct children, not just the visible window.
- [ ] Long paths collapse in breadcrumbs without breaking layout; full path is visible in Details.
- [ ] State (path, metric, hidden, depth, sort, theme) persists across restarts.
- [ ] 80×24 and 200×60 snapshots are stable and reviewed.
- [ ] Resizing does not panic and clamps selection/scroll.

### Risks retired

- Layout breakage at small sizes.
- Query latency in huge directories (measured, bounded).
- State corruption on quit/crash.

### Deferred

- Mouse interactions (Phase 5).
- Treemap (Phase 3).
- Review/removal (Phase 4).

---

## 6. Phase 3 — Treemap

**Goal:** the signature view: a readable nested treemap with selection, navigation, zoom, and
aggregation.

**Duration:** L (4–6 days)

**Depends on:** Phase 2 (app state, list selection sync, responsive layout).

### Work

| ID | Task | Output |
|---|---|---|
| P3-1 | `treemap/squarify.rs`: squarified layout, square units, stable sort, zero-weight handling | Layout function + property tests |
| P3-2 | Fractional-to-cell conversion: cumulative rounding, min tile size, aggregate merge | No gaps/overlaps |
| P3-3 | `treemap/render.rs`: fills, fused border grid, glyph resolution, labels, contrast-aware text | Renderable map |
| P3-4 | `index/preview`: top children + recursive children within 240 nodes + aggregate remainder | Bounded preview |
| P3-5 | Depth 1–3: `1`/`2`/`3`; nested recursion; stop at small rects | Depth control |
| P3-6 | Selection sync: map ↔ list ↔ sidebar; Enter enters; Backspace parent; spatial arrows/hjkl | Navigation |
| P3-7 | `treemap/hit.rs`: hit testing, click/double-click, spatial scoring, no-wrap behavior | Mouse/keyboard selection |
| P3-8 | `treemap/camera.rs`: zoom/pan/fit, clamping, culling; `+`/`-`/`0`, Shift+arrows | Zoom and pan |
| P3-9 | Styles: selected, marked, aggregate, hover; size legend; kind color mode (`c`) | Visual states |
| P3-10 | Capability handling: truecolor/256/16/no-color/ASCII; luminance text | Readable in all modes |
| P3-11 | Cache layout by `(area, generation, dir, metric, depth, hidden, filter, sort)`; no queries in draw | Smooth redraw |
| P3-12 | Tests: area conservation, no overlap, bounds, determinism, min size, hit testing, spatial nav | `tests/treemap_invariants.rs` |
| P3-13 | Snapshots at 80×24, 120×40, 200×60; selected/marked/aggregate/no-color/ASCII | Reviewed snapshots |

### Exit criteria

- [ ] At 80×24 and 120×40 the map is readable; tiny tiles are aggregated or reachable via the list.
- [ ] Every tile is inside the map area; tiles do not overlap; area is conserved within rounding
      slack.
- [ ] Shared borders are fused (no double lines); text never overwrites borders.
- [ ] Selection works with keyboard and mouse; spatial movement is predictable.
- [ ] Zoom/pan/fit work and reset on directory/metric/depth change.
- [ ] Marked and aggregate states are distinguishable without color.
- [ ] Layout for 240 tiles is < 5 ms; redraw at 120×40 is < 16 ms on the dev machine.
- [ ] No SQLite query occurs during `draw`.

### Risks retired

- Treemap unreadable or visually noisy.
- Border/text clipping bugs.
- Per-frame query stalls.

### Deferred

- Half-block (2× vertical resolution) rendering — P2.
- Animated transitions — explicitly not planned.

---

## 7. Phase 4 — Marking and removal

**Goal:** safe cleanup end to end: mark → review → Trash, with permanent deletion and Empty Trash as
separate, typed flows.

**Duration:** M (3–5 days)

**Depends on:** Phase 3 (selection and map/list sync) and Phase 1 (identity data).

### Work

| ID | Task | Output |
|---|---|---|
| P4-1 | `app/marks.rs`: toggle, root/aggregate rejection, parent/child rules, clear all, counts/sizes | Mark model + tests |
| P4-2 | Mark visuals: amber tint, `✓`, “MARKED”, selected+marked combination | Map/list states |
| P4-3 | `ui/modal.rs` Review: full paths, sizes, total, file count, exclude, confirm | Review screen |
| P4-4 | `remove/validate.rs`: dev/inode/size/mtime/kind + ancestor checks; overlap/outside-root/root rejection | Validation tests |
| P4-5 | `remove/trash.rs`: per-item `trash::delete`, partial failure reporting, index update, free-space refresh | Trash flow |
| P4-6 | `remove/permanent.rs`: `openat`/`O_NOFOLLOW`/`unlinkat`, full readdir before unlink, no cross-device, typed `DELETE` | Safe permanent delete |
| P4-7 | Empty Trash: Linux `os_limited::list` + `purge_all`; macOS Finder/osascript; typed `EMPTY` | Empty Trash flow |
| P4-8 | Post-removal: remove subtree, recompute ancestors, navigate if current/selected was removed | Consistent view |
| P4-9 | Stale index: refuse on identity change, recommend rescan, never partial-delete on validation failure | Safety behavior |
| P4-10 | Tests: trash in isolated XDG dirs, permanent on fixtures, symlink swap, identity change, overlapping marks, root refusal, mount boundary | `tests/removal_safety.rs` |
| P4-11 | Snapshots: Review, permanent confirm, Empty Trash confirm, partial failure | Reviewed snapshots |

### Exit criteria

- [ ] `Space` marks/unmarks; parent/child conflicts are handled exactly as specified in `ux.md`
      §7.4; aggregate and root cannot be marked.
- [ ] Review shows every full path (wrapped, not truncated), total size, and file count.
- [ ] Trash is the default; one `Enter` from Review moves items to Trash.
- [ ] Permanent deletion requires typing `DELETE`; Empty Trash requires typing `EMPTY`.
- [ ] Validation refuses changed files, symlinks, outside-root paths, overlapping marks, and
      cross-device permanent deletion.
- [ ] Permanent deletion never follows symlinks and never shells out to `rm -rf`.
- [ ] Partial failures are reported per item; successful items update the index and free space.
- [ ] A full mark → review → Trash → map refresh flow works on a disposable fixture.

### Risks retired

- Accidental deletion from a stray keypress.
- TOCTOU/symlink race data loss.
- Index and filesystem diverging after removal.

### Deferred

- Parallel permanent deletion on SSD (measure first; P2).
- Undo/restore from Trash (out of scope; Trash is the undo).

---

## 8. Phase 5 — Polish and “modern TUI” pass

**Goal:** the app feels deliberate at common terminal sizes and in ordinary terminals, including
over SSH, tmux, no-color, and ASCII.

**Duration:** M (3–4 days)

**Depends on:** Phases 2–4.

### Work

| ID | Task | Output |
|---|---|---|
| P5-1 | Mouse: context menu, wheel, Ctrl+wheel zoom, drag pan, breadcrumb clicks, modal buttons | Complete mouse map |
| P5-2 | Themes: `disktree`, `ansi`, `light`, `mono`; config overrides; `NO_COLOR`; `--ascii`; `--high-contrast` | Theme system |
| P5-3 | Help overlay: complete, scrollable, grouped; `?`/`F1`; note on symlinks/mounts | Help screen |
| P5-4 | Toasts/messages: non-blocking, last message persists, errors actionable | Message system |
| P5-5 | Copy path via OSC 52; terminal title; graceful fallback message | Clipboard path |
| P5-6 | Responsive refinements: sidebar overlay, legend collapse, too-small message, narrow defaults | Layout polish |
| P5-7 | CLI completions (`clap_complete`), man page, `--version` | Distribution polish |
| P5-8 | Performance: query plans, cache invalidation, redraw throttling, memory regression check | Numbers in README |
| P5-9 | Accessibility: no color-only meaning; labels; key hints; high contrast | Audit checklist |
| P5-10 | Manual QA matrix: SSH, tmux, 256-color, no-color, ASCII, light theme | QA notes |

### Exit criteria

- [ ] Every action is reachable by keyboard; mouse mirrors it; `--no-mouse` leaves the app fully
      usable.
- [ ] `NO_COLOR`, `--ascii`, 256-color, and truecolor all render a readable UI.
- [ ] Help is complete and matches the actual keymap.
- [ ] No color-only state: marked, aggregate, selected, directory/file are also encoded by glyph or
      text.
- [ ] The app works in tmux and over SSH; OSC 52 either works or shows a clear fallback.
- [ ] All P0/P1 parity items from `PLAN.md` §4 are done or explicitly deferred with a note.
- [ ] Manual QA matrix is complete and recorded.

### Risks retired

- Terminal/theme variability.
- Mouse capture usability complaints.
- Missing key discoverability.

---

## 9. Phase 6 — Hardening and release

**Goal:** a tagged, reproducible `v0.1.0` with documented limitations and a test suite that catches
regressions.

**Duration:** S–M (2–3 days)

**Depends on:** Phase 5.

### Work

| ID | Task | Output |
|---|---|---|
| P6-1 | Property/fuzz tests: treemap invariants, path normalization, mark conflicts | Expanded test suite |
| P6-2 | PTY end-to-end: launch, scan fixture, navigate, filter, quit, terminal restored | `tests/pty_smoke.rs` |
| P6-3 | Benchmarks recorded; optional CI regression gate | README numbers |
| P6-4 | Docs: README, keymap, safety model, platform notes, limitations, `docs/` links | User documentation |
| P6-5 | Packaging: release tarball, `cargo install`, shell completions, checksums | Release artifacts |
| P6-6 | CI matrix: Linux + macOS, fmt/clippy/test/release, MSRV 1.89 | Green CI |
| P6-7 | Manual QA: real home dirs, `/`, external drive, read-only dir, empty dir, cancel mid-scan | QA checklist |
| P6-8 | Tag `v0.1.0`; write release notes with known limitations | Release |

### Exit criteria

- [ ] `cargo fmt --check`, `clippy -D warnings`, `test`, and `build --release` pass on Linux and
      macOS.
- [ ] PTY smoke test passes in CI.
- [ ] No known data-loss bug; all removal safety tests pass.
- [ ] README documents install, usage, keymap, safety model, platform caveats, and non-goals.
- [ ] Release artifacts are reproducible and checksummed.
- [ ] `v0.1.0` is tagged.

---

## 10. Cross-phase workstreams

These are not separate phases; they run alongside the phases above.

### 10.1 Testing

| Level | Starts | Must be green by |
|---|---|---|
| Unit (formatting, paths, categories) | Phase 0 | Every phase |
| Scanner fixtures | Phase 1 | Phase 1 exit |
| Index queries/reduction | Phase 1 | Phase 1 exit |
| Treemap property tests | Phase 3 | Phase 3 exit |
| Removal safety | Phase 4 | Phase 4 exit |
| UI snapshots | Phase 2 | Every phase after |
| PTY smoke | Phase 0 (minimal) | Phase 6 |
| Benchmarks | Phase 1 | Phase 6 |

### 10.2 Performance

- Record numbers at the end of Phases 1, 3, and 5.
- Targets: startup < 100 ms; 100k files < 1 s; 1M files < 10 s (warm SSD); interaction < 50 ms;
  layout 240 tiles < 5 ms; RSS after 1M < 150 MiB.
- If a target is missed, either fix it or revise the target with a written explanation; do not
  silently ignore it.

### 10.3 Safety

- No removal code lands without validation tests.
- No new deletion path may bypass `remove/validate.rs`.
- Every phase that touches removal re-runs the safety suite.
- The root can never be marked or deleted; overlapping marks are rejected or resolved explicitly.

### 10.4 Documentation

- Update `PLAN.md`, `architecture.md`, and `ux.md` when a decision changes.
- Keep the README’s keymap and the in-app help in sync.
- Record deferred items in a “Known limitations / P2” section, not in comments only.

---

## 11. Milestones

| Milestone | Phases complete | Demonstrable result |
|---|---|---|
| M0 — Spikes done | 0 | Terminal-safe binary; treemap and index numbers |
| M1 — Scan works | 1 | `--scan-only` prints correct totals; index queries pass |
| M2 — Browse works | 2 | Scan and browse a real tree from the list |
| M3 — Map works | 3 | Readable nested treemap with selection and zoom |
| M4 — Cleanup works | 4 | Mark → review → Trash on a disposable fixture |
| M5 — Polished | 5 | Mouse, themes, help, no-color/ASCII, SSH/tmux QA |
| M6 — Released | 6 | `v0.1.0` tagged with docs and artifacts |

---

## 12. Risk register by phase

| Risk | Phase | Mitigation | Trigger to act |
|---|---|---|---|
| SQLite inserts too slow | 0, 1 | Batch, prepared statements, `synchronous=OFF`; in-memory backend behind trait | 100k scan > 2 s or inserts < 50k rows/s |
| Reduce memory too high | 1 | Frontier-only `pending` map; benchmark 1M | RSS > 150 MiB |
| Treemap unreadable | 0, 3 | Squarified + aspect correction + aggregate + list fallback | Tiles < 2×1 cells common at 80×24 |
| Border/text bugs | 3 | Fused grid, clip tests, snapshots | Any snapshot diff with clipped text |
| Deletion data loss | 4 | Identity checks, fd-relative ops, no symlink follow, typed confirm | Any safety test failure |
| Trash differences | 4 | `trash` crate, isolated XDG tests, no silent permanent fallback | Trash test fails on Linux/macOS |
| Huge directories stall UI | 2, 3 | Windowed queries, debounce, aggregate, keyset fallback | Page query > 100 ms |
| Terminal left broken | 0, 6 | Panic hook, signal flag, PTY test | Any manual reproduction |
| Scope creep | all | Non-goals in `PLAN.md`; P2 backlog | New feature not in parity matrix |
| Non-UTF-8 paths | 1 | Skip + count + document; BLOB later | User report or fixture failure |

---

## 13. Definition of done (v0.1.0)

The release is done when all of the following are true:

- [ ] All P0 parity items in `PLAN.md` §4 are implemented.
- [ ] All P1 items are either implemented or listed as known limitations.
- [ ] Scanner totals are correct for hardlinks, symlinks, sparse files, and mount boundaries.
- [ ] Removal is review-first, Trash by default, permanent only with typed `DELETE`, Empty Trash only
      with typed `EMPTY`.
- [ ] Removal validation refuses changed/unsafe selections.
- [ ] The UI works at 60×20 (message below), 80×24, 120×40, and 200×60.
- [ ] Keyboard covers every action; mouse is additive; `--no-mouse` works.
- [ ] Truecolor, 256-color, 16-color, no-color, and ASCII modes are readable.
- [ ] State/config persistence works with env overrides.
- [ ] Terminal is restored on quit, `Ctrl+C`, panic, and `SIGTERM`.
- [ ] Unit, scanner, index, treemap, removal, snapshot, and PTY tests pass in CI.
- [ ] README, keymap, safety model, and limitations are written.
- [ ] `v0.1.0` is tagged with reproducible artifacts.

---

## 14. Immediate next actions

1. Confirm the open questions in `PLAN.md` §11 (index default, platform scope, name, permanent
   deletion policy, mouse default, minimum size, mark persistence).
2. Start Phase 0, P0-1 through P0-3 (project skeleton and CI).
3. Build Spike A and Spike B in parallel if two people are available; otherwise Spike B first,
   because it is more likely to change the architecture.
4. Write the go/no-go note before any Phase 1 code.
