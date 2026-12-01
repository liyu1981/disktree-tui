# Architecture and algorithms — disktree-tui

**Status:** draft  
**Related:** [`PLAN.md`](PLAN.md), [`ux.md`](ux.md), [`research.md`](research.md)

This document is the technical contract: crate layout, data model, index schema, scanner algorithm,
treemap algorithm, removal safety, threading, and error handling. It should be specific enough to
start Phase 0 and revise only where the spikes produce evidence.

---

## 1. Crate and module layout

Single binary crate with library code split into modules (not a workspace initially). A workspace is
unnecessary until a plugin or library consumer exists; modules keep the build simple.

```text
disktree-tui/
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── README.md
├── LICENSE
├── NOTICE
├── docs/
│   ├── PLAN.md
│   ├── architecture.md
│   ├── ux.md
│   ├── phases.md
│   └── research.md
├── src/
│   ├── main.rs              # CLI parse, terminal setup, event loop
│   ├── lib.rs               # pub mod re-exports for tests/benches
│   ├── cli.rs               # clap definitions, resolved Options
│   ├── app/
│   │   ├── mod.rs           # App struct, update(), effects
│   │   ├── action.rs        # Action enum
│   │   ├── effect.rs        # Effect enum, worker handles
│   │   ├── marks.rs         # mark set, conflict rules
│   │   └── history.rs       # bounded back/forward stack
│   ├── event.rs             # crossterm -> Action mapping, tick, drain
│   ├── scan/
│   │   ├── mod.rs           # public ScanHandle, ScanProgress, start()
│   │   ├── walker.rs        # readers, reducer, queue
│   │   ├── meta.rs          # platform metadata normalization
│   │   └── progress.rs      # depth-weighted estimate
│   ├── index/
│   │   ├── mod.rs           # Index trait + SQLite impl
│   │   ├── schema.rs        # DDL, migrations, PRAGMAs
│   │   ├── query.rs         # listing, filter, preview, paths
│   │   └── reduce.rs        # bottom-up totals
│   ├── model.rs             # Node, Metric, Sort, Category, Size, paths
│   ├── treemap/
│   │   ├── mod.rs           # public layout API
│   │   ├── squarify.rs      # squarified layout
│   │   ├── camera.rs        # zoom/pan transform
│   │   ├── hit.rs           # hit testing, spatial nav
│   │   └── render.rs        # border grid, fills, labels
│   ├── ui/
│   │   ├── mod.rs           # draw(), layout regions
│   │   ├── theme.rs         # palettes, color capability
│   │   ├── topbar.rs
│   │   ├── breadcrumb.rs
│   │   ├── treemap.rs       # widget adapter
│   │   ├── list.rs
│   │   ├── sidebar.rs
│   │   ├── status.rs
│   │   ├── modal.rs         # review, confirm, errors, help
│   │   ├── input.rs         # path/filter/typed-confirm editor
│   │   └── text.rs          # width-aware truncate/wrap/align
│   ├── remove/
│   │   ├── mod.rs           # RemovalHandle, plan, progress
│   │   ├── validate.rs      # identity + ancestor checks
│   │   ├── trash.rs         # trash crate wrapper, empty trash
│   │   └── permanent.rs     # fd-relative recursive delete
│   ├── state.rs             # State JSON, atomic save
│   ├── config.rs            # Config TOML, validation
│   ├── platform/
│   │   ├── mod.rs           # cfg dispatch
│   │   ├── unix.rs          # statvfs, metadata
│   │   ├── linux.rs
│   │   └── macos.rs         # cloud-only detection
│   └── util/
│       ├── fmt.rs           # byte/count/date formatting
│       └── path.rs          # normalize, expand ~, display
├── tests/
│   ├── scan_fixtures.rs
│   ├── index_queries.rs
│   ├── treemap_invariants.rs
│   ├── removal_safety.rs
│   ├── ui_snapshots.rs
│   └── pty_smoke.rs
└── benches/
    ├── scan.rs
    └── layout.rs
```

### 1.1 Dependency policy

- Keep the dependency graph small; every crate must justify itself.
- Pin major versions in `Cargo.toml`; commit `Cargo.lock`.
- `rusqlite` uses `bundled` so the binary does not depend on a system SQLite.
- `trash` handles platform Trash differences; do not reimplement.
- `rustix` for `openat`/`unlinkat`/`statvfs`; fall back to `libc` only for flags rustix lacks.
- No async runtime. Threads + channels are enough and easier to reason about for filesystem work.

---

## 2. Domain model

### 2.1 Core types

```rust
pub type NodeId = i64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric { Disk, Apparent, Files }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort { Metric, Name, Modified, Files }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Code, Git, Caches, Builds, Toolchains, AgentData,
    Media, Documents, Synced, Other,
}

/// A node as stored in the index. Totals are subtree totals.
#[derive(Clone, Debug)]
pub struct Node {
    pub id: NodeId,
    pub parent: Option<NodeId>,   // None only for the root
    pub name: String,             // single component, not a full path
    pub kind: NodeKind,
    pub size: u64,                // allocated bytes (subtree)
    pub apparent: u64,            // logical bytes (subtree)
    pub files: u64,               // regular file count (subtree)
    pub modified: Option<i64>,    // unix seconds
    pub category: Category,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind { Directory, File, Symlink, Other }
```

Design notes:

- **No `PathBuf` per node.** The index stores `parent` + `name`; full paths are reconstructed by
  walking parents. This is the single biggest memory win over a naive tree and matches upstream.
- **Totals are materialized.** `size`/`apparent`/`files` on a directory are subtree totals, computed
  once after the scan. Queries sort and aggregate without recursive SQL.
- **The root's `parent` is `None`.** Root cannot be marked or deleted.
- `modified` is the max mtime in the subtree for directories, the file mtime for files. Optional
  because some filesystems return 0 or fail.

