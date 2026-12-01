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

#[derive(Clone, Copy, Debug)]
pub struct Tile {
    pub index: usize,
    pub id: NodeId,
    pub rect: Rect,
    pub depth: u8,
    pub aggregate: bool,
}

#[derive(Clone, Copy, Debug)]
struct RectF {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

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
    for list in children.values_mut() {
        list.sort_by(|&a, &b| {
            nodes[b]
                .metric_value(metric)
                .cmp(&nodes[a].metric_value(metric))
                .then_with(|| nodes[a].name.cmp(&nodes[b].name))
                .then_with(|| nodes[a].id.cmp(&nodes[b].id))
        });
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
        &children,
        &mut tiles,
    );
    tiles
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
    children: &HashMap<Option<NodeId>, Vec<usize>>,
    out: &mut Vec<Tile>,
) {
    if area.width < 2 || area.height < 1 || depth > max_depth {
        return;
    }
    let Some(indices) = children.get(&parent) else {
        return;
    };
    let mut items: Vec<(usize, f64)> = indices
        .iter()
        .map(|&index| (index, nodes[index].metric_value(metric) as f64))
        .filter(|(_, weight)| *weight > 0.0)
        .collect();
    if items.is_empty() {
        items = indices.iter().map(|&index| (index, 1.0)).collect();
    }
    if items.is_empty() {
        return;
    }

    let rect = RectF {
        x: area.x as f64,
        y: area.y as f64 * aspect,
        w: area.width as f64,
        h: area.height as f64 * aspect,
    };
    let mut rects = Vec::with_capacity(items.len());
    squarify(&items, rect, &mut rects);

    for (index, rf) in rects {
        let Some(cell) = snap(rf, area, aspect) else {
            continue;
        };
        let node = &nodes[index];
        out.push(Tile {
            index,
            id: node.id,
            rect: cell,
            depth,
            aggregate: node.aggregate,
        });
        if node.kind.is_dir() && depth < max_depth {
            let inner = Rect {
                x: cell.x.saturating_add(1),
                y: cell.y.saturating_add(1),
                width: cell.width.saturating_sub(2),
                height: cell.height.saturating_sub(2),
            };
            if inner.width >= 4 && inner.height >= 2 {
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
        }
    }
}

fn squarify(items: &[(usize, f64)], rect: RectF, out: &mut Vec<(usize, RectF)>) {
    if items.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let total: f64 = items.iter().map(|(_, weight)| *weight).sum();
    if total <= 0.0 {
        return;
    }
    let scale = rect.w * rect.h / total;
    let mut rest: Vec<(usize, f64)> = items
        .iter()
        .map(|(index, weight)| (*index, weight * scale))
        .collect();
    let mut free = rect;

    while !rest.is_empty() && free.w > 0.0 && free.h > 0.0 {
        let side = free.w.min(free.h);
        let mut row: Vec<(usize, f64)> = Vec::new();
        let mut row_sum = 0.0;
        let mut worst = f64::INFINITY;

        while let Some(&(index, weight)) = rest.first() {
            let new_sum = row_sum + weight;
            let new_worst = worst_aspect(&row, weight, new_sum, side);
            if row.is_empty() || new_worst <= worst {
                row.push((index, weight));
                row_sum = new_sum;
                worst = new_worst;
                rest.remove(0);
            } else {
                break;
            }
        }

        if row.is_empty() {
            break;
        }

        if free.w >= free.h {
            let row_h = row_sum / free.w;
            let mut x = free.x;
            for (index, weight) in row {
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
            for (index, weight) in row {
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

fn snap(r: RectF, area: Rect, aspect: f64) -> Option<Rect> {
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
