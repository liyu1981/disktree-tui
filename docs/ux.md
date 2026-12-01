# UX specification — disktree-tui

**Status:** draft  
**Related:** [`PLAN.md`](PLAN.md), [`architecture.md`](architecture.md), [`research.md`](research.md)

This document defines the terminal interface: layout, visual language, navigation, keymap, mouse
behavior, and the removal flows. It is intentionally concrete so implementation and tests can be
written against it.

---

## 1. Principles

1. **The map is the hero, but the list is always a valid fallback.**
   A terminal cannot always render a readable treemap (tiny window, deep nesting, many tiny files).
   The list view must be complete and pleasant on its own.
2. **Keyboard first, mouse additive.**
   Every action is reachable without a mouse. Mouse actions mirror keyboard actions; no mouse-only
   feature.
3. **Review before removal, always.**
   Marking is reversible and never deletes. Removal requires a review screen with full paths and a
   separate confirmation. Permanent deletion and Empty Trash are distinct, typed confirmations.
4. **No color-only meaning.**
   Marked items have a `✓` badge and “MARKED” label; aggregate tiles have a hatch and “N more”;
   selection has a border and bold title. Color is reinforcement, not the only signal.
5. **Instant, stable layout.**
   No animated transitions. The map should not jump around while scanning, resizing, or selecting.
6. **Respect the terminal.**
   Truecolor when available; 256/16/no-color fallbacks; Unicode with ASCII fallback; no Nerd Font
   requirement; restore the terminal on every exit path.

---

## 2. Screen layout

### 2.1 Regions

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ A. Top bar: app name, breadcrumb/path, totals, metric, hidden/depth/filter    │
├──────────────────────────────────────────────────────────────────────────────┤
│ B. Context line: metric tabs, legend, active filter, scan status              │
├───────────────────────────────────────────────┬──────────────────────────────┤
│ C. Map (treemap) or List                      │ D. Sidebar                   │
│                                               │    - Contents / Details /    │
│                                               │      Review                  │
│                                               │    - Disk space (fixed)      │
├───────────────────────────────────────────────┴──────────────────────────────┤
│ E. Status bar: mode, hints, message/toast                                    │
└──────────────────────────────────────────────────────────────────────────────┘
```

- **A. Top bar** is 2 lines at wide sizes, 1 line at narrow sizes. It is not a decorative title bar;
  it carries the path and the primary controls.
- **B. Context line** holds the metric tabs, size legend, hidden/depth indicators, and filter chip.
  It collapses when height is tight.
- **C. Main pane** is either the treemap or the list (toggle with `Tab` focus or `v`), or both at wide
  sizes (map on top, list in sidebar). At wide sizes, the sidebar contains the list; at narrow sizes,
  the list can take the main pane.
- **D. Sidebar** is a page stack: Contents → Details → Review. In wide layouts the Contents page
  carries a compact selection summary at the top. Disk space is pinned to the bottom.
- **E. Status bar** is one line: mode, context hints, message. At narrow widths, only the message and
  a compact mode indicator.

### 2.2 Wide layout (≥ 110 columns, ≥ 28 rows)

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

Notes:

- The sidebar width is 34–40 columns; default 36. It can be resized with `[`/`]` (P1) or config.
- The map gets the remaining width; the list lives in the sidebar when the current folder is selected.
- The map legend is a single row of colored squares + size labels.
- The status bar hints are contextual: map focus, list focus, review, etc.

### 2.3 Medium layout (90–109 columns)

- Sidebar width 30–34.
- Top bar 1–2 lines; hide the app name if space is tight.
- Legend may wrap to two rows or collapse to `1M 10M 100M 1G 4G 10G+`.
- Details sidebar hides “largest child” and “modified” if height is tight.

### 2.4 Narrow layout (60–89 columns, ≥ 20 rows)

```text
┌ disktree-tui ─────────────────────────────────────────────┐
│ /home/yli › projects › disktree-tui        12.4 GB · 48k  │
│ [disk] [apparent] [files]  H:off  d:2  /filter…          │
├───────────────────────────────────────────────────────────┤
│  ┌───────────────────────┬──────────────────────┐         │
│  │ node_modules          │ target               │         │
│  │ 4.2 GB                │ 2.1 GB               │         │
│  ├───────────────────────┼──────────────────────┤         │
│  │ .git 1.1 GB           │ src 800 MB           │         │
│  └───────────────────────┴──────────────────────┘         │
│                                                           │
├───────────────────────────────────────────────────────────┤
│ READY  128G free  ↑↓ select  Enter open  Space mark  ?    │
└───────────────────────────────────────────────────────────┘
```

- Sidebar is hidden by default; `Tab`/`i` opens it as a right-side overlay (or full-screen page).
- `v` toggles Map/List in the main pane.
- Review and Help are full-screen.
- Disk space moves to the status line.
- Legend hides below 24 rows; the map still works.

### 2.5 Minimal layout (< 60 columns or < 20 rows)

Show a centered message:

```text
disktree-tui needs at least 60×20.
Current: 48×17. Resize the terminal or press q to quit.
```

Do not crash or draw a broken layout. If the user resizes larger, restore the previous screen.

---

## 3. Visual design

### 3.1 Palette

Default `disktree` dark theme (truecolor):

| Token | Hex | ANSI fallback | Use |
|---|---|---|---|
| `bg` | `#070708` | black | App background |
| `panel` | `#101012` | bright black | Sidebar/panels |
| `panel_alt` | `#141416` | bright black | Status/disk panel |
| `line` | `#29292d` | bright black | Borders/dividers |
| `text` | `#ededf0` | white | Primary text |
| `muted` | `#85858f` | bright black | Secondary text |
| `accent` | `#65f193` | green | Focus, active tab, scan accent |
| `accent_dim` | `#327d57` | green | Accent borders/inactive |
| `amber` | `#ffd36c` | yellow | Marked, warnings |
| `danger` | `#ff6b6b` | red | Permanent deletion, errors |
| `info` | `#72a4b6` | cyan | Documents/info |
| `selection_bg` | `#1b2a20` | green/black | Selected row background |