### 2.2 View types

The UI never holds the whole tree. It holds:

```rust
pub struct Snapshot {
    pub root_id: NodeId,
    pub root_path: PathBuf,
    pub total: Totals,             // size/apparent/files at root
    pub errors: ErrorSummary,      // count + first 100
    pub disk: Option<DiskSpace>,
    pub generation: u64,           // bump on rescan/removal
}

pub struct DirView {
    pub dir: Node,                 // current directory (totals)
    pub items: Vec<Node>,          // windowed page
    pub total_items: u64,          // all direct children (filtered)
    pub offset: usize,
    pub filter: Option<String>,
}

pub struct MapPreview {
    pub nodes: Vec<TileNode>,      // bounded, <= 240
    pub aggregate: Option<Aggregate>,
}
```

`TileNode` is a lightweight copy (id, name, kind, size, category, depth) used by layout; it is not a
live reference into the index.

### 2.3 Marks

```rust
pub struct Marks {
    items: BTreeMap<PathBuf, Mark>,   // sorted for review display
}

pub struct Mark {
    pub node_id: NodeId,
    pub path: PathBuf,
    pub size: u64,
    pub files: u64,
}
```

Rules:

- Root is rejected.
- Aggregate tiles are rejected.
- Marking a node removes any marked descendants.
- Marking a descendant when an ancestor is marked is rejected.
- Marks are not persisted; quitting with marks prompts.
- `BTreeMap<PathBuf, _>` gives deterministic review order and cheap prefix checks.

Prefix checks use `Path::starts_with`, which is component-aware and avoids the `/foo` vs `/foobar`
bug.

---

## 3. Index

### 3.1 Backend trait

```rust
pub trait Index: Send {
    fn root(&self) -> Result<Node>;
    fn node(&self, id: NodeId) -> Result<Node>;
    fn path(&self, id: NodeId) -> Result<PathBuf>;
    fn children_page(
        &self, parent: NodeId, sort: Sort, metric: Metric,
        offset: usize, limit: usize, filter: Option<&str>,
    ) -> Result<Page>;
    fn child_count(&self, parent: NodeId, filter: Option<&str>) -> Result<u64>;
    fn preview(&self, parent: NodeId, metric: Metric, budget: usize)
        -> Result<MapPreview>;
    fn disk_space(&self) -> Result<Option<DiskSpace>>;
    fn remove_subtree(&mut self, id: NodeId) -> Result<RemovalEffect>;
}
```

- `Index` is used by the UI thread; the SQLite implementation wraps a `Connection` owned by the UI
  thread. The scanner writes through a separate connection (or the reducer owns the only writer and
  hands the connection to the UI on completion). **One writer at a time** avoids SQLite busy errors.
- The trait exists to allow the in-memory contingency backend without rewriting callers.

### 3.2 SQLite schema

```sql
PRAGMA page_size = 4096;
PRAGMA cache_size = -8192;        -- 8 MiB
PRAGMA temp_store = FILE;
PRAGMA mmap_size = 0;
PRAGMA synchronous = OFF;         -- temp DB, crash irrelevant
PRAGMA journal_mode = DELETE;     -- no WAL files to clean up
PRAGMA auto_vacuum = FULL;

CREATE TABLE nodes (
    id        INTEGER PRIMARY KEY,
    parent    INTEGER,                 -- NULL for root
    name      TEXT NOT NULL,
    kind      INTEGER NOT NULL,        -- 0 dir, 1 file, 2 symlink, 3 other
    device    INTEGER NOT NULL,
    inode     INTEGER NOT NULL,
    modified  INTEGER,                 -- unix seconds
    nanos     INTEGER NOT NULL DEFAULT 0,
    size      INTEGER NOT NULL,        -- allocated bytes, subtree
    apparent  INTEGER NOT NULL,        -- logical bytes, subtree
    files     INTEGER NOT NULL,        -- file count, subtree
    category  INTEGER NOT NULL DEFAULT 9
);

CREATE UNIQUE INDEX nodes_parent_name ON nodes(parent, name);
CREATE INDEX nodes_parent_size ON nodes(parent, size DESC);
CREATE INDEX nodes_parent_apparent ON nodes(parent, apparent DESC);
CREATE INDEX nodes_parent_files ON nodes(parent, files DESC);
```

Notes:

- **Hardlink dedupe is in-memory, not SQL.** The reducer keeps a `HashSet<(u64, u64)>` of
  `(device, inode)` for files with `nlink > 1`; the first link contributes bytes, later links
  contribute 0 bytes and still count as files. Dedupe never needs to survive a restart, so there is
  deliberately no `(device, inode)` index in the schema. `device`/`inode` are stored for removal
  validation only.
- `kind` and `category` are small integers; map in Rust.
- `id` is assigned by insertion order; parents always get lower ids than children, which makes
  reverse-id reduction valid.
- `name` is `TEXT`. Non-UTF-8 names are skipped and counted as errors (matches upstream); document
  this. If needed later, switch to `BLOB` + lossy display.

### 3.3 Insert path

- The reducer prepares a single `INSERT INTO nodes(...) VALUES (...)` statement and reuses it.
- Inserts are wrapped in transactions of ~4096 rows or ~50 ms, whichever comes first.
- `last_insert_rowid()` is not used per row (it is a call); instead the reducer assigns ids from a
  counter and inserts explicit `id` values. This avoids a round trip and keeps parent/child ids
  consistent.
- Child directories discovered during insertion are pushed to the queue with their assigned id.
- Batches from readers are `Vec<Entry>`; the reducer validates names, computes totals for files,
  inserts, and enqueues directories.

### 3.4 Reduction

After the walk completes:

