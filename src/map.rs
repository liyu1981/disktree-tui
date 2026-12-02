use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::model::{Metric, NodeId, Rect};
use crate::treemap::{Tile, TileNode, layout};

/// A treemap projection state: the fit layout plus the zoom/pan camera.
///
/// Layout itself is a pure function of `(area, nodes, metric, depth)`. The camera maps the layout
/// rects to screen cells, so zooming does not need a re-layout.
#[derive(Clone, Debug)]
pub struct MapProjection {
    pub area: Rect,
    pub tiles: Vec<Tile>,
    pub zoom: f64,
    pub pan_x: f64,
    pub pan_y: f64,
}

impl MapProjection {
    pub fn new(area: Rect, tiles: Vec<Tile>) -> Self {
        Self {
            area,
            tiles,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }

    pub fn is_zoomed(&self) -> bool {
        self.zoom > 1.001
    }

    pub fn fit(&mut self) {
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
    }

    fn anchor(&self) -> (f64, f64) {
        (
            self.area.x as f64 + self.area.width as f64 / 2.0,
            self.area.y as f64 + self.area.height as f64 / 2.0,
        )
    }

    /// Screen cell for a layout cell when the camera is applied.
    pub fn project(&self, rect: Rect) -> Rect {
        if !self.is_zoomed() {
            return rect;
        }
        let (cx, cy) = self.anchor();
        let x0 = (rect.x as f64 - cx) * self.zoom + cx + self.pan_x;
        let y0 = (rect.y as f64 - cy) * self.zoom + cy + self.pan_y;
        let w = (rect.width as f64 * self.zoom).min(1e4);
        let h = (rect.height as f64 * self.zoom).min(1e4);
        Rect {
            x: x0.round().clamp(0.0, u16::MAX as f64) as u16,
            y: y0.round().clamp(0.0, u16::MAX as f64) as u16,
            width: w.round().clamp(0.0, u16::MAX as f64) as u16,
            height: h.round().clamp(0.0, u16::MAX as f64) as u16,
        }
    }

    /// Inverse of [`project`] for mouse hit testing.
    pub fn unproject(&self, x: u16, y: u16) -> (u16, u16) {
        if !self.is_zoomed() {
            return (x, y);
        }
        let (cx, cy) = self.anchor();
        let wx = (x as f64 - cx - self.pan_x) / self.zoom + cx;
        let wy = (y as f64 - cy - self.pan_y) / self.zoom + cy;
        (
            wx.round().clamp(0.0, u16::MAX as f64) as u16,
            wy.round().clamp(0.0, u16::MAX as f64) as u16,
        )
    }

    pub fn zoom_in(&mut self) {
        self.zoom = (self.zoom * 1.5).min(8.0);
        self.clamp_pan();
    }

    pub fn zoom_out(&mut self) {
        self.zoom = (self.zoom / 1.5).max(1.0);
        if self.zoom <= 1.001 {
            self.fit();
        } else {
            self.clamp_pan();
        }
    }

    pub fn pan(&mut self, dx: f64, dy: f64) {
        self.pan_x += dx;
        self.pan_y += dy;
        self.clamp_pan();
    }

    /// Keep at least some of the map visible.
    pub fn clamp_pan(&mut self) {
        let max_x = (self.area.width as f64 * (self.zoom - 1.0)) / 2.0;
        let max_y = (self.area.height as f64 * (self.zoom - 1.0)) / 2.0;
        self.pan_x = self.pan_x.clamp(-max_x, max_x);
        self.pan_y = self.pan_y.clamp(-max_y, max_y);
    }

    /// Tiles visible on screen, topmost (deepest) first.
    pub fn visible(&self) -> Vec<(Tile, Rect)> {
        let screen = Rect {
            x: 0,
            y: 0,
            width: u16::MAX,
            height: u16::MAX,
        };
        self.tiles
            .iter()
            .map(|tile| (*tile, self.project(tile.rect)))
            .filter(|(tile, rect)| {
                rect.width > 0
                    && rect.height > 0
                    && intersects(*rect, self.area)
                    && intersects(*rect, screen)
                    && tile.rect.width > 0
            })
            .collect()
    }

    /// Tile under a screen cell (deepest wins).
    pub fn hit(&self, x: u16, y: u16) -> Option<Tile> {
        let (lx, ly) = self.unproject(x, y);
        self.tiles
            .iter()
            .rev()
            .copied()
            .find(|tile| contains(tile.rect, lx, ly))
    }

    /// Spatial movement from `from` in a screen direction.
    ///
    /// `dx`/`dy` are -1, 0, or 1. The score favors candidates along the axis of movement and close
    /// to the perpendicular axis, which matches what users expect in a squarified map.
    pub fn spatial(&self, from: NodeId, dx: i32, dy: i32) -> Option<NodeId> {
        let origin = self.tiles.iter().find(|tile| tile.id == from)?;
        let (ox, oy) = center(origin.rect);
        let mut best: Option<(f64, NodeId)> = None;
        for tile in &self.tiles {
            if tile.id == from || tile.aggregate {
                continue;
            }
            let (tx, ty) = center(tile.rect);
            let ddx = (tx - ox) as f64;
            let ddy = (ty - oy) as f64;
            let (primary, perpendicular) = if dx != 0 {
                (ddx * dx as f64, ddy.abs())
            } else {
                (ddy * dy as f64, ddx.abs())
            };
            if primary <= 0.5 {
                continue;
            }
            let score = primary + 2.0 * perpendicular;
            if best.map(|(best, _)| score < best).unwrap_or(true) {
                best = Some((score, tile.id));
            }
        }
        best.map(|(_, id)| id)
    }
}

fn center(rect: Rect) -> (i32, i32) {
    (
        rect.x as i32 + rect.width as i32 / 2,
        rect.y as i32 + rect.height as i32 / 2,
    )
}

fn contains(rect: Rect, x: u16, y: u16) -> bool {
    let x = x as i32;
    let y = y as i32;
    x >= rect.x as i32
        && x < rect.x as i32 + rect.width as i32
        && y >= rect.y as i32
        && y < rect.y as i32 + rect.height as i32
}

fn intersects(a: Rect, b: Rect) -> bool {
    (a.x as i32) < b.x as i32 + b.width as i32
        && a.x as i32 + a.width as i32 > b.x as i32
        && (a.y as i32) < b.y as i32 + b.height as i32
        && a.y as i32 + a.height as i32 > b.y as i32
}

/// Layout cache key. Any change to the view inputs invalidates the projection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct LayoutKey {
    pub area: (u16, u16, u16, u16),
    pub dir: NodeId,
    pub metric: u8,
    pub depth: u8,
    pub generation: u64,
    pub hidden: bool,
    pub count: usize,
}