Themes: `ansi` (use terminal palette), `light` (dark text on light background), `mono` (no color,
patterns only). Theme files are TOML; unknown keys warn.

### 3.2 Size colors

The map is colored by size by default, using a log scale:

| Stop | Bytes | Hex |
|---|---|---|
| 1 MB | 1 MiB | `#3b4252` |
| 10 MB | 10 MiB | `#4c5fb8` |
| 100 MB | 100 MiB | `#2fb59a` |
| 1 GB | 1 GiB | `#9cc13f` |
| 4 GB | 4 GiB | `#e8a23a` |
| 10 GB+ | 10 GiB | `#e5484d` |

Interpolate in sRGB between stops; below 1 MB use the first stop. Add a small per-name/depth shift
(±6) to distinguish adjacent tiles, as upstream does. For the `files` metric, color by file count
using analogous stops (1, 10, 100, 1k, 10k, 100k files) or reuse size stops with a “files” legend.

### 3.3 Category colors (kind mode)

When color mode is `kind` (`c` cycles size/kind), use the upstream categories:

| Category | Hex | Detection examples |
|---|---|---|
| Code | `#477de0` | `*.ts(x)`, `*.js(x)`, `*.rs`, `*.py`, `*.go`, `*.rb`, `*.swift`, `src/`, `code/`, `github/` |
| Git | `#e65883` | `.git/` |
| Caches | `#e9b64d` | `.cache/`, `caches/`, `node_modules/`, `pkg/mod/` |
| Builds | `#43cda1` | `target/`, `target-*/`, `build/`, `dist/`, `DerivedData/` |
| Toolchains | `#9ecb4e` | `.cargo/`, `.rustup/`, `toolchains/`, `Xcode/`, `Android/`, `.bun/`, `.npm/` |
| Agent data | `#e38b51` | `.codex/`, `.claude/`, `.cursor/`, `sessions/` |
| Media | `#aa6ee5` | video/audio/image extensions; `Pictures/`, `Movies/`, `Music/` |
| Documents | `#72a4b6` | `pdf/doc/docx/txt/md/pages/xls(x)`; `Documents/` |
| Synced | `#42b9c6` | `Dropbox/`, `OneDrive/`, `iCloud/`, `Mobile Documents/` |
| Other | `#626d81` | fallback |

Specific descendants take precedence over broad ancestors (`.git` wins over `work`). The rules are
path/extension based and configurable later; v1 ports the upstream regexes.

### 3.4 Treemap tiles

Tile states:

| State | Fill | Border | Text | Extra |
|---|---|---|---|---|
| Normal | Size color at low alpha / dark tint | 1-cell size color, dim | Name, size | — |
| Hover (mouse) | Slightly brighter | Brighter | Name, size | Cursor pointer if terminal supports |
| Selected | Slightly brighter | Accent (`#65f193`), 2 cells if possible | Bold name | `▶` or border emphasis |
| Marked | Amber tint | Amber | Amber-tinted name | `✓` + “MARKED” badge if space |
| Marked + selected | Amber tint | Accent outer, amber inner | Bold | `✓` |
| Aggregate | Muted hatch (`▒`) | Muted dashed | “N more items” | Not markable |
| Dimmed | Not used | — | — | Keep readability; do not fade whole map |

- Tile labels:
  - Name on the first text row, left-aligned, truncated with `…`.
  - Size on the next row if height ≥ 3 and width ≥ 8.
  - If the tile is very large (≥ 18×6), show a small category label and file count too.
  - If the tile is tiny (< 8×3), draw only the fill/border; selection/details still work.
- Borders are fused: shared edges use `┬`, `┴`, `├`, `┤`, `┼`; outer corners use `┌┐└┘`. Do not draw
  double lines for adjacent tiles.
- Marked tiles may use a diagonal hatch (`╱`) if the terminal supports it; otherwise a `▒` fill.
  Hatching must not obscure text; draw it only in the background.