1. `COMMIT`.
2. `UPDATE nodes SET size = size + ...` is too slow per row. Instead:
   - `SELECT id, parent, size, apparent, files FROM nodes ORDER BY id DESC` in chunks.
   - Accumulate child totals into an in-memory `HashMap<NodeId, Totals>` for parents that are still
     open, or write increments in batches.
   - A simpler and fast approach: `UPDATE` children into parents with a correlated subquery per
     depth is slow for millions of rows.
3. **Chosen approach:** stream nodes in reverse id order; maintain a `HashMap<NodeId, Totals>`
   `pending` for parent accumulations. For each node, take its accumulated totals (or its own file
   totals), add them to `pending[parent]`, and when a node is a directory whose children have all
   been seen (guaranteed by reverse id order because children have higher ids), write its final
   totals back with a prepared `UPDATE`. Keep `pending` bounded by the number of directories on the
   current frontier; in the worst case that is the number of directories, but each entry is 32 bytes
   and far smaller than the full node table.

   Pseudocode:
   ```text
   pending: HashMap<NodeId, (u64,u64,u64)>   // size, apparent, files
   for row in SELECT id,parent,kind,size,apparent,files FROM nodes ORDER BY id DESC:
       let t = pending.remove(&row.id).unwrap_or(row.totals_for_file())
       if let Some(p) = row.parent:
           let e = pending.entry(p).or_default()
           e.size += t.size; e.apparent += t.apparent; e.files += t.files
       if row.kind == Directory:
           UPDATE nodes SET size=?, apparent=?, files=? WHERE id=row.id
   ```
   Files contribute their own size/apparent and `files = 1`; symlinks and special files contribute
   0/0/0 (matching “files” = regular files). Directories contribute 0 own bytes and the accumulated
   children.

4. `COMMIT`, `PRAGMA shrink_memory`, `ANALYZE` (optional; costs time, skip for temp DB).
5. Compute categories for directories from their path and for files from name/path.

### 3.5 Query plans

- **Listing:** `WHERE parent = ? [AND contains_fold(name, ?)] ORDER BY <metric> DESC, name LIMIT ? OFFSET ?`.
  The `nodes_parent_*` indexes cover the sort. For very large directories, `OFFSET` is O(offset);
  acceptable for bounded windows (viewport ± overscan, typically < 500). If it becomes a problem,
  use keyset pagination `(metric, name) < (last_metric, last_name)`.
- **Count:** `SELECT COUNT(*) FROM nodes WHERE parent = ? [AND filter]`. Cache per (parent, filter,
  sort) until invalidation.
- **Preview:** fetch top N children by metric, then for each directory fetch its top children until
  the budget is exhausted; stop when the remaining budget cannot fit. Two-phase, bounded.
- **Path:** walk `parent` until `NULL`, collecting names, then join. Cache the current path.
- **Filter:** SQLite `LIKE` is case-insensitive only for ASCII. Upstream uses a Unicode-ish
  `contains_fold`. Register a Rust scalar function `contains_fold(name, needle)` via
  `rusqlite::functions` that does `to_lowercase().contains(&needle.to_lowercase())`. This is called
  per row; for a directory with 1M children it is slow. Mitigation: filter in the UI over the
  fetched window for small directories, and use SQL only when `child_count` is large; debounce.
  **Decision:** implement `contains_fold`; benchmark; if slow, add a normalized-name column later.

### 3.6 Temporary database lifecycle

- Create with `tempfile::Builder::new().prefix("disktree-index-").tempdir()`; the DB lives inside.
- The `TempDir` is held by the index owner and dropped on scan replacement/exit.
- On startup, optionally clean stale `disktree-index-*` dirs older than a day (crash leftovers).
- Never write the index into the scanned tree.
- The DB is not persisted between runs; rescans rebuild it. (Export/import is P2.)

### 3.7 In-memory contingency

If benchmarks show SQLite inserts dominate on small/medium scans, implement:

```rust
pub struct MemIndex { nodes: Vec<MemNode>, children: HashMap<NodeId, Vec<NodeId>> }
```

- Same `Index` trait.
- Use when `entries < threshold` (e.g., 200k) or when the DB is on a slow filesystem.
- Do not build both up front; the trait makes the switch cheap.

---

## 4. Scanner

### 4.1 Threads and ownership

```text
main/UI thread ──start()──► ScanController
                              ├─ reducer thread (owns index writer + queue + hardlink set)
                              └─ N reader threads (read_dir + symlink_metadata)
```

- **Reducer owns all writes.** Readers never touch SQLite. They send `Batch { dir_id, entries }`.
- **Queue** is a depth-first stack of `(dir_id, path, device)` owned by the reducer. Readers pull
  from a shared bounded work channel; the reducer pushes new directories as it processes batches.
- **Bounded channels** provide backpressure: `work` capacity ~2×N, `results` capacity ~4×N.
- **Cancellation:** `Arc<AtomicBool>` checked by readers between directories and by the reducer
  between batches. On cancel, readers exit, reducer commits what it has (or discards), and reports
  `Cancelled`.
- **Progress:** reducer updates an `Arc<Progress>` (atomics + a `Mutex<String>` for current path)
  at most every 100 ms; the UI reads it on tick. No channel per entry.

### 4.2 Walk algorithm