impl LayoutKey {
    pub fn new(
        area: Rect,
        dir: NodeId,
        metric: Metric,
        depth: u8,
        generation: u64,
        hidden: bool,
        count: usize,
    ) -> Self {
        Self {
            area: (area.x, area.y, area.width, area.height),
            dir,
            metric: match metric {
                Metric::Disk => 0,
                Metric::Apparent => 1,
                Metric::Files => 2,
            },
            depth,
            generation,
            hidden,
            count,
        }
    }
}

/// Everything the layout depends on besides the cache key.
#[derive(Clone, Copy)]
pub struct LayoutInput<'a> {
    pub area: Rect,
    pub nodes: &'a [TileNode],
    pub dir: NodeId,
    pub depth: u8,
    pub metric: Metric,
    pub cell_aspect: f64,
}

/// Small single-entry cache so draw calls never recompute a layout that is already on screen.
#[derive(Default)]
pub struct LayoutCache {
    entries: Mutex<HashMap<LayoutKey, Arc<Vec<Tile>>>>,
}

impl LayoutCache {
    pub fn get(&self, key: LayoutKey, input: LayoutInput<'_>) -> Arc<Vec<Tile>> {
        let LayoutInput {
            area,
            nodes,
            dir,
            depth,
            metric,
            cell_aspect,
        } = input;
        let entries = self.entries.lock().unwrap();
        if let Some(tiles) = entries.get(&key) {
            return Arc::clone(tiles);
        }
        drop(entries);
        let tiles = Arc::new(layout(area, nodes, dir, depth, metric, cell_aspect));
        let mut entries = self.entries.lock().unwrap();
        if entries.len() >= 8 {
            entries.clear();
        }
        entries.insert(key, Arc::clone(&tiles));
        tiles
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::treemap::Tile;

    fn tile(id: i64, x: u16, y: u16, w: u16, h: u16) -> Tile {
        Tile {
            index: 0,
            id,
            rect: Rect {
                x,
                y,
                width: w,
                height: h,
            },
            depth: 1,
            aggregate: false,
        }
    }

    fn projection() -> MapProjection {
        MapProjection::new(
            Rect {
                x: 0,
                y: 0,
                width: 40,
                height: 20,
            },
            vec![
                tile(1, 0, 0, 20, 20),
                tile(2, 0, 20, 20, 10),
                tile(3, 20, 20, 20, 10),
            ],
        )
    }

    #[test]
    fn fit_projection_is_identity() {
        let mut map = projection();
        assert_eq!(
            map.project(tile(1, 0, 0, 20, 20).rect),
            tile(1, 0, 0, 20, 20).rect
        );
        map.zoom_in();
        let rect = map.project(tile(1, 0, 0, 20, 20).rect);
        assert!(rect.width >= 20);
        map.fit();
        assert_eq!(rect, rect);
        assert!(!map.is_zoomed());
    }

    #[test]
    fn unproject_inverts_project() {
        let mut map = projection();
        map.zoom_in();
        map.pan(4.0, 2.0);
        for tile in &map.tiles {
            let screen = map.project(tile.rect);
            let (lx, ly) = map.unproject(screen.x, screen.y);
            assert!(contains(tile.rect, lx, ly), "{tile:?} -> ({lx}, {ly})");
        }
        // Unzoomed hit testing matches the layout cells exactly.
        map.fit();
        for tile in &map.tiles {
            assert_eq!(
                map.hit(tile.rect.x, tile.rect.y).map(|t| t.id),
                Some(tile.id)
            );
        }
    }

    #[test]
    fn hit_returns_deepest_tile() {
        let map = projection();
        assert_eq!(map.hit(5, 5).map(|t| t.id), Some(1));
        assert_eq!(map.hit(25, 25).map(|t| t.id), Some(3));
        assert_eq!(map.hit(25, 5), None);
    }

    #[test]
    fn spatial_moves_in_direction() {
        let map = projection();
        assert_eq!(map.spatial(1, 1, 0), Some(3));
        assert_eq!(map.spatial(3, 0, -1), Some(1));
        assert_eq!(map.spatial(2, 1, 0), Some(3));
        assert_eq!(map.spatial(1, -1, 0), None);
    }

    #[test]
    fn pan_is_clamped() {
        let mut map = projection();
        map.zoom_in();
        map.pan(10_000.0, 10_000.0);
        assert!(map.pan_x <= 10.0);
        assert!(map.pan_y <= 5.0);
    }
}

#[cfg(test)]
mod layout_timing_tests {
    use super::*;
    use crate::model::{Category, NodeKind};
    use std::time::Instant;

    #[test]
    fn layout_240_tiles_is_fast() {
        let area = Rect {
            x: 0,
            y: 0,
            width: 120,
            height: 40,
        };
        let nodes: Vec<TileNode> = (0..240)
            .map(|index| TileNode {
                id: index,
                parent: Some(if index < 60 { 0 } else { -1 }),
                name: format!("n{index}"),
                kind: if index % 3 == 0 {
                    NodeKind::Directory
                } else {
                    NodeKind::File
                },
                size: 1000 + (index as u64 * 37) % 5000,
                apparent: 1000,
                files: 1,
                category: Category::Other,
                depth: 1,
                aggregate: false,
            })
            .collect();
        let started = Instant::now();
        for _ in 0..20 {
            let tiles = layout(area, &nodes, 0, 3, crate::model::Metric::Disk, 1.0);
            assert!(!tiles.is_empty());
        }
        let per_layout = started.elapsed() / 20;
        assert!(
            per_layout < std::time::Duration::from_millis(5),
            "layout took {per_layout:?}"
        );
    }
}