- Selected tile border is drawn after all fills/borders so it is never overwritten by a child.
- Text contrast: compute luminance; use near-black text on light fills, near-white on dark fills.
- If a tile is too small for text, it still participates in hit testing and selection; the sidebar
  shows its details.

### 3.5 List rows

```text
▸ node_modules                         4.2 GB   ████████████████░░░░  41.2%
  target                               2.1 GB   ████████░░░░░░░░░░░░  20.6%
✓ .git                                 1.1 GB   ████░░░░░░░░░░░░░░░░  10.8%
  src                                  800 MB   ███░░░░░░░░░░░░░░░░░   7.8%
```

- Left marker: `▸` directory, `·` file, `✓` marked, `▒` aggregate (not in list).
- Name: primary text; selected row uses accent + bold; marked row uses amber + `✓`.
- Size: right-aligned in a fixed column; uses active metric (size/apparent/files).
- Bar: proportional to the parent’s metric; use fractional blocks (`█▉▊▋▌▍▎▏`) or a simple `█`/`░`
  bar. Bar color uses size color; marked rows use amber.
- Percentage optional at wide widths.
- Filter matches are highlighted (bold or accent) in the name.
- Directory rows are not forced first; sort by the active metric by default (upstream sorts by
  metric). `s` cycles size/name/modified/files; `S` reverses. (Add “directories first” as a P2
  option.)

### 3.6 Panels and borders

- Every container is a rounded frame (`╭╮╰╯`) with its label set into the top border, the way the
  iocraft reference draws a titled box.
- Structural panels (map, list, sidebar) use `accent_dim` for the frame and `accent` for the
  section word in the label (`MAP`, `LIST`); the detail after the `·` stays muted. The sidebar's
  three pages are its label: ` Contents · Details · Disk ` sits in the border, the active page in
  accent, and each page name is clickable.
- Header controls are real controls: metric tabs on the right of the title row (`Disk`,
  `Apparent`, `Files`, active one filled) and the filter field on the breadcrumb row (placeholder,
  live text with a block cursor, or the applied query with `✕`).
- Floating dialogs keep the same shape but are filled with `panel` and take a role color:
  `accent` for review/help/report, `amber` while removing, `danger` for permanent deletion.
- Sidebar sections are separated by a single line, not nested boxes.
- Avoid heavy chrome; the map should dominate.
- The top bar is not a box; it is a two-line header with a bottom divider.

### 3.7 Typography and truncation

- Use the terminal’s monospace font; no font dependency.
- Use `unicode-width` for width; truncate with `…` (or `...` in ASCII mode).
- Path display:
  - Breadcrumbs show the last segments; middle segments collapse to `…` if they do not fit.
  - Details show the full path wrapped over multiple lines, with a subtle continuation marker.
  - Never truncate the full path in the Review screen; wrap it.
- Numbers use binary units (`1.0 GB`, `128 MB`) with one decimal for values ≥ 10? Use a consistent
  formatter: `1.0 GB`, `128 MB`, `4.2 GB`; bytes as `123 B`; counts with thousands separators.
- Dates: local time, `YYYY-MM-DD` in details; `YYYY-MM-DD HH:MM` in tooltips if space.

### 3.8 Legends

- Size legend: colored squares + labels `1M 10M 100M 1G 4G 10G+`.
- Kind legend (kind mode): category color + label, wrapping to 2 rows; hide below 24 rows.
- The legend is explanatory, not interactive (P1: click a legend bucket to filter? Not needed).
- Aggregate tile legend: `▒ N more items` in the map, plus a note in the status bar when selected.

### 3.9 Focus and selection indicators

- Focused item: accent trim on its tile, brightened fill, and a bold name.
- Selected list row: `selection_bg` row background, accent size, bold name.
- Sidebar details reflect the selection.
- Hover (mouse): brighter border; no hover state on keyboard-only.
- Active metric tab: accent underline/background; inactive muted.
- Filter active: a chip `filter: foo` with `×` hint (`Esc` clears).
- Marks active: amber count chip in the status bar/sidebar footer.

---

## 4. Navigation model

### 4.1 Focus

Focus cycles with `Tab`/`Shift+Tab` through visible panes:

- Wide: Map → List (sidebar) → Sidebar actions → Breadcrumb → Map.
- Narrow: Map/List → Sidebar overlay (if open) → Map/List.

The focused pane is indicated by its border. Actions apply to the focused pane’s selection.

### 4.2 Selection

- There is one **selection** node shared by map, list, and sidebar. Selecting a tile highlights the
  corresponding list row (if visible) and vice versa.
- The **current** node is the directory being browsed; the selection may be a child, a descendant
  tile, or the current node itself.
- When the selection is the current node, the sidebar shows **Contents** (with a compact selection
  summary at the top in wide layouts).
- When the selection is another node, the sidebar shows **Details**; `Esc`/Back returns to Contents.
- When entering a directory, the current node changes, the selection becomes the new current node,
  the map/list reload, and history is pushed.
- When going up, select the child we came from (nice touch), or the parent if unknown.

### 4.3 Movement