```text
validate root: symlink_metadata, is_dir, !is_symlink
root_dev = metadata.dev()
insert root node (id=0, parent=NULL, totals 0)
queue.push((0, root_path))

while let Some((dir_id, path)) = queue.pop():
    if cancelled: break
    match read_dir(path):
        Err(e) => record_error(path, e); mark dir unreadable; continue
        Ok(iter) =>
            batch = []
            for entry in iter:
                let name = entry.file_name() (skip non-UTF-8, record error)
                let md = entry.metadata() via symlink_metadata (no follow)
                match md:
                    Err(e) => record_error; continue
                    Ok(md) =>
                        if md.is_dir():
                            if md.dev() != root_dev: record skip; insert dir with 0 totals; continue
                            insert dir node; queue.push((id, entry.path()))
                        else if md.is_symlink():
                            insert symlink node (0/0/0)
                        else if md.is_file():
                            if md.nlink() > 1:
                                if !seen.insert((md.dev(), md.ino())): bytes = 0
                            insert file node (size = blocks*512, apparent = len, files = 1)
                        else:
                            insert other node (0/0/0)
            send batch to reducer
```

In the single-reducer design, the reducer itself does the `read_dir` work for one directory at a
time and readers handle the rest; or the reducer only inserts batches produced by readers. Keep
readers as the only `read_dir` callers for simplicity, and let the reducer block on `results`.

**Ordering:** depth-first is not required for correctness. Use a FIFO queue for better breadth-first
progress (more directories opened early → better estimate). Upstream uses DFS; either works. Choose
FIFO for progress and cache locality.

### 4.3 Metadata semantics

| Kind | `size` (allocated) | `apparent` | `files` |
|---|---|---|---|
| Directory | subtree sum | subtree sum | subtree count |
| Regular file | `st_blocks * 512` | `st_size` | 1 |
| Hard link (2nd+) | 0 | 0 | 1 |
| Symlink | 0 | 0 | 0 |
| Other (fifo/socket/device) | 0 | 0 | 0 |

- Use `symlink_metadata`/`lstat` everywhere; never `metadata` (which follows).
- On macOS, `st_blocks` is in 512-byte units like Linux.
- Sparse files: allocated < apparent; both shown.
- APFS clones: separate inodes; counted independently (documented).
- Symlinks and special files are inserted so they appear in the tree and can be selected, but they
  contribute 0 bytes and 0 files. This matches upstream: not following a link means its target’s
  bytes are not attributed here, and the link’s own inode overhead is negligible.
- Cloud-only (macOS): detect evicted iCloud entries via `st_flags & SF_DATALESS` where available (or
  `getattrlist` with `ATTR_CMN_FLAGS`). If detected, do not descend and record a skip. v1 can ship
  without this and add it in Phase 1 if macOS testing shows evicted iCloud files.
- Trust `st_blocks` for allocated size; some filesystems legitimately report 0. Do not substitute
  `st_size`; document the behavior.

### 4.4 Hard links

- Keep `HashSet<(u64, u64)>` in the reducer for `nlink > 1` files only.
- First occurrence contributes bytes; later occurrences contribute 0 bytes but `files += 1`.
- This matches “count bytes once, count files per link”.
- The set can grow large on systems with many hardlinks; it is bounded by distinct hardlinked
  inodes, not total files. Acceptable.

### 4.5 Errors

```rust
pub struct ScanError { pub path: PathBuf, pub message: String }
pub struct ErrorSummary { pub count: u64, pub sample: Vec<ScanError> } // sample <= 100
```

- Permission denied, I/O errors, non-UTF-8 names, cross-device skips (as info, not error?), and
  vanished entries.
- Cross-device is not an error; it is a skip. Record a count of skipped mounts, show in details.
- Totals are labeled partial if `count > 0`.
- Errors are shown in a modal; paths are full and copyable.

### 4.6 Progress estimate

Track per-depth counters:

```text
opened[d]   = directories at depth d fully read
waiting[d]  = directories at depth d queued but not opened
active      = directories currently being read
```

Estimate remaining directories:

```text
avg_children[d] = opened_children[d] / max(opened[d], 1)
remaining = active
for d in depths:
    remaining += waiting[d] * (1 + avg_children[d] * expansion_factor)
```

A simpler and more honest estimate:

```text
known = opened + active + waiting
percent = opened / known            // capped at 99 until reduce
```

This jumps when new directories are discovered but never goes backwards. Upstream’s depth-weighted
version is better but more code. **Decision:** start with the simple version; if it looks bad on a
real scan, add depth weighting in Phase 1. Show “Scanning… N folders, M files” prominently so the
percentage is secondary.

Progress fields:

```rust
pub struct ScanProgress {
    pub dirs_done: u64,
    pub dirs_queued: u64,
    pub files: u64,
    pub bytes: u64,
    pub errors: u64,
    pub elapsed: Duration,
    pub current: Option<String>,
    pub percent: Option<u8>,   // None if unknown
    pub phase: ScanPhase,      // Walking, Reducing, Done, Cancelled, Failed
}
```

The UI reads this via `Arc` on every tick; no allocation in the hot path except the current path.

### 4.7 Root handling

- Expand `~`, resolve relative paths against cwd, reject non-directories and symlinks.
- Canonicalize? `std::fs::canonicalize` resolves symlinks and requires existence; it changes the
  displayed path. Use `absolute()` + lexical normalization, and keep the user’s spelling for display.
- Reject the root `/`? No — allow it, but warn; marking/deleting `/` is blocked by the root rule.
- If the saved path is missing, fall back to `$HOME` and show a message.
- `DISKTREE_ROOT` overrides the saved path but not an explicit CLI argument.

---

## 5. Treemap

### 5.1 Inputs and outputs

```rust
pub struct LayoutInput<'a> {
    pub area: Rect,          // terminal cells
    pub nodes: &'a [TileNode], // sorted desc by weight, includes nested children with depth
    pub depth: u8,           // 1..=3
    pub cell_aspect: f32,    // 2.0 default
}

pub struct Tile {
    pub id: NodeId,
    pub rect: Rect,
    pub depth: u8,
    pub is_aggregate: bool,
}

pub struct Layout { pub tiles: Vec<Tile> }
```

