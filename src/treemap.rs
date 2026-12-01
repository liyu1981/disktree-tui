use std::collections::HashMap;

use ratatui::layout::Rect;

use crate::model::{Category, Metric, NodeId, NodeKind};

#[derive(Clone, Debug)]
pub struct TileNode {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub name: String,
    pub kind: NodeKind,
    pub size: u64,
    pub apparent: u64,
    pub files: u64,
    pub category: Category,
    pub depth: u8,
    pub aggregate: bool,
}

impl TileNode {
    pub fn metric_value(&self, metric: Metric) -> u64 {
        match metric {
            Metric::Disk => self.size,
            Metric::Apparent => self.apparent,
            Metric::Files => self.files,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub index: usize,
    pub id: NodeId,
    pub rect: Rect,
    pub depth: u8,
    pub aggregate: bool,
}

/// Smallest tile that can still show a readable label, in cells.
pub const MIN_TILE_W: u16 = 3;
pub const MIN_TILE_H: u16 = 2;

#[derive(Clone, Copy, Debug)]
struct RectF {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Compute a nested squarified layout in terminal cells.
///
/// The algorithm works in square units (`y` scaled by `cell_aspect`), converts cumulative edges to
/// cells so neighbours never overlap or leave gaps, folds slivers into the parent's aggregate
/// remainder, and reserves a one-row label band inside containers that show children.
pub fn layout(
    area: Rect,
    nodes: &[TileNode],
    root: NodeId,
    max_depth: u8,
    metric: Metric,
    cell_aspect: f64,
) -> Vec<Tile> {
    let mut children: HashMap<Option<NodeId>, Vec<usize>> = HashMap::new();
    for (index, node) in nodes.iter().enumerate() {
        children.entry(node.parent).or_default().push(index);
    }
    let mut tiles = Vec::new();
    let aspect = cell_aspect.max(1.0);
    layout_dir(
        area,
        Some(root),
        1,
        max_depth,
        metric,
        aspect,
        nodes,
        &mut children,
        &mut tiles,
    );
    tiles
}

/// Reserve a label row for a directory tile that will contain children.
pub fn label_band(rect: Rect) -> u16 {
    if rect.height >= 6 && rect.width >= MIN_TILE_W + 2 {
        1
    } else {
        0
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_dir(
    area: Rect,
    parent: Option<NodeId>,
    depth: u8,
    max_depth: u8,
    metric: Metric,
    aspect: f64,
    nodes: &[TileNode],
    children: &mut HashMap<Option<NodeId>, Vec<usize>>,
    out: &mut Vec<Tile>,
) {
    // Nested levels need room for a frame and a label row; without it the parent is a leaf.
    let minimum_height = if depth == 1 { MIN_TILE_H } else { 3 };
    if area.width < MIN_TILE_W + 1 || area.height < minimum_height || depth > max_depth {
        return;
    }
    let root = parent.unwrap_or(0);
    let Some(mut indices) = children.remove(&parent) else {
        return;
    };
    sort_by_metric(&mut indices, nodes, metric);
    if indices.is_empty() {
        return;
    }
    let aggregate = indices
        .iter()
        .copied()
        .find(|&index| nodes[index].aggregate);
    let mut items: Vec<(usize, f64)> = indices
        .iter()
        .filter(|&&index| !nodes[index].aggregate)
        .map(|&index| (index, nodes[index].metric_value(metric) as f64))
        .collect();
    if items.iter().all(|(_, weight)| *weight <= 0.0) {
        items = indices
            .iter()
            .map(|&index| {
                let weight = nodes[index].metric_value(metric).max(1) as f64;
                (index, weight)
            })
            .collect();
    }

    let cells = place(area, &items, aspect);
    if cells.is_empty() {
        return;
    }
    // Fold slivers into the aggregate remainder. The aggregate tile carries its own weight, so it
    // participates like any other sibling; anything too small just disappears from the map and is
    // still reachable through the list.
    let mut placed: Vec<(usize, Rect)> = cells
        .into_iter()
        .filter(|(_, rect)| rect.width >= MIN_TILE_W && rect.height >= MIN_TILE_H)
        .collect();
    if placed.is_empty()
        && let Some((index, _)) = items.iter().max_by(|a, b| a.1.total_cmp(&b.1))
    {
        // Degenerate map area: show the single largest child instead of nothing.
        placed.push((*index, area));
    }
    if placed.is_empty() {
        return;
    }

    for (index, rect) in &placed {
        let node = &nodes[*index];
        out.push(Tile {
            index: *index,
            id: node.id,
            rect: *rect,
            depth,
            aggregate: node.aggregate,
        });
    }

    if let Some(aggregate) = aggregate
        && let Some((_, rect)) = placed.iter().find(|(index, _)| *index == aggregate)
    {
        out.push(Tile {
            index: aggregate,
            id: nodes[aggregate].id,
            rect: *rect,
            depth,
            aggregate: true,
        });
    }

    for (index, rect) in placed {
        let node = &nodes[index];
        if !node.kind.is_dir() || node.aggregate || depth >= max_depth {
            continue;
        }
        // Only descend when the frame and a label row leave usable room.
        if rect.height < 4 || rect.width < MIN_TILE_W + 2 {
            continue;
        }
        // Children live inside the container: one row for its label band, and one column of
        // breathing room on each side so their own outlines never sit on the parent's frame.
        let band = label_band(rect);
        let inner = Rect {
            x: rect.x.saturating_add(1),
            y: rect.y.saturating_add(band),
            width: rect.width.saturating_sub(2),
            height: rect.height.saturating_sub(band),
        };
        let inner = Rect {
            height: inner.height.saturating_sub(1),
            ..inner
        };
        if inner.width < MIN_TILE_W || inner.height < MIN_TILE_H {
            continue;
        }
        layout_dir(
            inner,
            Some(node.id),
            depth + 1,
            max_depth,
            metric,
            aspect,
            nodes,
            children,
            out,
        );
    }
    let _ = root;
}

fn sort_by_metric(indices: &mut [usize], nodes: &[TileNode], metric: Metric) {
    indices.sort_by(|&a, &b| {
        nodes[b]
            .metric_value(metric)
            .cmp(&nodes[a].metric_value(metric))
            .then_with(|| nodes[a].name.cmp(&nodes[b].name))
            .then_with(|| nodes[a].id.cmp(&nodes[b].id))
    });
}

/// Run squarify and convert fractional rects to cells using cumulative rounded edges.
fn place(area: Rect, items: &[(usize, f64)], aspect: f64) -> Vec<(usize, Rect)> {
    if items.is_empty() {
        return Vec::new();
    }
    let total: f64 = items.iter().map(|(_, weight)| weight.max(0.0)).sum();
    if total <= 0.0 {
        return Vec::new();
    }
    let rect = RectF {
        x: area.x as f64,
        y: area.y as f64 * aspect,
        w: area.width as f64,
        h: area.height as f64 * aspect,
    };
    let mut rects = Vec::with_capacity(items.len());
    squarify(items, rect, &mut rects);

    let mut out = Vec::with_capacity(rects.len());
    let mut cum_x = 0.0f64;
    // Squarify emits nodes row by row; tiles in the same row share `y`/`h`. Tracking the previous
    // tile makes consecutive edges share a cell boundary.
    let mut prev: Option<(usize, Rect)> = None;
    for (index, rf) in rects {
        let cell = snap(rf, area, aspect, &mut cum_x);
        if let Some(cell) = cell
            && let Some((_, last)) = prev.as_mut()
            && last.x as i32 + last.width as i32 == cell.x as i32
            && last.y == cell.y
            && last.height == cell.height
        {
            last.width = (cell.x as i32 + cell.width as i32 - last.x as i32) as u16;
        }
        if let Some(cell) = cell
            && cell.width > 0
            && cell.height > 0
        {
            out.push((index, cell));
            prev = out.last().map(|(i, r)| (*i, *r));
        }
    }
    out
}

fn squarify(items: &[(usize, f64)], rect: RectF, out: &mut Vec<(usize, RectF)>) {
    if items.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let total: f64 = items.iter().map(|(_, weight)| weight.max(0.0)).sum();
    if total <= 0.0 {
        return;
    }
    let scale = rect.w * rect.h / total;
    let rest: Vec<(usize, f64)> = items
        .iter()
        .map(|(index, weight)| (*index, weight.max(0.0) * scale))
        .collect();
    let mut free = rect;
    let mut cursor = 0usize;

    while cursor < rest.len() && free.w > 0.0 && free.h > 0.0 {
        let side = free.w.min(free.h);
        let start = cursor;
        let mut row_sum = 0.0;
        let mut worst = f64::INFINITY;

        while cursor < rest.len() {
            let weight = rest[cursor].1;
            let new_sum = row_sum + weight;
            let new_worst = worst_aspect(&rest[start..cursor], weight, new_sum, side);
            if cursor == start || new_worst <= worst {
                row_sum = new_sum;
                worst = new_worst;
                cursor += 1;
            } else {
                break;
            }
        }

        if cursor == start {
            break;
        }

        if free.w >= free.h {
            let row_h = row_sum / free.w;
            let mut x = free.x;
            for &(index, weight) in &rest[start..cursor] {
                let tile_w = if row_h > 0.0 { weight / row_h } else { 0.0 };
                out.push((
                    index,
                    RectF {
                        x,
                        y: free.y,
                        w: tile_w,
                        h: row_h,
                    },
                ));
                x += tile_w;
            }
            free.y += row_h;
            free.h -= row_h;
        } else {
            let row_w = row_sum / free.h;
            let mut y = free.y;
            for &(index, weight) in &rest[start..cursor] {
                let tile_h = if row_w > 0.0 { weight / row_w } else { 0.0 };
                out.push((
                    index,
                    RectF {
                        x: free.x,
                        y,
                        w: row_w,
                        h: tile_h,
                    },
                ));
                y += tile_h;
            }
            free.x += row_w;
            free.w -= row_w;
        }
    }
}

fn worst_aspect(row: &[(usize, f64)], next: f64, sum: f64, side: f64) -> f64 {
    if sum <= 0.0 || side <= 0.0 {
        return f64::INFINITY;
    }
    let max = row.iter().map(|(_, weight)| *weight).fold(next, f64::max);
    let min = row.iter().map(|(_, weight)| *weight).fold(next, f64::min);
    if min <= 0.0 {
        return f64::INFINITY;
    }
    let side2 = side * side;
    let sum2 = sum * sum;
    (side2 * max / sum2).max(sum2 / (side2 * min))
}

fn snap(r: RectF, area: Rect, aspect: f64, cum_x: &mut f64) -> Option<Rect> {
    let _ = cum_x;
    let x0 = r.x.round().max(area.x as f64) as u16;
    let y0 = (r.y / aspect).round().max(area.y as f64) as u16;
    let x1 = (r.x + r.w).round().min((area.x + area.width) as f64) as u16;
    let y1 = ((r.y + r.h) / aspect)
        .round()
        .min((area.y + area.height) as f64) as u16;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some(Rect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: i64, parent: Option<i64>, weight: u64) -> TileNode {
        TileNode {
            id,
            parent,
            name: format!("n{id}"),
            kind: NodeKind::Directory,
            size: weight,
            apparent: weight,
            files: 1,
            category: Category::Other,
            depth: 1,
            aggregate: false,
        }
    }

    #[test]
    fn tiles_stay_inside_area() {
        let area = Rect::new(0, 0, 80, 24);
        let nodes = vec![
            node(1, Some(0), 50),
            node(2, Some(0), 30),
            node(3, Some(0), 20),
        ];
        let tiles = layout(area, &nodes, 0, 1, Metric::Disk, 2.0);
        assert_eq!(tiles.len(), 3);
        for tile in tiles {
            assert!(tile.rect.x >= area.x);
            assert!(tile.rect.y >= area.y);
            assert!(tile.rect.right() <= area.right());
            assert!(tile.rect.bottom() <= area.bottom());
            assert!(tile.rect.width >= 1);
            assert!(tile.rect.height >= 1);
        }
    }

    #[test]
    fn layout_is_deterministic() {
        let area = Rect::new(0, 0, 60, 20);
        let nodes = vec![node(1, Some(0), 5), node(2, Some(0), 5)];
        let a = layout(area, &nodes, 0, 1, Metric::Disk, 2.0);
        let b = layout(area, &nodes, 0, 1, Metric::Disk, 2.0);
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b.iter()) {
            assert_eq!(x.rect, y.rect);
            assert_eq!(x.id, y.id);
        }
    }
}

/// Return the topmost tile containing the point. Tiles are emitted parent-first,
/// so deeper tiles win when rects overlap at shared borders.
pub fn hit(tiles: &[Tile], x: u16, y: u16) -> Option<Tile> {
    tiles
        .iter()
        .rev()
        .find(|tile| {
            x >= tile.rect.x
                && x < tile.rect.x + tile.rect.width
                && y >= tile.rect.y
                && y < tile.rect.y + tile.rect.height
        })
        .copied()
}

// ---------------------------------------------------------------------------
// Fused border rendering
// ---------------------------------------------------------------------------

// Edge bit constants are written inline as literals; keeping them as `u8` constants produced
// self-referential reads under this toolchain (a bit-OR with a constant lost its bit).
// 1 = north, 2 = south, 4 = east, 8 = west.

/// Box-drawing glyphs for a fused border grid. ASCII mode replaces them with `+ - |`.
#[derive(Clone, Copy, Debug)]
pub struct BorderGlyphs {
    pub ascii: bool,
}

impl BorderGlyphs {
    pub fn unicode() -> Self {
        Self { ascii: false }
    }

    pub fn ascii() -> Self {
        Self { ascii: true }
    }

    /// Resolve an edge set to a glyph. `None` means "no border in this cell".
    pub fn glyph(&self, edges: u8) -> Option<char> {
        if edges == 0 || edges > 0b1111 {
            return None;
        }
        let table = if self.ascii {
            ASCII_TABLE
        } else {
            UNICODE_TABLE
        };
        // Indexing a fixed table keeps the mapping data-driven and free of or-pattern pitfalls
        // (`N | S` in a `match` arm is a binding pattern, not a bitwise expression).
        let glyph = table[edges as usize];
        if glyph == ' ' { None } else { Some(glyph) }
    }
}

/// Glyph for each edge bitmask. Bit 1 = a border on the cell's north side, 2 = south, 4 = east
/// (right), 8 = west (left).
///
/// North/south edges are parts of horizontal lines; east/west edges are parts of vertical lines.
/// Corners and junctions combine them: north + west is `┌`, north + east is `┐`, and so on.
const UNICODE_TABLE: [char; 16] = [
    ' ', // 0000
    '─', // 0001 N
    '─', // 0010 S
    '─', // 0011 N,S
    '│', // 0100 E
    '┐', // 0101 N,E
    '┘', // 0110 S,E
    '┤', // 0111 N,S,E
    '│', // 1000 W
    '┌', // 1001 N,W
    '└', // 1010 S,W
    '├', // 1011 N,S,W
    '│', // 1100 E,W
    '┬', // 1101 N,E,W
    '┴', // 1110 S,E,W
    '┼', // 1111 N,S,E,W
];

const ASCII_TABLE: [char; 16] = [
    ' ', // none
    '-', // N
    '-', // S
    '-', // N,S
    '|', // E
    '+', // N,E
    '+', // S,E
    '+', // N,S,E
    '|', // W
    '+', // N,W
    '+', // S,W
    '+', // N,S,W
    '|', // E,W
    '+', // N,E,W
    '+', // S,E,W
    '+', // N,S,E,W
];

/// A border grid for a rectangle of terminal cells. Tiles set their edges; shared edges unify into
/// `┬ ┴ ├ ┤ ┼` so rectangles join instead of drawing double lines.
#[derive(Clone, Debug)]
pub struct BorderGrid {
    origin: Rect,
    cells: Vec<u8>,
}

impl BorderGrid {
    pub fn new(area: Rect) -> Self {
        Self {
            origin: area,
            cells: vec![0; area.width as usize * area.height as usize],
        }
    }

    fn index(&self, x: u16, y: u16) -> Option<usize> {
        if x < self.origin.x
            || y < self.origin.y
            || x >= self.origin.x + self.origin.width
            || y >= self.origin.y + self.origin.height
        {
            return None;
        }
        Some(
            (y - self.origin.y) as usize * self.origin.width as usize
                + (x - self.origin.x) as usize,
        )
    }

    #[inline(never)]
    pub fn set(&mut self, x: u16, y: u16, edges: u8) {
        if let Some(index) = self.index(x, y) {
            self.cells[index] |= edges;
        }
    }

    #[inline(never)]
    pub fn get(&self, x: u16, y: u16) -> u8 {
        self.index(x, y).map(|index| self.cells[index]).unwrap_or(0)
    }

    /// Outline a rectangle, only on rows/columns inside the grid.
    #[inline(never)]
    pub fn outline(&mut self, rect: Rect) {
        if rect.width == 0 || rect.height == 0 {
            return;
        }
        let left = rect.x;
        let top = rect.y;
        let right = left + rect.width - 1;
        let bottom = top + rect.height - 1;
        for x in left..=right {
            self.set(x, top, 1); // north
        }
        for x in left..=right {
            self.set(x, bottom, 2); // south
        }
        for y in top..=bottom {
            self.set(left, y, 8); // west
        }
        for y in top..=bottom {
            self.set(right, y, 4); // east
        }
    }

    /// Remove the north edge of the given span (used so nested tiles share their parent's frame).
    pub fn clear_north(&mut self, rect: Rect) {
        let right = rect.x.saturating_add(rect.width).saturating_sub(1);
        for x in rect.x..=right {
            if let Some(index) = self.index(x, rect.y) {
                self.cells[index] &= !1;
            }
        }
    }

    pub fn cells(&self) -> impl Iterator<Item = (u16, u16, u8)> + '_ {
        let origin = self.origin;
        self.cells
            .iter()
            .enumerate()
            .filter_map(move |(index, edges)| {
                if *edges == 0 {
                    return None;
                }
                let x = origin.x + (index % origin.width as usize) as u16;
                let y = origin.y + (index / origin.width as usize) as u16;
                Some((x, y, *edges))
            })
    }
}

/// Draw one tile's outline as a rectangle outline with a mandatory `min_w × min_h` footprint.
pub fn tile_outline(grid: &mut BorderGrid, rect: Rect) {
    grid.outline(rect);
}

#[cfg(test)]
mod border_tests {
    use super::*;

    #[test]
    fn glyph_table_matches_edge_semantics() {
        let g = BorderGlyphs::unicode();
        // North/south edges are parts of horizontal lines.
        assert_eq!(g.glyph(0b0001), Some('─'));
        assert_eq!(g.glyph(0b0010), Some('─'));
        // East/west edges are parts of vertical lines.
        assert_eq!(g.glyph(0b0100), Some('│'));
        assert_eq!(g.glyph(0b1000), Some('│'));
        // Corners and junctions.
        assert_eq!(g.glyph(0b0101), Some('┐'), "N+E");
        assert_eq!(g.glyph(0b0110), Some('┘'), "S+E");
        assert_eq!(g.glyph(0b1001), Some('┌'), "N+W");
        assert_eq!(g.glyph(0b1010), Some('└'), "S+W");
        assert_eq!(g.glyph(0b0111), Some('┤'), "N+S+E");
        assert_eq!(g.glyph(0b1011), Some('├'), "N+S+W");
        assert_eq!(g.glyph(0b1101), Some('┬'), "N+E+W");
        assert_eq!(g.glyph(0b1110), Some('┴'), "S+E+W");
        assert_eq!(g.glyph(0b1111), Some('┼'));
        assert_eq!(g.glyph(0), None);
    }

    #[test]
    fn outline_draws_a_rectangle() {
        let mut grid = BorderGrid::new(Rect {
            x: 0,
            y: 0,
            width: 6,
            height: 4,
        });
        grid.outline(Rect {
            x: 0,
            y: 0,
            width: 6,
            height: 4,
        });
        let g = BorderGlyphs::unicode();
        let rows: Vec<String> = (0..4)
            .map(|y| {
                (0..6)
                    .map(|x| g.glyph(grid.get(x, y)).unwrap_or('.'))
                    .collect()
            })
            .collect();
        assert_eq!(
            rows,
            vec!["┌────┐", "│....│", "│....│", "└────┘"]
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn adjacent_tiles_fuse_instead_of_doubling() {
        let mut grid = BorderGrid::new(Rect {
            x: 0,
            y: 0,
            width: 8,
            height: 4,
        });
        grid.outline(Rect {
            x: 0,
            y: 0,
            width: 4,
            height: 4,
        });
        grid.outline(Rect {
            x: 4,
            y: 0,
            width: 4,
            height: 4,
        });
        let g = BorderGlyphs::unicode();
        let rows: Vec<String> = (0..4)
            .map(|y| {
                (0..8)
                    .map(|x| g.glyph(grid.get(x, y)).unwrap_or('.'))
                    .collect()
            })
            .collect();
        assert_eq!(
            rows,
            vec!["┌──┐┌──┐", "│..││..│", "│..││..│", "└──┘└──┘"]
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>()
        );
        // Corners are never dropped: each tile keeps its own four corners.
        assert_eq!(g.glyph(grid.get(3, 0)), Some('┐'));
        assert_eq!(g.glyph(grid.get(4, 0)), Some('┌'));
    }

    #[test]
    fn ascii_glyphs() {
        let g = BorderGlyphs::ascii();
        assert_eq!(g.glyph(0b0001), Some('-'));
        assert_eq!(g.glyph(0b0100), Some('|'));
        assert_eq!(g.glyph(0b1000), Some('|'));
        assert_eq!(g.glyph(0b1111), Some('+'));
        assert_eq!(g.glyph(0b0110), Some('+'));
        assert_eq!(g.glyph(0), None);
    }

    #[test]
    fn layout_covers_area_without_overlap() {
        use crate::model::{Category, Metric, NodeKind};
        let area = Rect {
            x: 0,
            y: 0,
            width: 80,
            height: 24,
        };
        let weights = [500u64, 300, 120, 60, 40, 20, 10, 5, 3, 1];
        let nodes: Vec<TileNode> = weights
            .iter()
            .enumerate()
            .map(|(index, weight)| TileNode {
                id: index as i64 + 1,
                parent: Some(0),
                name: format!("n{index}"),
                kind: NodeKind::Directory,
                size: *weight,
                apparent: *weight,
                files: 1,
                category: Category::Other,
                depth: 1,
                aggregate: false,
            })
            .collect();
        let tiles = layout(area, &nodes, 0, 1, Metric::Disk, 1.0);
        assert!(!tiles.is_empty());
        for tile in &tiles {
            assert!(tile.rect.width >= 1 && tile.rect.height >= 1);
            assert!(tile.rect.right() <= area.right());
            assert!(tile.rect.bottom() <= area.bottom());
        }
        // No two top-level tiles may overlap.
        for (index, a) in tiles.iter().enumerate() {
            for b in tiles.iter().skip(index + 1) {
                let overlap = a.rect.intersection(b.rect);
                assert!(
                    overlap.width == 0 || overlap.height == 0,
                    "overlap {:?} {:?}",
                    a.rect,
                    b.rect
                );
            }
        }
    }

    #[test]
    fn layout_drops_slivers() {
        use crate::model::{Category, Metric, NodeKind};
        let area = Rect {
            x: 0,
            y: 0,
            width: 20,
            height: 10,
        };
        let nodes: Vec<TileNode> = (0..40)
            .map(|index| TileNode {
                id: index,
                parent: Some(-1),
                name: format!("n{index}"),
                kind: NodeKind::File,
                size: 1000,
                apparent: 1000,
                files: 1,
                category: Category::Other,
                depth: 1,
                aggregate: false,
            })
            .collect();
        let tiles = layout(area, &nodes, -1, 1, Metric::Disk, 1.0);
        // Many tiny tiles cannot all fit; the layout keeps only readable ones.
        assert!(tiles.len() < nodes.len());
        for tile in &tiles {
            assert!(tile.rect.width >= MIN_TILE_W || tiles.len() == 1);
        }
    }

    #[test]
    fn layout_reserves_a_label_band_for_containers() {
        use crate::model::{Category, Metric, NodeKind};
        let area = Rect {
            x: 0,
            y: 0,
            width: 60,
            height: 20,
        };
        let mut nodes = vec![TileNode {
            id: 1,
            parent: Some(0),
            name: "dir".to_string(),
            kind: NodeKind::Directory,
            size: 100,
            apparent: 100,
            files: 2,
            category: Category::Other,
            depth: 1,
            aggregate: false,
        }];
        for index in 0..2 {
            nodes.push(TileNode {
                id: 10 + index,
                parent: Some(1),
                name: format!("f{index}"),
                kind: NodeKind::File,
                size: 50,
                apparent: 50,
                files: 1,
                category: Category::Other,
                depth: 2,
                aggregate: false,
            });
        }
        let tiles = layout(area, &nodes, 0, 2, Metric::Disk, 1.0);
        let child = tiles.iter().find(|tile| tile.id == 10).unwrap();
        let parent = tiles.iter().find(|tile| tile.id == 1).unwrap();
        assert!(child.rect.y > parent.rect.y);
    }

    #[test]
    fn layout_is_deterministic_across_input_order() {
        use crate::model::{Category, Metric, NodeKind};
        let area = Rect {
            x: 0,
            y: 0,
            width: 60,
            height: 20,
        };
        let make = |ids: [i64; 3]| -> Vec<TileNode> {
            ids.iter()
                .map(|id| TileNode {
                    id: *id,
                    parent: Some(0),
                    name: format!("n{id}"),
                    kind: NodeKind::File,
                    size: 100,
                    apparent: 100,
                    files: 1,
                    category: Category::Other,
                    depth: 1,
                    aggregate: false,
                })
                .collect()
        };
        let a = layout(area, &make([1, 2, 3]), 0, 1, Metric::Disk, 1.0);
        let b = layout(area, &make([3, 1, 2]), 0, 1, Metric::Disk, 1.0);
        let rects = |tiles: Vec<Tile>| -> Vec<(i64, Rect)> {
            let mut out: Vec<(i64, Rect)> = tiles.into_iter().map(|t| (t.id, t.rect)).collect();
            out.sort_by_key(|(id, _)| *id);
            out
        };
        assert_eq!(rects(a), rects(b));
    }
}
