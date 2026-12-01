//! A coarse scan throughput guard. It builds a synthetic tree and asserts the scan finishes well
//! under a generous ceiling, so an accidental per-entry slowdown (for example re-adding an index
//! maintained during insert) fails CI instead of shipping.

use std::fs;
use std::sync::Arc;
use std::time::Instant;

use disktree_tui::scan::{ScanOptions, ScanProgress, scan};

#[test]
fn scan_throughput_is_reasonable() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    // 40 directories x 50 files = 2000 entries.
    for d in 0..40 {
        let sub = root.join(format!("dir{d}"));
        fs::create_dir_all(&sub).unwrap();
        for f in 0..50 {
            fs::write(sub.join(format!("f{f}.bin")), b"x").unwrap();
        }
    }

    let started = Instant::now();
    let result = scan(
        &root,
        ScanOptions { threads: 2 },
        Arc::new(ScanProgress::new()),
    )
    .unwrap();
    let elapsed = started.elapsed();
    assert!(!result.cancelled);
    let root_node = result.index.root().unwrap();
    assert_eq!(root_node.files, 2000);
    let dirs = result.index.directory_count().unwrap();
    assert_eq!(dirs, 41, "root plus 40 subdirectories");

    // Extremely generous: even a slow CI box should do 2000 entries well inside this.
    assert!(
        elapsed < std::time::Duration::from_secs(10),
        "scan took {elapsed:?}"
    );

    // The index must be queryable after finalize(): page and preview both use the sort indexes.
    let page = result
        .index
        .children_page(
            0,
            disktree_tui::model::Sort::Metric,
            disktree_tui::model::Metric::Disk,
            0,
            10,
            None,
            false,
            false,
        )
        .unwrap();
    assert_eq!(page.len(), 10);
    let preview = result
        .index
        .preview(0, disktree_tui::model::Metric::Disk, 60, false, None, 2)
        .unwrap();
    assert!(!preview.is_empty());
}