- Layout runs on a copy of the preview tree; it does not query the index.
- The preview already includes nested children up to the depth and budget, so layout is a pure
  function of `(area, nodes, depth)`.

### 5.2 Squarified algorithm

Implement the standard Bruls et al. algorithm with these adjustments:

1. **Work in square units.** Convert the area to `(w, h * cell_aspect)`. All math in f32.
2. **Sort** nodes descending by weight; stable tie-break by name for determinism.
3. **Row layout:** lay a row along the *shorter* side of the free rect. Add items while the worst
   aspect ratio improves; finalize when it worsens. Concretely: a free area that is wider than tall
   grows a **column** on its left and shrinks in width; one that is taller than wide grows a **band**
   across its top and shrinks in height.
   > Getting this backwards (laying the row along the longer side) still produces a gap-free
   > treemap, so it is easy to miss — but every tile degenerates into a full-width or full-height
   > bar and the map reads as stacked stripes. `wide_areas_start_with_a_column_not_a_full_width_bar`
   > guards the orientation.
4. **Zero/negative weights:** skip nodes with weight 0 (they get no tile) but keep them in the list
   for the aggregate count. If all weights are 0, fall back to equal areas.
5. **Min tile size:** after computing a row, if a tile would be smaller than 2×1 cells, merge it into
   the aggregate for that parent instead of drawing an unreadable sliver. This is a post-pass: walk
   the tiles, and for any below the threshold, remove and add to the parent’s aggregate area. Do not
   re-layout repeatedly; one pass is enough.
6. **Nested:** for each directory tile with `depth < requested`, recurse into its children with its
   rect (inside the two-row header, inset by one column on each side and one row at the bottom).
   Stop when the rect is too small for the header plus a readable body.
7. **Aggregate:** if a directory has more children than the preview includes, add an aggregate tile
   with the remainder’s totals and a hatch style.

**Determinism:** sort by `(weight desc, name asc, id asc)`. Never iterate a `HashMap` for layout.

### 5.3 Fractional to integer cells

Do not round each tile independently; that creates gaps/overlaps. Instead:

- Compute fractional edges in square units.
- Convert both axes by rounding the **shared edge** rather than each tile's size:
  ```text
  x0 = round(x) ; x1 = round(x + w)
  y0 = round(y / aspect) ; y1 = round((y + h) / aspect)
  ```
  Neighbours derive the same edge from the same expression, so `prev.x1 == next.x0` and
  `prev.y1 == next.y0` hold without any running-sum bookkeeping.
- Clamp to the area; ensure `x1 > x0` and `y1 > y0` (minimum 1 cell) for tiles that survive.
- After conversion, tiles may be 0-width due to rounding; merge them into the aggregate.

### 5.4 Flat cards

Tiles are drawn as flat, solid cards with a thin highlight along their top edge rather than as
nested box frames. Rendering order:

1. **Ownership:** every cell is owned by the last (deepest) tile that covers it, so a child paints
   over the container that holds it. Nothing is drawn outside the cell's owner.
2. **Fills:** for each tile, fill its rect with the tile's color. Containers are darkened toward the
   background so the cards they hold read as the foreground; the selected tile is blended toward the
   accent.
3. **Surface:** every cell a tile owns is painted with the surface behind it first — the parent
   container's fill, or the map canvas for top-level tiles. The card is then painted on top. This
   is what keeps gutters and trim rows from punching terminal-background holes through a container.
4. **Gutters:** side-by-side tiles at the same depth leave one cell of breathing room at the left
   tile's right edge, painted with that surface, so neighbours never merge into one block. Stacked
   cards need no gutter: each card's trim row already separates it from the card above.
5. **Trim:** the card's first row carries a lower-eighth block (`▁`, `_` in ASCII mode) in a lighter
   tint of the fill. Selected tiles use the accent for the trim and marked tiles use amber.
6. **Nesting:** a container reserves a two-row header (trim and name) plus one row of breathing
   room, and insets its children by one column on each side and one row at the bottom, so a child
   card never touches its parent's edge. A child counts as nested only when it is inside the
   parent's rect on *both* axes — testing one axis makes unrelated tiles to the right of a narrow
   tile look like its children.
7. **Text:** labels are drawn after every fill, parent-first. The name is bold on the row below the
   trim with the active metric right-aligned on the same row when it fits, followed by one dimmed
   `category · N files` line for leaves. Clip with `unicode-width`; never overwrite a cell that
   another tile owns.
8. **Selection** never depends on color alone: the selected tile is brightened, its trim turns
   accent-colored, and its name is bold.

ASCII mode replaces the trim glyph with `_`.

### 5.5 Camera (zoom/pan)

```rust
pub struct Camera { pub zoom: f32, pub pan: (f32, f32) } // pan in square units
```

- `world = (screen - center) / zoom + pan + center` for hit testing.
- `screen = (world - pan - center) * zoom + center` for drawing.
- Clamp pan so the map cannot be dragged entirely off-screen.
- Zoom range 1.0–8.0; `0` resets.
- When zoomed, cull tiles whose rects do not intersect the viewport.
- Text is not scaled; tiles that become large show more labels (optional P1).

### 5.6 Hit testing and spatial navigation

- Hit test: iterate tiles in reverse draw order (deepest/last drawn first) and return the first whose
  rect contains the point. Aggregate tiles return their aggregate id (non-markable).
- Spatial nav: from the selected tile’s center, consider candidates in the direction of the key.
  Score = primary distance + 2 × perpendicular distance; choose the minimum. Prefer candidates at
  the same depth, then ancestors/descendants if none.
- If no candidate, keep the selection (do not wrap), and flash a subtle message? No — silent is
  better.

### 5.7 Labeling