- **Map:** arrow keys / `hjkl` move spatially to the nearest tile in that direction. Prefer tiles
  within the same parent/depth; use center distance + perpendicular penalty. If no tile exists in
  that direction, stay put (or move to the nearest edge tile).
- **List:** arrow keys / `j/k` move linearly; `g`/`G` top/bottom; `PgUp/PgDn` page; `Ctrl+U/D` half
  page; `Home`/`End`.
- **Sidebar:** `j/k` scroll; `Tab` focuses actions; `Enter` activates; `Esc` backs out of Details.
- **Breadcrumb:** `Alt+Left`/`Alt+Right` history; `Backspace` parent; click a crumb; `…` opens a
  popup of hidden segments.

### 4.4 Entering and leaving directories

- `Enter` on a directory: enter it. On a file: show details (no external open).
- Double-click a tile/row: enter if directory; select if file.
- Click a selected directory again: enter (matches upstream).
- `Backspace`, `Alt+Left`, `-`: go to parent. If at the scan root, no-op with a message.
- `Alt+Right`: forward in history; disabled at the end.
- Breadcrumb click: navigate to that ancestor; if the path is outside the current scan (e.g., after
  a rescan from a subdirectory), start a new scan for that path.
- `Esc`: if a modal/filter/review is open, close it; else return selection to the current node; else
  no-op.

### 4.5 History

- Keep a bounded history (e.g., 100 entries) of visited directories within the scan.
- Entering a directory pushes; going up pushes the parent; clicking a breadcrumb pushes.
- `Alt+Left`/`Alt+Right` move through history; a new navigation truncates forward history.
- History is per scan; a rescan clears it.
- State persistence saves only the last path, not the full history (v1).

### 4.6 Breadcrumbs

- Format: `/ › home › yli › projects › disktree-tui`.
- If the full path does not fit:
  - Keep the root, the first segment after root, the last two segments, and the current segment;
  - Collapse the middle into `…` with a popup listing the hidden full paths;
  - The current segment is not a link (or is a no-op).
- Mouse: click a segment to navigate; click `…` to open the popup; click outside to close.
- Keyboard: `Alt+Left/Right` history; `Backspace` parent; `b` focuses breadcrumbs (optional).

---

## 5. Keymap

`mod` means `Ctrl` on Linux/macOS terminals (not `Cmd`; terminals do not receive Cmd reliably).
Keys are case-sensitive where noted. Vim-style alternatives are shown in parentheses.

### 5.1 Global

| Key | Action |
|---|---|
| `q`, `Ctrl+C` | Quit. If marks exist, ask “Quit with N marks?”; if removal is running, show “removal in progress” and ignore. |
| `?`, `F1` | Help overlay. |
| `Esc` | Close topmost modal/filter/review; else return selection to current; else no-op. While scanning, cancel scan (with a brief “scan cancelled” message). |
| `r`, `Ctrl+R` | Rescan the current root. |
| `p`, `Ctrl+L` | Edit the scan path. |
| `Tab` / `Shift+Tab` | Cycle focus. |
| `m` | Cycle metric: Disk size → Apparent → Files. |
| `H` | Toggle dot-prefixed entries (shown by default; they hold real data). |
| `1` / `2` / `3` | Map depth 1/2/3. |
| `s` / `S` | Cycle sort / reverse sort. |
| `/` | Filter names (live, across all direct children). |
| `y` | Copy the selected path via OSC 52 (fallback message if unsupported). |
| `O` | View options (hidden, depth, theme, color mode, Empty Trash, help, quit). |
| `R` | Review marked items (disabled if none). |
| `U` | Clear all marks (confirm if many? no; show toast). |
| `t` | Toggle sidebar (wide: collapse/expand; narrow: overlay). |
| `v` | Toggle main pane Map/List (narrow/medium). |
| `c` | Cycle color mode: size / kind (P1). |
| `g` / `G` | First / last item in the focused list. |
| `PgUp` / `PgDn` | Page up/down in the focused list. |
| `Ctrl+U` / `Ctrl+D` | Half-page up/down. |
| `+` / `=` / `-` / `_` | Zoom map in/out. |
| `0` | Fit map (reset zoom/pan). |
| `Shift+←/→/↑/↓` | Pan map when zoomed. |
| `Space` | Toggle mark on the selection (or hovered tile if mouse is over the map). |
| `u` | Unmark the selection. |

### 5.2 Map focus

| Key | Action |
|---|---|
| `←`/`h`, `→`/`l`, `↑`/`k`, `↓`/`j` | Spatial selection. |
| `Enter` | Enter selected directory; if file, show details. |
| `Backspace`, `Alt+Left`, `-` | Parent directory. |
| `Alt+Right` | History forward. |
| `Space` | Mark/unmark. |
| `+`/`-`/`0` | Zoom in/out/fit. |
| `Shift+arrows` | Pan. |
| Mouse click | Select; click again/double-click enters. |
| Right click | Context menu. |
| Wheel | Scroll/zoom? In map: `Ctrl+wheel` zooms; plain wheel scrolls the sidebar list if focused, otherwise no-op. |

