use std::collections::HashMap;

use crate::model::Rect;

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
/// The algorithm works in square units (`y` scaled by `cell_aspect`), lays each row along the
/// shorter side of the free space so tiles stay close to square, converts shared edges to cells so
/// neighbours never overlap or leave gaps, folds slivers into the parent's aggregate remainder, and
/// reserves a two-row header inside containers that show children.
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

/// Rows a container reserves for its own header: the top trim line and the name row.
pub const LABEL_BAND: u16 = 2;

/// Reserve header rows for a directory tile that will contain children.
pub fn label_band(rect: Rect) -> u16 {
    if rect.width >= MIN_TILE_W + 2 && rect.height > LABEL_BAND + MIN_TILE_H {
        LABEL_BAND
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
        // Only descend when the header, the padding, and a usable body fit inside the card.
        if rect.height < LABEL_BAND + MIN_TILE_H + 2 || rect.width < MIN_TILE_W + 2 {
            continue;
        }
        // Children live inside the container: the header band, one row of breathing room under it,
        // one column on each side, and one row at the bottom, so a child card never touches its
        // parent's edge.
        let band = label_band(rect);
        let inner = Rect {
            x: rect.x.saturating_add(1),
            y: rect.y.saturating_add(band).saturating_add(1),
            width: rect.width.saturating_sub(2),
            height: rect.height.saturating_sub(band).saturating_sub(2),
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
    // Tiles emitted side by side in the same row share `y`/`h`. Merging the previous tile's width
    // when the next one starts exactly where it ended keeps shared edges on one cell boundary.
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

        // The row is laid along the *shorter* side of what is left, so the free area keeps
        // shrinking the way squarify expects: a wide area grows a column on the left, a tall one
        // grows a band across the top. Getting this backwards produces full-width bars.
        if free.w >= free.h {
            let col_w = row_sum / free.h;
            let mut y = free.y;
            for &(index, weight) in &rest[start..cursor] {
                let tile_h = if col_w > 0.0 { weight / col_w } else { 0.0 };
                out.push((
                    index,
                    RectF {
                        x: free.x,
                        y,
                        w: col_w,
                        h: tile_h,
                    },
                ));
                y += tile_h;
            }
            free.x += col_w;
            free.w -= col_w;
        } else {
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

#[cfg(test)]
mod layout_tests {
    use super::*;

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
                let overlap = a.rect.intersection(&b.rect);
                assert!(
                    overlap.map_or(true, |o| o.width == 0 || o.height == 0),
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
    fn wide_areas_start_with_a_column_not_a_full_width_bar() {
        // Regression: squarify must lay its row along the *shorter* side. Laid along the longer
        // side, every tile degenerates into a full-width band (the map reads as stacked bars).
        let area = Rect::new(0, 0, 80, 24);
        let nodes: Vec<TileNode> = [50, 20, 10, 10, 5, 5]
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
        let tiles = layout(area, &nodes, 0, 1, Metric::Disk, 2.0);
        let tile = |id: i64| tiles.iter().find(|tile| tile.id == id).unwrap();
        let first = tile(1);
        assert_eq!(first.rect.y, area.y);
        assert_eq!(
            first.rect.height, area.height,
            "the largest tile should be a full-height column"
        );
        assert!(
            first.rect.width < area.width,
            "it must not span the full width: {:?}",
            first.rect
        );
        let second = tile(2);
        assert_eq!(second.rect.y, area.y);
        assert_eq!(second.rect.x, first.rect.x + first.rect.width);
        assert!(second.rect.height < area.height);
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