- Row 0 of a card is the trim line; the label row is the row below it.
- Row 1: bold name, truncated with `…`, with the metric right-aligned (`N MB`, `N files`) when the
  card is at least `name + metric + 5` cells wide. One cell of padding on each side when width ≥ 8.
- Row 2: `category · N files`, dimmed toward the fill, if the tile has no children, is at least 3
  rows tall and 10 cells wide.
- Marked: prepend `✓ ` to the name; tiles without room simply omit the marker.
- Aggregate: `▒ N more` as the name, with `not markable` as the second line.
- Text color: luminance-based black/white. Selected tiles are brightened and get an accent trim.

### 5.8 Rendering performance

- Layout is O(n log n) for the sort plus O(n) for squarify; n ≤ 240.
- Cache the layout keyed by `(area, generation, current_dir, metric, depth, hidden, filter, sort)`.
- Invalidate on resize, navigation, metric, depth, hidden, filter, or removal.
- Do not query SQLite during draw; the app fetches `MapPreview` and `DirView` before drawing.
- Redraw only when dirty or on a progress tick (10 Hz while scanning).

---

## 6. UI state machine

### 6.1 App state

```rust
pub struct App {
    pub options: Options,
    pub state: PersistentState,
    pub snapshot: Option<Snapshot>,
    pub current: NodeId,
    pub selection: Selection,
    pub dir_view: Option<DirView>,
    pub preview: Option<MapPreview>,
    pub layout: Option<Layout>,
    pub marks: Marks,
    pub focus: Focus,
    pub screen: Screen,          // Browse, Review, Confirm, Help, Errors, PathInput, Options
    pub filter: Option<String>,
    pub input: Option<InputState>,
    pub history: History,
    pub message: Option<Message>,
    pub scan: Option<ScanHandle>,
    pub removal: Option<RemovalHandle>,
    pub dirty: bool,
}

pub enum Focus { Map, List, Sidebar, Breadcrumb }
pub enum Screen { Browse, Review, Confirm, Help, Errors, PathInput, Options, TooSmall }
```

### 6.2 Update loop

```text
loop:
    if event::poll(50ms)?:
        match event::read()?:
            Key(k)      => app.update(Action::Key(k))
            Mouse(m)    => app.update(Action::Mouse(m))
            Resize(w,h) => app.update(Action::Resize(w,h))
            Paste(s)    => app.update(Action::Paste(s))
    app.tick()                 // drain worker events, update progress
    if app.dirty:
        terminal.draw(|f| ui::draw(f, &mut app))?
        app.dirty = false
```

- `App::update` returns `Vec<Effect>`; effects start workers, save state, copy to clipboard, quit.
- Workers send `WorkerEvent` over a channel; `tick` drains non-blockingly.
- Never block the UI thread on a query > ~100 ms; if a query is slow, run it on a worker and show a
  loading state. v1 can query synchronously with a spinner because queries are bounded.

### 6.3 Effects

```rust
pub enum Effect {
    StartScan { path: PathBuf, options: ScanOptions },
    CancelScan,
    LoadDir { dir: NodeId, offset: usize },
    LoadPreview { dir: NodeId },
    SaveState,
    Trash(Vec<Mark>),
    PermanentDelete(Vec<Mark>),
    EmptyTrash,
    CopyPath(PathBuf),
    Quit,
}
```

### 6.4 Worker events

```rust
pub enum WorkerEvent {
    ScanProgress(ScanProgress),
    ScanDone(Box<ScanResult>),      // index handle + snapshot
    ScanFailed(String),
    ScanCancelled,
    RemovalProgress(RemovalProgress),
    RemovalDone(RemovalResult),
    RemovalFailed(String),
    QueryDone(Box<QueryResult>),
}
```

- `ScanResult` transfers ownership of the index connection to the UI thread. This is the key
  synchronization point: the reducer stops writing before the UI reads.
- If a scan is cancelled or fails, the old index remains usable.

### 6.5 Queries and caching

- On navigation: query `DirView` (page) and `MapPreview`; store both; invalidate layout.
- On selection change: no query (selection is a `Node` already in the view).
- On filter change: debounce 150 ms, then query page 0 and preview; reset scroll.
- On metric/sort change: re-query with the same filter; invalidate layout.
- On removal: remove subtrees from the index, update ancestors, refresh current view and disk space.

---

## 7. Removal

### 7.1 Plan

```rust
pub struct RemovalPlan {
    pub mode: RemovalMode,          // Trash | Permanent | EmptyTrash
    pub items: Vec<RemovalItem>,    // validated, non-overlapping
    pub total_size: u64,
    pub total_files: u64,
}

pub struct RemovalItem {
    pub node_id: NodeId,
    pub path: PathBuf,
    pub identity: Identity,         // dev, ino, size, mtime, nanos, kind
}
```

### 7.2 Validation (before any action)

For each item:

1. `lstat(path)`; must exist and match `identity` (dev, ino, size, mtime sec/nsec, kind).
2. If kind is directory, confirm it is not a symlink (`lstat` kind).
3. Walk ancestors from the scan root to the item’s parent; each must be a directory, not a symlink,
   and on the same device as the root. Compare dev/ino with the index if stored; if not stored for
   ancestors, at least confirm `lstat` is a directory and not a symlink.
4. Reject if the item is the root, outside the root, or overlapping another item (parent/child).
5. For permanent deletion, reject if any item’s device differs from the root device.

If any check fails: abort the whole plan, show “Selection changed since scan. Rescan before
removing.” Do not partially delete.

### 7.3 Trash

- Use `trash::delete(path)` per item (or `delete_all`).
- `trash` returns an error if the file is on a different filesystem than the home trash; the
  Freedesktop spec supports a per-filesystem `.Trash-$uid` at the mount root. The crate handles this
  on Linux; if it fails, report the error (do not fall back to permanent).