### 5.3 List focus

| Key | Action |
|---|---|
| `↑`/`k`, `↓`/`j` | Move selection. |
| `Enter` | Enter directory / show file details. |
| `Backspace`, `Alt+Left`, `-` | Parent directory. |
| `Home`/`End`, `g`/`G` | First/last. |
| `PgUp`/`PgDn` | Page. |
| `Space` | Mark/unmark. |
| Mouse click | Select; double-click enters. |
| Right click | Context menu. |
| Wheel | Scroll the list. |

### 5.4 Sidebar

| Key | Action |
|---|---|
| `j`/`k`, `PgUp`/`PgDn` | Scroll sidebar content. |
| `Enter` | Activate focused action (Open/Mark/Copy/Confirm). |
| `Tab` | Move focus among actions. |
| `Esc` | Back from Details to Contents; close Review/Help. |
| Mouse click | Activate buttons/rows. |

### 5.5 Review / confirmations

| Key | Action |
|---|---|
| `Enter` | Confirm the current action (Trash, or submit typed confirmation). |
| `D` | Switch to permanent deletion (from Trash review). |
| `x`, `Delete` | Exclude the focused item from the review list. |
| `Esc` | Cancel review / go back. |
| Typed `DELETE` + `Enter` | Confirm permanent deletion. |
| Typed `EMPTY` + `Enter` | Confirm Empty Trash. |

### 5.6 Input fields (path/filter/confirm)

| Key | Action |
|---|---|
| `Enter` | Submit/apply. |
| `Esc` | Cancel/close. |
| `Ctrl+U` | Clear the input. |
| `Ctrl+W` | Delete the previous word. |
| `Home`/`End`, `←`/`→` | Cursor movement. |
| `Tab` | Path completion (P1); otherwise no-op. |
| Paste | Bracketed paste inserts the pasted text (strip newlines). |

### 5.7 Help overlay

| Key | Action |
|---|---|
| `j`/`k`, `PgUp`/`PgDn` | Scroll. |
| `?`, `Esc`, `q` | Close. |

---

## 6. Mouse map

| Gesture | Target | Action |
|---|---|---|
| Left click | Tile / list row | Select. If already selected and directory: enter. |
| Double click | Tile / list row | Enter directory; file: select + details. |
| Right click | Tile / list row | Context menu: Show details, Open folder, Mark/Unmark, Review N marked, Copy path. |
| Left click | Breadcrumb segment | Navigate. |
| Left click | `…` breadcrumb | Open hidden-segment popup. |
| Left click | Modal button | Activate. |
| Wheel up/down | List | Scroll list. |
| Wheel up/down | Map | No-op (or zoom with `Ctrl`). |
| Ctrl+wheel | Map | Zoom in/out around cursor. |
| Drag (left button) | Map, when zoomed | Pan. |
| Drag (left button) | Sidebar scrollbar (P1) | Scroll. |

Mouse capture is enabled by default; `--no-mouse` disables it. Document that Shift+drag may be
needed for terminal text selection when capture is on.

---

## 7. User flows

### 7.1 Launch and scan

```text
launch
  → read state/config/env
  → choose path: CLI arg > DISKTREE_ROOT > saved path (if exists) > $HOME > /
  → show scan progress card
  → scanner runs in background
  → success: show map + list, select root, message "Scan complete · N unreadable paths"
  → failure: show error card with path input focused, previous view retained if any
```

Scan progress card (rounded, like every other container; the bar is a treemap card on its
side — a trim row over a solid fill):

```text
╭ Scanning ───────────────────────────────────────────────────╮
│ ▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁ │
│ ██████████████████████████████░░░░░░░░░░░░░░░░░░░░░░░░░░░░░ │
│                                                             │
│  68% · 3,204 folders · 48,201 files                         │
│  12.4 GB scanned · 2 errors · 12.0s                         │
│  /home/yli/projects/disktree-tui/node_modules               │
│  Esc cancel                                                 │
╰─────────────────────────────────────────────────────────────╯
```

The filled and empty halves of the bar share the card idiom: a lighter trim line over a solid
fill (`accent` for progress, `line` for the track).

- The counter shows bytes found so far (allocated), not a fake total.
- Percent is an estimate; if unknown, show an indeterminate spinner and folder count.
- `Esc` cancels; keep the previous snapshot and show “Scan cancelled.”
- On success, the map appears with a brief “Scan complete” message; no animation.

### 7.2 Browse

```text
select tile/row
  → sidebar Details (or Contents if current)
  → map/list highlight
Enter
  → if directory: current = node; load page + preview; push history; selection = current
  → if file: details only
Backspace / Alt+Left / breadcrumb
  → parent/ancestor; load; select the child we came from if possible
```

### 7.3 Filter

- `/` opens a filter input in the context line; typing filters the list and map live (debounced ~150
  ms for large directories).
- The filter searches all direct children of the current directory, not just the visible window.
- `Enter` applies and moves focus back to the list/map; `Esc` clears and closes.
- The filter chip shows `filter: foo` with a hint `Esc clear`.
- If no matches: “No names match ‘foo’”; map shows an empty state; the aggregate tile is absent.
- Clearing restores the full list/map.

