# Research notes — disktree-tui

**Date:** 2026-12-01  
**Purpose:** understand the reference app, the terminal constraints, and the prior art before choosing
an architecture. This document is background; the actionable plan is in [`../PLAN.md`](../PLAN.md).

---

## 1. Reference app: huacnlee/disktree

### 1.1 What it is

- A native disk-space explorer inspired by [tobi/disktree](https://github.com/tobi/disktree).
- Built with **Native Shell (nsh)**: a TSX UI (`src/App.tsx`, `src/ui.tsx`) plus an in-process Rust
  scanner extension (`ext/disktree-native`).
- Runs on macOS 14+ and Linux with GTK 4.14+; release archives include the native app and scanner,
  so Python/Node/nsh are not required at runtime.
- MIT licensed. Commit inspected: `aa89f6b` (2026-11-25), “Move to NSH 0.7 nightly and draw icons
  with nsh-icon”.
- Website: <https://huacnlee.github.io/disktree/>.

The UI is not a web app and not a browser wrapper; it is a native window with a TSX component tree.
The Rust scanner is loaded as an nsh native module. This matters because the scanner’s semantics and
data model can be reused conceptually in a Rust TUI without the nsh runtime.

### 1.2 Feature inventory (from README, USAGE, and source)

| Area | Behavior |
|---|---|
| Launch | Scans immediately; remembers the last directory in a state file; `DISKTREE_ROOT` overrides initial directory; `DISKTREE_STATE` overrides state file. |
| Scan | Parallel native scanner; progress with folders/files/bytes/errors; cancel; errors reported; totals may be partial. |
| Metrics | **Disk size** (allocated blocks), **Apparent** (logical bytes), **Files** (file count). |
| Map | Nested treemap; colored by size on a log scale; 1–3 levels deep; aggregate tile for undisplayed items; size legend. |
| Details | Selection sidebar: name, full path, size, % of scan, files, modified, kind, largest child, actions. |
| Kinds | Code, Git, Caches, Builds, Toolchains, Agent data, Media, Documents, Synced, Other — path/extension rules. |
| Navigation | Click tile/row to select; click selected folder again to enter; Enter; breadcrumbs; long paths collapse into a `…` menu; Alt+Up parent. |
| Zoom/pan | Pinch, mouse drag, keyboard zoom; fit; detail level increases when zoomed. |
| Marking | Space toggles mark on hovered tile/row; amber fill + check badges; parent/child conflict prevention; root and aggregate cannot be marked. |
| Review | Full paths, sizes; exclude items; confirm move to Trash; permanent deletion inside Review; Empty Trash in options; separate confirmations. |
| List | 80 items/page; Previous/Next; filter searches all direct children, not just the page; aggregate tile preserves weight of other pages. |
| Options | Show hidden files; map depth 1–3; Empty Trash; check for updates. |
| Disk space | Free/total/used sidebar with a bar. |
| State | Last scanned/browsed directory saved; restored on launch; missing path falls back to home. |
| Platform | macOS/Linux; Full Disk Access note; APFS clones counted independently; cloud-only placeholders skipped; symlinks/other devices not traversed; hard-linked bytes counted once. |

### 1.3 UI structure (from `src/App.tsx`)

- Fixed title bar (56 px) with app mark, path edit, scan, parent, metric control, options menu.
- Thin progress bar under the title bar.
- Main row:
  - left: breadcrumbs + current totals + filter input; size legend; treemap; empty/scan progress card.
  - right: 284 px sidebar with a scrollable page stack:
    - **Folder contents** (current directory list, 80 per page, size bars),
    - **Selection details**,
    - **Review removal**,
    - fixed **Disk space** panel at the bottom.
- Status bar (28 px): update prompt, scan/removal progress, key hints, message.
- Visual language: near-black background (`#070708`), panel `#101012`, line `#29292d`, text
  `#ededf0`, muted `#85858f`, accent green `#65f193`, amber mark `#ffd36c`; size color stops from
  1 MB to 10 GB+; category colors; monospace font; subtle gradients/borders.
- Treemap layout: balanced binary subdivision (`mosaic` in `src/disk.ts`), not squarified. It
  recursively splits the larger dimension at the median weight, preserving area. This is simple and
  exact but can produce long strips; the TUI can do better with squarified layout.
- Tile color: base size color interpolated in sRGB on a log scale, shifted by a hash of the name and
  depth; marked tiles get an amber tint, a check badge, and a hatch pattern.
- Breadcrumbs collapse middle segments into a `…` popup based on measured width.
- Sidebar is a navigation stack; `Esc`/Back pops; review appears only when items are marked.
- The app uses native layout animations (320 ms insertion/update, 160 ms removal) and respects
  Reduce Motion. A TUI should not attempt frame-by-frame animation; instant redraw is better.

### 1.4 Scanner and index (from `ext/disktree-native`)

The current implementation is more sophisticated than a naive recursive walk. Key points:

#### Scanner (`src/scanner.rs`)

- **Root validation:** `symlink_metadata`; must be a directory and not a symlink.
- **Same-device rule:** root device is recorded; directories on another device are not descended.
- **Symlinks:** not followed. A symlink entry is still inserted, but with zero size/files.
- **Hard links:** if `nlink > 1`, look up `(dev, ino)` in the index; only the first link contributes
  allocated/apparent bytes. Every link still counts as a file in the `files` count.
- **Allocated size:** `st_blocks * 512`; apparent size: `st_size`.
- **Cloud-only files (macOS):** detected via `st_flags`; directories are not descended and are
  reported as skipped.
- **Workers:** up to 4 directory readers (bounded by available parallelism). A single reducer owns
  the index, hard-link set, and counters.
- **Queue:** a depth-first directory queue, stored in a separate SQLite temp DB; each item carries
  the parent node id and path. The queue tracks pending/active/completed counts by depth to estimate
  progress.
- **Batches:** readers emit batches of up to 128 entries over a bounded channel; the reducer inserts
  nodes, enqueues child directories, and updates progress. Backpressure is bounded.
- **Progress:** percent is a monotonic estimate based on completed directories vs. remaining
  directories, weighted by observed subtree depth; capped at 99 until the final reduce. Updated at
  most every 100 ms.
- **Cancellation:** a shared progress value has a `cancelled` flag; the reducer checks it and tells
  workers to stop.
- **Errors:** first 100 messages retained; a total error count is kept; unreadable paths are skipped
  and totals are marked incomplete.
- **Totals:** after insertion, directories are reduced bottom-up in reverse id order (children always
  have higher ids than parents), in batches of 256, then `COMMIT` and `shrink_memory`.
- **Free space:** `statvfs` on the root path; total = `f_blocks * f_frsize`, free = `f_bavail *
  f_frsize`.

#### Index (`src/scanner/index.rs`)

- Temporary **SQLite** database (`Connection::open("")`), with:
  - `page_size=4096`, `cache_size=-8192` (8 MiB), `temp_store=FILE`, `mmap_size=0`,
    `cache_spill=ON`, `synchronous=OFF`, `journal_mode=DELETE`, `auto_vacuum=FULL`.
- Schema:
  - `nodes(id, parent, name, directory, linked, device, inode, modified, nanos, logical, size,
    apparent, files)`
  - unique `(parent, name)`, partial index on `(device, inode)` for hard links.
- The UI asks for:
  - a directory page: `count(*)`, sums, and `ORDER BY <metric> DESC, name LIMIT 80 OFFSET n`;
  - a bounded map preview: top children plus recursive children within a 240-node budget; an
    aggregate node represents the remainder.
- Directory listings are sorted by the active metric; filtering uses a registered `contains_fold`
  scalar function (Unicode-ish lowercase contains) over direct children only.
- `shallow()` returns a node without children; paths are reconstructed by walking parents.
- Removal validation compares the stored `(device, inode, mtime, nsec, size)` record with `lstat`
  and checks every ancestor; permanent removal also refuses any node on a different device.
- After removal, the index is updated and the view is refreshed; free space is re-read.

#### Removal (`src/scanner/remove.rs`)

- Trash: `gio trash -- <path>` on Linux, Finder via `osascript` on macOS; Empty Trash: `gio trash
  --empty` / Finder “empty trash”.
- Permanent deletion is **not** `rm -rf`:
  - opens each directory relative to its parent with `openat(..., O_DIRECTORY | O_NOFOLLOW)`;
  - verifies device and inode before entering;
  - refuses to cross mounted volumes;
  - reads a directory fully before unlinking (to avoid unspecified readdir behavior);
  - unlinks files with `unlinkat`; removes directories with `AT_REMOVEDIR`;
  - on SSD, removes separate subtrees in parallel; on rotational media, one thread in inode order;
  - reports files, bytes, and unmeasured files.
- This is a strong safety model worth reproducing (or improving with `rustix` safe wrappers).

### 1.5 Performance claims and caveats

The README includes measurements from the historical JSX implementation, not the current nsh UI:

- 131,072-file synthetic tree: initial scan saved ~252–278 ms; idle RSS ~162 MiB; peak ~162.5 MiB.
- Index memory regression: 131,072 files / 513 directories / long paths:
  - before: 127.95 MiB allocated, ~659,700 live allocations;
  - after: 57.53 MiB allocated, ~396,500 live allocations (55% reduction).
- Scanner-only benchmark: 16,384 empty files + 65 directories in ~9 ms with 4 readers vs ~18.6 ms
  with 1 reader (synthetic, warm cache).
- A separate large-tree session used ~2.22 GiB RSS and ~3.4 GiB peak physical footprint; this was a
  pre-fix observation, not a controlled benchmark.
- The app bounds what the UI reads (80-item pages, 240-node map previews) but the native index still
  grows with entries.

**Takeaway:** the architecture (parallel scan + bounded UI reads + SQLite index) is sound; the TUI
should keep the same shape but can choose a simpler UI data flow because it renders text, not a
native scene graph.

### 1.6 Gaps / limitations to improve in the TUI

- The upstream map uses binary subdivision; squarified layout will read better in a terminal.
- The upstream UI is mouse/pinch-centric; a TUI needs a complete keyboard model and a list fallback.
- Native animations do not translate; instant redraw and stable layout matter more.
- The upstream list is page-based (80/page); a TUI can use a virtualized window for smoother scrolling
  while keeping bounded queries and an aggregate tile.
- The upstream “Open folder” only enters directories; a TUI can add “copy path” (OSC 52) and a
  context menu without file-opening side effects.
- The upstream update checker is GUI-specific; package-manager distribution is enough for v1.

---

## 2. Original tobi/disktree (context only)

The original is a Rust + GPUI app for Omarchy. Its README describes a broader product:

- treemap of the home directory, mark/review/remove, free space always visible;
- location picker for local folders, volumes, and **SSH sources**;
- Linux (Wayland/X11, Vulkan) and macOS builds, Windows installer;
- embedded static Linux scanners uploaded over SSH; `disktree ssh dev /var`;
- APFS clone handling, cloud-only folder skipping, Full Disk Access guidance;
- installer, desktop entry, icon, AUR packages, notarization, updater.

These are out of scope for the TUI. Running `disktree-tui` over SSH already covers the remote use
case; a TUI does not need an embedded remote scanner or a GUI installer. The original is useful as a
feature checklist and for its careful discussion of disk-size semantics.

---

## 3. Prior art in terminal disk usage

| Tool | Language / UI | Treemap | Notable ideas | Lessons for us |
|---|---|---|---|---|
| **diskonaut** | Rust, tui-rs | Yes | Scans metadata to memory; explore while scanning; delete and track freed space | Live progress is valuable; memory index is simple but scales poorly |
| **diskbloom** | Go, Bubble Tea | Yes | Squarified + cell-aspect correction; fused rounded borders; spatial nav; extension colors; Trash default; typed permanent delete; mouse | Closest rendering/UX reference; validate its border and aspect approach |
| **darya** | Rust, ratatui | Yes | Tree/treemap, config TOML, filters, sort, one-file-system, hidden, export/import | Good ratatui structure and config model |
| **dua-cli** | Rust, tui | No | Parallel scan; multi-stage deletion; ignore files; APFS clone dedupe | Deletion safety and progress patterns |
| **ncdu** | C/Zig, ncurses | No | Classic list, scan/delete, export/import, minimal memory | Familiar keybindings; list fallback; export could be P2 |
| **gdu** | Go, tview | No | Parallel scanning, ncdu-like UI, delete | Progress and list ergonomics |
| **lintree** | Go | Yes | Squarified map, file-type colors, sidebar, exclusions, virtual FS skip | File-type color mode and sidebar details |
| **dusk** | Rust | Yes | Tree/treemap/bar views, fuzzy search, filters, bookmarks | View switching and search UX |
| **dust** | Rust CLI | No | Fast tree + bars | Good formatting/size-bar inspiration |

### 3.1 What “modern TUI” should mean here

- **Responsive**: works at 80×24 and 200×60; hides non-essential chrome instead of overflowing.
- **Keyboard-first**: every action discoverable via `?`; Vim keys where natural; no mouse-only action.
- **Mouse-enhanced**: click, double-click, right-click context menu, wheel, drag; opt-out.
- **Readable**: truecolor when available, 256/16 fallback, no-color/ASCII; contrast-aware text;
  no color-only state.
- **Fast**: instant redraw, no animation loops, no per-frame database queries, bounded work.
- **Polished**: consistent borders, spacing, truncation, toasts, empty states, progress, help.
- **Safe**: review-first deletion, typed confirmations, identity checks, no accidental `d` deletion.

---

## 4. Terminal constraints and opportunities

### 4.1 Cell geometry

A terminal cell is roughly 1:2 (width:height), though fonts vary (1:2 to 1:2.4). A treemap laid out
in naive `cols × rows` units looks vertically squashed. Two options:

1. **Layout in square units:** width = columns, height = rows × 2; convert back to cells with
   rounding. Simple and effective.
2. **Half-block rendering:** use `▀`/`▄` with foreground/background colors to get 2× vertical
   resolution. More complex with borders/text; a good follow-up mode.

The plan uses option 1 for v1 and keeps option 2 as a P2 enhancement. The cell aspect should be a
constant (`CELL_ASPECT = 2.0`) and optionally configurable.

### 4.2 Color

- **Truecolor:** 24-bit SGR (`38;2;r;g;b` / `48;2;r;g;b`) when `COLORTERM` is `truecolor` or `24bit`.
- **256-color:** `TERM` contains `256color`; quantize RGB to the xterm-256 palette.
- **16-color:** fall back to named ANSI colors; avoid relying on exact hues.
- **No color:** `NO_COLOR` set (any value) or `--no-color`; use patterns (`░▒▓`), bold/reverse, and
  labels instead of hue.
- **Contrast:** compute relative luminance of tile backgrounds; choose black or white text; keep
  selected/marked borders distinct in grayscale.
- **Themes:** `disktree` dark (default), `ansi`, `light`, `mono`; user overrides in TOML.
- **tmux/SSH:** truecolor may be downgraded; test with `TERM=screen-256color` and no `COLORTERM`.

### 4.3 Unicode and fonts

- Box drawing (`┌─┐│└┘├┤┬┴┼`, rounded `╭╮╰╯`) is widely supported but not universal.
- Block elements (`█▉▊▋▌▍▎▏░▒▓`) are good for size bars and hatching.
- Symbols (`✓`, `▸`, `…`, `●`) are widely supported; avoid emoji in tiles (width/rendering varies).
- Use `unicode-width` for clipping and padding; do not assume one `char` = one cell.
- **ASCII mode:** `+ - |`, `#`, `x`, `...`, `>` for environments without UTF-8 or with poor fonts.
- Locale detection: if `LC_ALL`/`LC_CTYPE`/`LANG` is `C`/`POSIX`, default to ASCII.

### 4.4 Mouse

- Crossterm mouse capture (SGR) works in most modern terminals and tmux.
- Events: press/release, drag, scroll up/down/left/right, move.
- Mapping: click select; click selected again/double-click enter; right-click context menu; wheel
  scroll list or zoom map (with Ctrl); drag pan when zoomed.
- Text selection conflict: mouse capture prevents normal terminal selection. Provide `--no-mouse`
  and document Shift+drag (terminal-specific). Do not enable mouse capture in environments where it
  is known to break (e.g., `TERM=dumb`).
- Some terminals do not report double-click; implement “click selected again” as the reliable path.

### 4.5 Redraw and performance

- Use the alternate screen and ratatui’s buffer diff; avoid clearing the screen every frame.
- Poll input with a 50 ms timeout; redraw only when state is dirty or a progress tick occurs.
- Do not query SQLite during draw; fetch a view snapshot before drawing.
- Cap treemap tiles at ~240; cull off-screen tiles when zoomed/panned.
- Avoid animations; a spinner is enough.
- Batch terminal writes; ratatui handles this.

### 4.6 Resize and lifecycle

- Handle `Event::Resize`; recompute layout, clamp selection/scroll, redraw.
- Set terminal title to `disktree-tui — <path>`; restore on exit.
- Raw mode + alternate screen + mouse capture must be restored on:
  - normal quit, `q`, `Ctrl+C`, `SIGINT`, `SIGTERM`, panic, and `std::process::exit` paths.
- Install a panic hook that restores the terminal before printing the panic; write a crash log to the
  state directory.
- Use `terminal.show_cursor()` on exit; never leave the cursor hidden.

### 4.7 SSH and tmux

- Latency makes animations and large redraws painful; instant, diffed redraws are better.
- OSC 52 clipboard works over SSH if the terminal supports it; provide a fallback message.
- tmux may need `set -g allow-passthrough on` for some clipboard/OSC sequences; document.
- Avoid sixel/kitty image protocols; they are not portable and not needed for a treemap.

### 4.8 Accessibility

- TUI screen readers are limited, but the text buffer is at least readable; keep labels explicit.
- Never encode meaning only in color: marked = `✓` + “MARKED”; aggregate = `▒` + “N more”; selected =
  border + bold title.
- Provide `--no-color`, `--ascii`, and `--high-contrast`; honor `NO_COLOR`.
- Keep key hints visible; `?` opens a complete, scrollable help overlay.

---

## 5. Technology choices

### 5.1 Core stack

| Crate | Version (Dec 2026) | Why |
|---|---|---|
| `ratatui` | 0.30.2 | Mature immediate-mode TUI; modular crates; crossterm backend; `TestBackend` for snapshots |
| `crossterm` | 0.29 | Input, mouse, resize, raw mode, alternate screen; re-exported by ratatui |
| `rusqlite` | 0.43 (bundled) | Temp index with SQL queries, bounded memory, transactions; bundled SQLite avoids system dependency |
| `trash` | 5.4 | System Trash on Linux/macOS; Freedesktop list/purge on Linux |
| `clap` | 4.6 | Derive CLI, help, version, completions |
| `serde` / `serde_json` / `toml` | 1.0 / 1.0 / 1.2 | State JSON, config TOML |
| `crossbeam-channel` | 0.5 | Bounded worker/reducer channels, progress events |
| `rustix` | 1.1 | Safe-ish `openat`, `statat`, `unlinkat`, `statvfs`; Unix metadata |
| `unicode-width` | 0.2 | Correct display width/clipping |
| `textwrap` | 0.16 | Sidebar/path wrapping |
| `chrono` or `time` | 0.4 / 0.3 | Human-readable modified dates; choose one (`chrono` is simpler for local dates) |
| `anyhow` / `thiserror` | 1.0 / 2.0 | Error context and domain errors |
| `tempfile` | 3.27 | Temp index dir/file, test fixtures |
| `directories` | 6.0 | XDG/macOS config/state/cache paths |
| `insta` | 1.49 | UI snapshots |
| `proptest` | 1.12 | Treemap/path invariants |
| `criterion` | 0.8 | Scan/layout/query benchmarks |
| `portable-pty` + `vt100` | 0.9 / 0.18 | End-to-end PTY tests |

**Ratatui version note:** 0.30 split into `ratatui-core`, `ratatui-crossterm`, `ratatui-widgets`, etc.
Use the main `ratatui` crate with default features and its re-exported `ratatui::crossterm` to avoid
pulling two semver-incompatible crossterm versions. ratatui’s MSRV is 1.88; the workspace MSRV is
1.89 because `rusqlite` 0.43 requires it. Pin 1.89 in `rust-toolchain.toml`.
The environment here has Rust 1.99, so this is comfortable.

### 5.2 Why SQLite rather than an in-memory tree

- Upstream already proves the pattern: temp SQLite, bounded pages, bounded map preview.
- Memory is predictable: SQLite cache (8 MiB) + current view + layout + marks.
- Queries are simple: parent lookup, sorted page, filter, subtree totals, delete subtree.
- The UI does not need to hold the whole tree; it only needs the current directory and a preview.
- The cost is insert throughput and query overhead; benchmark early. If small scans are slower than
  acceptable, add an in-memory backend behind a trait, not a rewrite.

### 5.3 Why `rustix` for deletion

`rustix` provides safe wrappers for `openat`, `statat`, `unlinkat`, `statvfs`, and `AtFlags` without
hand-rolling `unsafe` libc calls. The reference implementation’s `openat`/`O_NOFOLLOW` pattern can be
expressed with `rustix::fs` and a small amount of unsafe only where necessary. `libc` remains a
fallback for platform-specific flags not exposed by rustix.

### 5.4 Why not an in-memory `HashMap<PathBuf, Node>`

- Path duplication (path in node + map key) is memory-heavy; upstream specifically fixed this.
- Millions of entries make `PathBuf` allocations expensive.
- SQLite stores names once per node and lets us query by parent; no full path table needed.
- If an in-memory cache is added, cache only the current directory/preview, not the whole tree.

### 5.5 Why not `jwalk`/`ignore` for the walker

- `jwalk` is parallel and fast, but its API and sorting semantics are oriented toward a complete
  in-memory tree; we need a reducer that assigns node ids and maintains hardlink dedupe.
- `ignore` is excellent for gitignore-aware walks, but it deliberately skips hidden/ignored files by
  default and its parallel visitor is not a natural fit for a custom index.
- A small custom walker (readers + reducer + DFS queue) is easier to reason about and mirrors the
  reference. Use `std::fs::read_dir` + `symlink_metadata` first; add `getattrlistbulk` on macOS later.

---

## 6. Algorithm notes

### 6.1 Treemap layout

**Squarified treemap (Bruls et al.):**

1. Sort children descending by weight.
2. Lay out a row along the shorter side of the remaining rectangle.
3. Add items to the row while the worst aspect ratio improves; when it worsens, finalize the row and
   recurse into the remaining rectangle.
4. Handle the last row and zero-weight items.

Advantages over binary subdivision: better aspect ratios, fewer unreadable slivers, more predictable
labels. The reference’s binary subdivision preserves area exactly and is trivial to implement, but
can create long thin strips; squarified is worth the extra code for a terminal.

**Cell aspect correction:** layout in a coordinate system where 1 column = 1 unit wide and 1 row = 2
units tall. After layout, convert fractional rectangles to cell rectangles. To avoid gaps/overlaps,
compute integer boundaries from cumulative fractional edges (e.g., round cumulative sums) rather
than rounding each rectangle independently.

**Aggregation:** if a directory has more children than the preview budget or the tile is too small,
sum the remainder into an aggregate node. Aggregate nodes preserve area and weight but are not
markable.

**Rendering:** fills first (parent to child), then border edges into a grid, then resolve glyphs,
then text. This avoids double borders and lets sibling tiles share edges.

**Hit testing:** point-in-rect over the tile list; choose the deepest tile containing the point. For
spatial navigation, choose the candidate whose center is in the direction of movement and whose
distance + perpendicular penalty is minimal.

### 6.2 Scanner progress estimation

The total number of directories is unknown until the walk finishes. Upstream’s estimate:

- Track queued/active/completed directories by depth.
- For each depth, waiting siblings represent unopened subtrees; estimate their size from the average
  subtree size observed at that depth.
- `remaining = active + Σ waiting[d] * (1 + deeper_opened / opened[d])`.
- `percent = completed / (completed + remaining)`, monotonic, capped at 99 until the final reduce.

A simpler `completed / (completed + queued + active)` underestimates early and can jump; the
depth-weighted estimate is better and not much code. If it proves noisy, show “scanning… N folders”
without a percentage rather than a misleading bar.

### 6.3 Hard links and size semantics

- Allocated size (`st_blocks * 512`) is what deleting actually frees (modulo hard links, clones,
  snapshots). Apparent size (`st_size`) is logical bytes.
- Hard-linked bytes must be counted once; otherwise totals double-count. Keep a `(dev, ino)` set in
  the reducer for `nlink > 1`; the first link contributes bytes, later links contribute 0 bytes but
  still count as files.
- APFS clones share blocks but are separate inodes; upstream counts them independently. Document
  that deleting one clone may not free its apparent size.
- Sparse files: allocated < apparent; both metrics are useful.
- Symlinks: do not follow; insert the link entry with 0 bytes and 0 files, matching upstream.
- Mount points: do not descend into another device by default; this keeps totals comparable to `du
  -x` and prevents accidental deletion across filesystems.

### 6.4 Deletion safety

The reference’s approach is the right baseline:

1. Validate every marked path against the index record: device, inode, size, mtime seconds/nanos.
2. Validate every ancestor from the scan root to the parent: still a directory, same device/inode,
   not a symlink.
3. Reject overlapping marks (parent + descendant), the root, and (for permanent deletion) any node on
   another device.
4. For permanent deletion, open each directory with `O_NOFOLLOW` relative to its parent, `fstat` it,
   compare identity, then unlink entries with `unlinkat`; remove the directory with `AT_REMOVEDIR`.
5. Never shell out to `rm -rf`; never use `remove_dir_all` on a user-selected path without the same
   checks.
6. Report per-item progress and partial failures; update the index only for successes.

Trash is a move, not a delete; it is the default. Empty Trash is separate and irreversible.

### 6.5 Why `Files` metric matters

A directory with millions of tiny files can be huge in inode/metadata terms while using little space.
Weighting the map by file count reveals it. The `files` count should include regular files, not
directories, matching upstream; the directory list’s item count includes directories and files.

---

## 7. References

### Upstream

- huacnlee/disktree: <https://github.com/huacnlee/disktree>
- README, `docs/USAGE.md`, `src/App.tsx`, `src/disk.ts`, `src/ui.tsx`
- `ext/disktree-native/src/scanner.rs`, `scanner/index.rs`, `scanner/remove.rs`, `scanner/macos.rs`
- tobi/disktree: <https://github.com/tobi/disktree>

### Prior art

- diskonaut: <https://github.com/imsnif/diskonaut>
- diskbloom: <https://github.com/Zingzy/diskbloom>
- darya: <https://github.com/mrkatebzadeh/darya>
- dua-cli: <https://github.com/Byron/dua-cli>
- ncdu: <https://dev.yorhel.nl/ncdu>
- gdu: <https://github.com/dundee/gdu>
- lintree: <https://github.com/PatchMon/lintree>
- dusk: <https://github.com/lostf1sh/dusk>
- Squarified treemaps: <https://www.win.tue.nl/~vanwijk/stm.pdf>

### Crates / specs

- ratatui: <https://ratatui.rs/> / <https://docs.rs/ratatui/>
- crossterm: <https://docs.rs/crossterm/>
- rusqlite: <https://docs.rs/rusqlite/>
- trash: <https://docs.rs/trash/>
- rustix: <https://docs.rs/rustix/>
- Freedesktop Trash spec: <https://specifications.freedesktop.org/trash-spec/latest/>
- XDG Base Directory spec: <https://specifications.freedesktop.org/basedir-spec/latest/>