- On success, update the index: remove the subtree, recompute ancestor totals.
- Trash does not free space; refresh `statvfs` and show the same free space (or a note).

### 7.4 Permanent deletion

Implement with `rustix`:

```text
delete_tree(parent_fd, name, expected_dev):
    fd = openat(parent_fd, name, O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
    st = fstat(fd)
    if st.dev != expected_dev: error
    entries = readdir(fd) into a Vec (fully read before unlinking)
    for entry in entries:
        est = fstatat(fd, entry, AT_SYMLINK_NOFOLLOW)
        if est is dir:
            delete_tree(fd, entry, expected_dev)
        else:
            unlinkat(fd, entry, 0)     // never AT_REMOVEDIR for non-dirs
    unlinkat(parent_fd, name, AT_REMOVEDIR)
```

- Never follow symlinks (`O_NOFOLLOW`, `AT_SYMLINK_NOFOLLOW`).
- Never cross devices: compare `st_dev` to the root device at every directory.
- Read the directory fully before unlinking (POSIX leaves `readdir` behavior unspecified when the
  directory is modified).
- Report files/bytes; unmeasured entries (stat failures) are counted separately.
- Parallelism: on SSD, delete independent subtrees with a small thread pool (2–4); on rotational
  media, single-threaded. Detect rotational via `/sys/block/<dev>/queue/rotational` on Linux; default
  to single-threaded if unknown. **v1:** single-threaded for simplicity; add parallelism in Phase 5
  if throughput is insufficient.
- Progress: send `(files_done, bytes_done, current)` every ~50 ms.

### 7.5 Empty Trash

- Linux: `trash::os_limited::list()` → filter to the current user’s trash → `purge_all(items)`.
  - This empties all trash folders the user can see, matching “Empty Trash.”
  - Show the count first; confirm with typed `EMPTY`.
- macOS: `osascript -e 'tell application "Finder" to empty trash'` is the pragmatic path; the `trash`
  crate’s `os_limited` may not support purge on macOS. Wrap in `Command` with no shell.
- If the platform path fails, show the error; never fall back to permanent deletion of the scan
  index.

### 7.6 Index update after removal

- `remove_subtree(id)`: delete the node and all descendants with `parent` chain; simplest is a
  recursive CTE:
  ```sql
  WITH RECURSIVE sub(id) AS (
    SELECT id FROM nodes WHERE id = ?
    UNION ALL SELECT n.id FROM nodes n JOIN sub ON n.parent = sub.id
  ) DELETE FROM nodes WHERE id IN (SELECT id FROM sub);
  ```
  For large subtrees this is slow but acceptable; alternatively store a `path` prefix or use
  `parent` indexes and iterate. Benchmark.
- Recompute ancestor totals: subtract the removed item’s totals from each ancestor up to the root
  with prepared updates.
- If the current directory was removed, navigate to its parent.
- If the selection was removed, select the nearest sibling.

### 7.7 Stale index

- After removal, the index matches the filesystem for the removed subtrees.
- External changes (another process) can still make the index stale. There is no watcher in v1;
  `r` rescans. Document this.
- On validation failure, refuse and suggest rescan; do not attempt a partial delete.

---

## 8. State and config

### 8.1 Paths

| File | Linux | macOS |
|---|---|---|
| State | `$XDG_STATE_HOME/disktree-tui/state.json` (default `~/.local/state/...`) | `~/Library/Application Support/disktree-tui/state.json` |
| Config | `$XDG_CONFIG_HOME/disktree-tui/config.toml` (default `~/.config/...`) | `~/Library/Application Support/disktree-tui/config.toml` |
| Cache | `$XDG_CACHE_HOME/disktree-tui/` | `~/Library/Caches/disktree-tui/` |

- Use `directories::ProjectDirs` for the base paths.
- `DISKTREE_STATE` overrides the state file path exactly (a file, not a directory).
- `DISKTREE_ROOT` overrides the initial root.
- Create directories with `0700`; state/config files `0600` (they contain paths, not secrets, but
  least privilege is cheap).

### 8.2 State JSON

```json
{
  "version": 2,
  "last_path": "/home/yli/projects",
  "metric": "disk",
  "hidden": true,
  "depth": 2,
  "sort": "metric",
  "reverse": false,
  "theme": "disktree",
  "color_mode": "size",
  "view": "map",
  "sidebar_width": 36,
  "mouse": true,
  "cell_aspect": 2.0,
  "legend": true
}
```

- Atomic save: write `state.json.tmp` in the same directory, `fsync`, `rename`.
- Unknown fields ignored; missing fields defaulted.
- Corrupt state: rename to `state.json.bad`, start with defaults, show a message.
- Save on quit and after significant changes (debounced 1 s) so a crash loses little.

### 8.3 Config TOML

```toml
[scan]
threads = 0            # 0 = available_parallelism
follow_mounts = false
exclude = ["*.tmp"]    # P2

[ui]
theme = "disktree"
sidebar_width = 36
mouse = true
ascii = false
no_color = false
cell_aspect = 2.0
depth = 2
legend = true

[removal]
default = "trash"      # trash | permanent
confirm_trash = false
```

- CLI overrides config; config overrides defaults.
- Invalid values: warn and use the default; do not fail to start.
- `--config <path>` for testing.

---

## 9. CLI

```text
disktree-tui [PATH] [OPTIONS]

Arguments:
  [PATH]  Directory to scan (default: saved path, $DISKTREE_ROOT, or $HOME)

Options:
  -m, --metric <disk|apparent|files>   Initial metric
  -d, --depth <1|2|3>                  Initial map depth
      --hidden                         Show dot-prefixed entries (default)
      --no-hidden                      Hide dot-prefixed entries
  -t, --threads <N>                    Scanner reader threads (0 = auto)
      --theme <name>                   Theme (default: disktree)
      --no-color                       Disable color (also NO_COLOR)
      --ascii                          ASCII-only UI
      --no-mouse                       Disable mouse capture
      --config <path>                  Config file
      --state <path>                   State file (also DISKTREE_STATE)
      --scan-only                      Print totals/errors, no UI
      --version
  -h, --help
```