### 7.4 Mark

- `Space` toggles the selected node (or the hovered tile if the mouse is over the map).
- Marking rules:
  - The scan root cannot be marked.
  - Aggregate tiles cannot be marked; show “Aggregate tile — enter the folder or filter to mark items.”
  - If a parent is already marked, marking a child is rejected with “A parent folder is already
    marked.”
  - Marking a parent replaces/removes any marked descendants (or rejects; choose **remove
    descendants** to match upstream’s `marked.filter(!startsWith(path + "/"))` behavior). Show a
    toast: “Marked parent; N child marks removed.”
- The sidebar footer/status bar shows `N marked · 6.4 GB`.
- `U` clears all marks with a toast; `u` unmarks the selection.

### 7.5 Review and move to Trash

```text
R
  → Review modal:
      title: Move these items to Trash?
      list: full paths + sizes + total
      actions: [x] exclude, Enter confirm, D permanent, Esc back
  → Enter
      → confirmation? (Trash is recoverable; one Enter is enough)
      → removal thread: per-item trash::delete
      → progress: items, files, bytes, current path
      → success: update index, refresh view, refresh free space
      → partial: list errors, keep unremoved marks, suggest rescan
```

Review modal:

```text
┌ Review removal ─────────────────────────────────────────────┐
│ Move 3 items (6.4 GB) to Trash?                             │
│                                                             │
│ /home/yli/projects/foo/node_modules            4.2 GB       │
│ /home/yli/.cache/foo                            2.1 GB       │
│ /home/yli/tmp/big.log                            120 MB      │
│                                                             │
│ [x] Exclude focused   Enter Move to Trash   D Permanent     │
│ Esc Back                                                    │
└─────────────────────────────────────────────────────────────┘
```

- Full paths are wrapped, never truncated in Review.
- The total is the sum of marked sizes (allocated or active metric? Use allocated size for the
  removal estimate; label it “on disk”). Show file count too.
- “Moving to Trash does not free space until Trash is emptied.” Show this hint.
- `x` removes the focused item from the review list (not from marks? It should remove from both, or
  only from review? Upstream `reviewed` excludes but `marked` remains; if you go back, it may still
  be marked. Plan: exclude from both to avoid confusion, with a toast.)
- If all items are excluded, disable confirm and show “Nothing to remove.”

### 7.6 Permanent deletion

- From Review, `D` switches mode to “Permanently delete these items?”
- Warning: “This permanently removes files and cannot be undone.”
- The confirm action opens a type-to-confirm input:
  ```text
  Permanently delete 3 items (6.4 GB)?
  This cannot be undone. Type DELETE to confirm: ______
  ```
- `Enter` is disabled until the exact word `DELETE` is typed (case-sensitive; allow paste).
- On confirm, run safe permanent deletion with progress; update index; refresh.
- If any item changed since the scan, refuse with “Selection changed since scan. Rescan before
  removing.” Do not partially delete in that case.
- If a deletion fails mid-way, report per-item errors and update what succeeded; recommend rescan.

### 7.7 Empty Trash

- `O` → “Empty Trash…” or `E` opens a separate confirmation:
  ```text
  Empty the system Trash?
  This permanently removes everything in the Trash. Type EMPTY to confirm: ______
  ```
- Linux: list trash items and `purge_all`; show item count and progress.
- macOS: use Finder’s “empty trash” (osascript) or the system API; show progress/indeterminate.
- This is independent of the scan index; refresh free space after.
- Never silently fall back to permanent deletion if Empty Trash fails.

### 7.8 Errors and cancellation

- Scan errors: a warning chip in the status bar (`2 unreadable paths`); `e` opens an error list modal
  with the first 100 messages; totals are labeled “partial.”
- Removal errors: Review stays open with failed items and messages; successful items are removed
  from marks and index.
- Path errors: path input stays open; show the OS error (permission denied, not a directory, etc.).
- Cancel scan: `Esc` during scan; keep previous snapshot; message “Scan cancelled.”
- Quit during scan: confirm? Recommendation: `q` cancels scan and quits; no data loss.
- Quit during removal: ignore with “Removal in progress; please wait.” This avoids leaving a partial
  tree with a dead UI.

### 7.9 Quit

- Restore terminal (raw mode off, mouse off, alternate screen off, cursor visible, title restored).
- Save state (last path, metric, hidden, depth, sort, theme, color mode).
- If marks exist, confirm: “Quit with N marked items? Marks are not saved.” (Yes/No)
- Exit code 0 on normal quit; 1 on fatal error; 130 on SIGINT (if not handled as quit).

---

## 8. Sidebar pages

### 8.1 Contents

Shown when the selection is the current node (or nothing is selected).

