//! Property tests for treemap layout and path/mark handling.

use disktree_tui::map::MapProjection;
use disktree_tui::marks::{Mark, MarkOutcome, Marks};
use disktree_tui::model::{Category, Metric, NodeKind};
use disktree_tui::treemap::{TileNode, layout};
use proptest::prelude::*;
use ratatui::layout::Rect;
use std::path::PathBuf;

fn tile_node(id: i64, weight: u64) -> TileNode {
    TileNode {
        id,
        parent: Some(0),
        name: format!("n{id}"),
        kind: NodeKind::File,
        size: weight,
        apparent: weight,
        files: 1,
        category: Category::Other,
        depth: 1,
        aggregate: false,
    }
}

proptest! {
    /// Tiles stay inside the map, never overlap, and keep a nonzero area.
    #[test]
    fn layout_tiles_are_disjoint_and_in_bounds(
        width in 10u16..200,
        height in 6u16..60,
        weights in prop::collection::vec(1u64..1_000_000, 1..40),
    ) {
        let area = Rect { x: 0, y: 0, width, height };
        let nodes: Vec<TileNode> = weights.iter().enumerate().map(|(i, w)| tile_node(i as i64 + 1, *w)).collect();
        let tiles = layout(area, &nodes, 0, 1, Metric::Disk, 1.0);
        for tile in &tiles {
            prop_assert!(tile.rect.width >= 1 && tile.rect.height >= 1);
            prop_assert!(tile.rect.x >= area.x && tile.rect.y >= area.y);
            prop_assert!(tile.rect.x as u32 + tile.rect.width as u32 <= area.x as u32 + area.width as u32);
            prop_assert!(tile.rect.y as u32 + tile.rect.height as u32 <= area.y as u32 + area.height as u32);
        }
        for (i, a) in tiles.iter().enumerate() {
            for b in tiles.iter().skip(i + 1) {
                let overlap = a.rect.intersection(b.rect);
                prop_assert!(overlap.width == 0 || overlap.height == 0, "overlap {:?} {:?}", a.rect, b.rect);
            }
        }
    }

    /// Layout is deterministic: the same input always produces identical rectangles.
    #[test]
    fn layout_is_deterministic(
        width in 10u16..200,
        height in 6u16..60,
        weights in prop::collection::vec(1u64..1_000_000, 1..30),
    ) {
        let area = Rect { x: 0, y: 0, width, height };
        let nodes: Vec<TileNode> = weights.iter().enumerate().map(|(i, w)| tile_node(i as i64 + 1, *w)).collect();
        let a = layout(area, &nodes, 0, 2, Metric::Disk, 1.0);
        let b = layout(area, &nodes, 0, 2, Metric::Disk, 1.0);
        prop_assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b.iter()) {
            prop_assert_eq!(x.rect, y.rect);
            prop_assert_eq!(x.id, y.id);
        }
    }

    /// Bigger weights never produce smaller tiles than tinier ones at the same level.
    #[test]
    fn larger_weight_gets_larger_tile(
        big in 1000u64..1_000_000,
        small in 1u64..999,
    ) {
        let area = Rect { x: 0, y: 0, width: 80, height: 24 };
        let nodes = vec![tile_node(1, big), tile_node(2, small)];
        let tiles = layout(area, &nodes, 0, 1, Metric::Disk, 1.0);
        let area_of = |id: i64| tiles.iter().find(|t| t.id == id).map(|t| t.rect.width as u32 * t.rect.height as u32).unwrap_or(0);
        prop_assert!(area_of(1) >= area_of(2));
    }

    /// Hit testing and spatial navigation only ever return known tiles.
    #[test]
    fn hit_and_spatial_stay_inside_the_tile_set(
        width in 10u16..160,
        height in 6u16..50,
        weights in prop::collection::vec(1u64..100_000, 2..20),
        px in 0u16..160,
        py in 0u16..50,
        dx in -1i32..=1,
        dy in -1i32..=1,
    ) {
        let area = Rect { x: 0, y: 0, width, height };
        let nodes: Vec<TileNode> = weights.iter().enumerate().map(|(i, w)| tile_node(i as i64 + 1, *w)).collect();
        let tiles = layout(area, &nodes, 0, 1, Metric::Disk, 1.0);
        let projection = MapProjection::new(area, tiles.clone());
        if let Some(hit) = projection.hit(px.min(width - 1), py.min(height - 1)) {
            prop_assert!(tiles.iter().any(|t| t.id == hit.id));
        }
        if let Some(first) = tiles.first()
            && let Some(next) = projection.spatial(first.id, dx, dy)
        {
            prop_assert!(tiles.iter().any(|t| t.id == next));
        }
    }

    /// Mark rules hold for arbitrary paths: no mark may nest inside another.
    #[test]
    fn marks_never_nest(
        names in prop::collection::vec("[a-z]{1,6}", 1..8),
    ) {
        let mut marks = Marks::default();
        for name in names {
            let mark = Mark {
                node_id: name.len() as i64,
                path: PathBuf::from(format!("/root/{name}")),
                size: 1,
                apparent: 1,
                files: 1,
                is_dir: true,
            };
            let _: MarkOutcome = marks.mark(mark, false);
        }
        let paths: Vec<PathBuf> = marks.paths().cloned().collect();
        for a in &paths {
            for b in &paths {
                prop_assert!(!(a != b && b.starts_with(a)), "{a:?} contains {b:?}");
            }
        }
    }
}