- `--scan-only` is a debugging and scripting aid; it prints allocated/apparent/files and the first
  errors, then exits.
- Path argument with `~` is expanded; relative paths resolved against cwd.
- Exit codes: 0 success, 1 error, 2 usage error, 130 SIGINT.

---

## 10. Error handling and logging

- **User-facing errors** go to modals/toasts with actionable text and the OS error.
- **Internal errors** use `anyhow` with context; the UI shows a short message and logs the chain to
  `$XDG_STATE_HOME/disktree-tui/disktree.log` (rotated at 1 MiB, keep 1).
- **Panics:** install a hook that restores the terminal, writes a crash report (message, location,
  backtrace if `RUST_BACKTRACE`), and exits 1.
- **Signals:** handle `SIGINT`/`SIGTERM` by setting a quit flag; the event loop exits cleanly. Use
  `signal-hook` or `crossterm`’s event for Ctrl+C (raw mode delivers it as a key). For SIGTERM, a
  `signal-hook` flag checked on tick.
- **No `unwrap` in UI paths.** Scanner workers may `expect` on channel invariants; document why.
- **Temp DB cleanup** on drop; also clean stale dirs on startup.

---

## 11. Testing strategy (technical)

### 11.1 Fixtures

Build fixture trees programmatically with `tempfile`:

```rust
fn fixture() -> TempDir {
    // dirs: a/b/c, empty, unreadable (chmod 000)
    // files: small, sparse (set_len + seek write), hardlink pair, symlink, fifo
    // names: utf8, non-utf8 (unix OsStr from bytes), long name
}
```

- Use `#[cfg(unix)]` for non-UTF-8 and permissions.
- Restore permissions before `TempDir` drop (otherwise cleanup fails).
- Trash tests set `XDG_DATA_HOME` to a temp dir and run serially (`serial_test` or a mutex).

### 11.2 Property tests

- **Treemap:** for random weights and areas, assert:
  - every tile is inside the area;
  - tiles do not overlap (except shared borders);
  - total tile area ≤ area and ≥ area − slack;
  - deterministic output for the same input;
  - every tile has width ≥ 1 and height ≥ 1;
  - hit testing returns the tile whose rect contains the point.
- **Marks:** for random path sets, assert no ancestor/descendant pair remains marked.

### 11.3 Snapshot tests

- `ratatui::backend::TestBackend` + `insta`.
- Snapshots at 80×24, 120×40, 200×60, and 59×19 (too small).
- Scenarios: empty, scanning, populated map, list, review, permanent confirm, help, errors, filter,
  no-color, ASCII.
- Snapshots are reviewed and committed; CI fails on unreviewed changes.

### 11.4 PTY tests

- `portable-pty` spawns the binary in a pty of a fixed size.
- `vt100` parses output; assert the title/breadcrumb appears, send keys, assert navigation, quit,
  and that the terminal is restored (no alternate screen at exit).
- Keep these few and fast; they catch lifecycle bugs snapshots cannot.

### 11.5 Benchmarks

- `criterion` benches for scan (100k synthetic), layout (240 tiles), query (page/preview).
- Memory: run a scan of 1M entries in a test binary and record RSS via `/proc/self/status` (Linux)
  or `mach_task_basic_info` (macOS); assert below a generous ceiling in CI (optional).

---

## 12. Risks specific to the architecture

| Risk | Mitigation |
|---|---|
| Reducer is a bottleneck (single writer) | Batched inserts, prepared statements, explicit ids, `synchronous=OFF`; benchmark; add a second writer only if measured |
| SQLite `OFFSET` slow on huge dirs | Bounded windows + keyset pagination fallback |
| Unicode filter function slow | Debounce, limit to large dirs, optional normalized column |
| Reverse-id reduction memory | `pending` holds only frontier directories; benchmark 1M entries |
| Treemap ownership grid cost | Grid is `w*h` (≤ 200×60 = 12k cells); negligible |
| Gutter/canvas paint cost | Two full passes over the map area per frame; no allocation |
| Camera + text clipping bugs | Property tests for hit testing; snapshot tests |
| Trash crate behavior differences | Integration tests with temp XDG; clear errors; no silent fallback |
| Signal handling on macOS | `signal-hook` flag; PTY test; manual QA |
| Non-UTF-8 paths | Skip + count; document; BLOB later |

---

## 13. Open technical questions

1. **Reducer ownership handoff:** move the `Connection` from the reducer to the UI thread on
   completion (simplest, no locking) vs. wrap in `Arc<Mutex<Connection>>`. Recommendation: move it;
   the reducer stops before the UI starts querying. Confirm with a spike.
2. **Preview query shape:** recursive CTE vs. iterative per-level queries. Recommendation: iterative
   (bounded, predictable, easy to cap at 240).
3. **Filter implementation:** Rust scalar function vs. `LIKE` for ASCII + fallback. Recommendation:
   scalar function; benchmark.
4. **Category computation:** at insert time (per node, path unknown until parent) vs. after reduction
   (walk paths). Recommendation: compute for files at insert from name/extension; compute for
   directories after reduction by walking up to 3 ancestors. Or compute lazily for the visible page
   and preview only. Confirm the cost.
5. **Permanent deletion parallelism:** single-threaded v1 vs. SSD parallel. Recommendation:
   single-threaded v1; measure.
6. **Cloud-only detection:** required for v1 or P1? Recommendation: P1; macOS users with iCloud Drive
   will notice, but the scan should not hang.