```text
FOLDER CONTENTS · 42 items                    1–18 of 42
▸ node_modules                       4.2 GB  ████████████░░░░  41.2%
▸ target                             2.1 GB  ██████░░░░░░░░░░  20.6%
✓ .git                               1.1 GB  ███░░░░░░░░░░░░░  10.8%
  src                                 800 MB  ██░░░░░░░░░░░░░░   7.8%
  …
```

- Header: `FOLDER CONTENTS · N items` and the visible range.
- Rows: marker, name, size (active metric), bar, percentage (wide only).
- Scrollable; windowed query; `PgUp/PgDn` and mouse wheel.
- If empty: “This folder is empty” or “No names match ‘foo’”.
- If scanning: “Scanning…” with progress.
- Pagination is virtual (no Previous/Next buttons required); `PgUp/PgDn` and scroll work. This is a
  deliberate modernization of upstream’s 80/page buttons while preserving bounded queries.

### 8.2 Details

Shown when the selection is not the current node.

```text
SELECTION
▌ disktree-tui
/home/yli/projects/disktree-tui

2.1 GB
17.4% of scan
████████░░░░░░░░░░░░

FILES       4,201
MODIFIED    2026-11-30
KIND        Code
LARGEST     node_modules (1.2 GB)

[Open folder]  [Mark]  [Copy path]
```

- Name: large, bold, one line (truncate with `…` if needed; full path below).
- Path: wrapped, muted, selectable? (TUI text selection is terminal-level; `y` copies).
- Size: active metric, large; percent of scan; bar.
- Files, modified, kind, largest child (if directory).
- Actions: Open folder (disabled for files), Mark/Unmark, Copy path.
- `Esc`/Back returns to Contents.
- For aggregate tiles: show “Aggregate of N items” and disable Mark; explain how to inspect.

### 8.3 Review

Shown when `R` is pressed or after a removal error.

- Title: `REVIEW REMOVAL` / `EMPTY TRASH`.
- List: full paths, sizes, total, file count.
- Actions: Exclude focused, Confirm, Permanent (if Trash mode), Back.
- Progress: percent, items, files, bytes, current path.
- Errors: per-item messages; failed items remain.
- Empty Trash: no item list (or a count), typed confirmation.

### 8.4 Disk space

Pinned at the bottom of the sidebar (or status line in narrow mode).

```text
DISK SPACE
128 GB free
███████░░░ 412 GB used
412 GB used · 540 GB total
```

- Free = `f_bavail * f_frsize`; total = `f_blocks * f_frsize`; used = total − free.
- Bar color: accent/green normally; amber above 80% used; danger above 90%.
- After Trash: show “Trash not emptied; free space unchanged” if applicable.
- After permanent deletion: refresh; show freed estimate if available.
- If `statvfs` fails: show “Free space unavailable” with the error.

---

## 9. Status bar, progress, and help

### 9.1 Status bar modes

| Mode | Left | Center/right |
|---|---|---|
| `SCANNING` | Spinner + “Scanning…” | folders/files/bytes/elapsed; `Esc cancel` |
| `READY` | `READY` | context hints; message/toast |
| `LOADING` | Spinner + “Loading…” | current path; no input? (queries are fast) |
| `REVIEW` | `REVIEW · N items · 6.4 GB` | `Enter confirm  D permanent  Esc back` |
| `REMOVING` | `REMOVING · 68%` | items/files/bytes/current path |
| `ERROR` | `ERROR` | message; `e` details |

Messages are short and non-blocking. Use a toast area on the right; the last message persists until
replaced. Errors that need action open a modal (path error, removal error).

### 9.2 Progress

- Scan: progress card when no map exists; otherwise a compact progress line in the context/status
  bar, so the user can keep browsing the previous snapshot while rescanning.
- Removal: status bar + Review progress; disable other actions except `Esc`? No, removal should not
  be cancellable; allow scrolling/reading, but not new scans/deletes.
- Queries: if a directory page takes > 100 ms, show a small spinner in the sidebar header; keep the
  previous page visible.

### 9.3 Help overlay

```text
┌ Help ───────────────────────────────────────────────────────┐
│ Navigation                                                  │
│   ↑↓←→/hjkl   move selection (spatial in map)               │
│   Enter       open folder / show details                    │
│   Backspace   parent folder                                 │
│   Alt+←/→     history back/forward                          │
│   Tab         switch focus                                  │
│ View                                                        │
│   m           metric: disk / apparent / files               │
│   H           hidden files                                  │
│   1/2/3       map depth                                     │
│   s/S         sort / reverse                                │
│   /           filter                                        │
│   + - 0       zoom / fit                                    │
│ Selection                                                   │
│   Space       mark/unmark                                   │
│   R           review marked                                 │
│   U           clear marks                                   │
│ Removal                                                     │
│   Enter       confirm (in Review)                           │
│   D           permanent deletion (type DELETE)              │
│   E           empty Trash (type EMPTY)                      │
│ Mouse                                                       │
│   click       select; click again opens                     │
│   right click context menu                                  │
│   wheel       scroll; Ctrl+wheel zoom                       │
│   drag        pan map when zoomed                           │
│ ?/Esc         close help                                    │
└─────────────────────────────────────────────────────────────┘
```

- Scrollable; sections; key column aligned.
- `?` and `Esc` close; `q` also closes (does not quit while help is open).
- Include a note: “Symbolic links and other filesystems are not traversed. Hard-linked bytes are
  counted once.”

---

## 10. Responsive behavior

| Width | Sidebar | Top bar | Legend | List |
|---|---|---|---|---|
| ≥ 110 | 34–40 cols, always visible | 2 lines | Full | Sidebar |
| 90–109 | 30–34 cols | 1–2 lines | Compact/wrap | Sidebar |
| 60–89 | Hidden; `Tab` overlay | 1 line + context | Hidden below 24 rows | Main pane toggle (`v`) |
| < 60 | Hidden | Minimal | Hidden | Message “too small” |

| Height | Behavior |
|---|---|
| ≥ 30 | Full layout, sidebar scroll, legend, disk space |
| 24–29 | Hide legend; compact disk space; sidebar still usable |
| 20–23 | Hide disk space details; 1-line status; sidebar overlay |
| < 20 | “Too small” message |

- On resize, preserve the selection and scroll position where possible; clamp indices.
- Recompute map layout on resize; do not animate.
- If the sidebar is hidden and the user presses `Tab`, show it as an overlay with a border; `Esc`
  closes.
- In narrow mode, `v` toggles Map/List; the list is the safer default when the terminal is very
  small? Recommendation: keep the map if width ≥ 70; otherwise default to list. Remember the user’s
  choice in state.

---

## 11. Accessibility and fallbacks

- `NO_COLOR` / `--no-color`: use bold, reverse, and patterns; size buckets become `░▒▓█` fills or
  text labels.
- `--ascii`: use `+ - |`, `#`, `x`, `...`, `>`; no box-drawing or Unicode symbols.
- `--high-contrast`: stronger borders, avoid subtle tinted text; use white/black on solid fills.
- Do not encode state only in color:
  - marked: `✓` + “MARKED”
  - aggregate: `▒` + “N more”
  - selected: border + bold
  - directory: `▸`; file: `·`
- Keep key hints in the status bar; `?` is always available.
- Avoid flashing/spinners for users sensitive to motion; a static “Scanning…” with periodic counter
  updates is acceptable. Honor `NO_MOTION`? Not standard; provide `--no-spinner` maybe P2.
- Terminal screen readers can read the buffer; keep text labels meaningful and avoid ASCII art that
  is only decorative.

---

## 12. Terminology and copy

Use these terms consistently:

- **Disk size** — allocated blocks; what deleting roughly frees.
- **Apparent** — logical file size.
- **Files** — file count; used as a map weight.
- **Scan root** — the directory the user asked to scan.
- **Current folder** — the directory being browsed.
- **Selection** — the highlighted node.
- **Mark** — a reversible selection for removal.
- **Review** — the screen that lists marked full paths before removal.
- **Move to Trash** — recoverable removal; default.
- **Delete permanently** — irreversible; typed `DELETE`.
- **Empty Trash** — irreversible; typed `EMPTY`.
- **Aggregate** — a tile representing items not individually displayed; not markable.
- **Unreadable path** — a path the scanner could not read; totals are partial.

Messages:

- “Scan complete · 2 unreadable paths; totals exclude them.”
- “A parent folder is already marked.”
- “Aggregate tile — enter the folder or filter to mark items.”
- “Moving to Trash does not free space until Trash is emptied.”
- “Selection changed since scan. Rescan before removing.”
- “Removal in progress; please wait.”
- “No names match ‘foo’.”
- “This folder is empty.”
- “Terminal too small — resize to at least 60×20.”

---

## 13. ASCII mockups for tests

These are approximate; snapshot tests will define exact output.

### 13.1 Empty state

```text
┌ disktree-tui ──────────────────────────────────────────────┐
│ /home/yli                                                  │
│                                                            │
│            See the shape of your storage.                  │
│            Scan a folder. Find the weight. Make room.      │
│                                                            │
│            [p] choose folder   [r] scan   [?] help         │
└────────────────────────────────────────────────────────────┘
```

### 13.2 Review

```text
┌ Review removal ────────────────────────────────────────────┐
│ Move 3 items (6.4 GB) to Trash?                            │
│                                                            │
│ /home/yli/projects/foo/node_modules           4.2 GB       │
│ /home/yli/.cache/foo                           2.1 GB       │
│ /home/yli/tmp/big.log                           120 MB      │
│                                                            │
│ Moving to Trash does not free space until it is emptied.   │
│                                                            │
│ [x] Exclude   Enter Move to Trash   D Permanent   Esc Back │
└────────────────────────────────────────────────────────────┘
```

### 13.3 Permanent confirmation

```text
┌ Permanently delete? ───────────────────────────────────────┐
│ Permanently delete 3 items (6.4 GB)?                       │
│ This cannot be undone.                                     │
│                                                            │
│ Type DELETE to confirm: ______________________________      │
│                                                            │
│ Enter confirm   Esc cancel                                 │
└────────────────────────────────────────────────────────────┘
```
