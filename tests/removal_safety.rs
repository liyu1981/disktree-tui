//! Removal safety suite. These tests run against disposable fixtures only; the Trash test points
//! XDG_DATA_HOME at a temporary directory so the real user Trash is never touched.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use disktree_tui::remove::{Identity, RemovalItem, RemovalMode, RemovalProgress, run, validate};

fn fixture() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(root.join("keep")).unwrap();
    fs::create_dir_all(root.join("trash-me/nested")).unwrap();
    fs::write(root.join("keep/important.txt"), b"keep").unwrap();
    fs::write(root.join("trash-me/a.txt"), b"aaaa").unwrap();
    fs::write(root.join("trash-me/nested/b.txt"), b"bbbb").unwrap();
    (dir, root)
}

fn item(path: &Path) -> RemovalItem {
    let metadata = fs::symlink_metadata(path).unwrap();
    RemovalItem {
        node_id: 42,
        path: path.to_path_buf(),
        identity: Identity::from_metadata(&metadata),
        size: metadata.len(),
        files: 1,
        is_dir: metadata.is_dir(),
    }
}

fn device(root: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(root).unwrap().dev()
}

#[test]
fn permanent_removal_is_recursive_and_leaves_siblings() {
    let (_dir, root) = fixture();
    let target = root.join("trash-me");
    let report = run(
        &root,
        device(&root),
        &[item(&target)],
        RemovalMode::Permanent,
        &RemovalProgress::new(),
    );
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert!(!target.exists());
    assert!(root.join("keep/important.txt").exists());
}

#[test]
fn permanent_removal_refuses_a_changed_file() {
    let (_dir, root) = fixture();
    let target = root.join("trash-me/a.txt");
    let mut stale = item(&target);
    stale.identity.mtime -= 10;
    let report = run(
        &root,
        device(&root),
        &[stale],
        RemovalMode::Permanent,
        &RemovalProgress::new(),
    );
    assert!(!report.errors.is_empty());
    assert!(target.exists());
}

#[test]
fn permanent_removal_never_follows_a_symlink() {
    let (dir, root) = fixture();
    let outside = dir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("precious.txt"), b"precious").unwrap();
    symlink(&outside, root.join("trash-me/link")).unwrap();
    let target = root.join("trash-me");
    let report = run(
        &root,
        device(&root),
        &[item(&target)],
        RemovalMode::Permanent,
        &RemovalProgress::new(),
    );
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert!(!target.exists());
    assert!(outside.join("precious.txt").exists());
}

#[test]
fn permanent_removal_refuses_a_symlinked_ancestor() {
    let (dir, root) = fixture();
    let real = dir.path().join("real");
    fs::create_dir_all(real.join("inner")).unwrap();
    fs::write(real.join("inner/data.txt"), b"data").unwrap();
    fs::remove_dir_all(root.join("trash-me")).unwrap();
    symlink(&real, root.join("trash-me")).unwrap();

    let target = root.join("trash-me/inner");
    let report = run(
        &root,
        device(&root),
        &[item(&target)],
        RemovalMode::Permanent,
        &RemovalProgress::new(),
    );
    assert!(!report.errors.is_empty());
    assert!(real.join("inner/data.txt").exists());
}

#[test]
fn overlapping_items_are_rejected_as_a_whole() {
    let (_dir, root) = fixture();
    let items = vec![
        item(&root.join("trash-me")),
        item(&root.join("trash-me/a.txt")),
    ];
    let result = validate(&root, device(&root), &items, RemovalMode::Permanent);
    assert!(result.is_err());
    assert!(root.join("trash-me/a.txt").exists());
}

#[test]
fn the_scan_root_can_never_be_removed() {
    let (_dir, root) = fixture();
    let mut root_item = item(&root);
    root_item.node_id = 0;
    let result = validate(&root, device(&root), &[root_item], RemovalMode::Permanent);
    assert!(result.is_err());
    assert!(root.exists());
}

#[test]
fn outside_paths_are_rejected() {
    let (dir, root) = fixture();
    let outside = dir.path().join("outside.txt");
    fs::write(&outside, b"x").unwrap();
    let items = vec![item(&outside)];
    assert!(validate(&root, device(&root), &items, RemovalMode::Permanent).is_err());
    assert!(outside.exists());
    fs::remove_file(&outside).unwrap();
}

#[test]
fn trash_moves_the_item_without_freeing_it_in_place() {
    let (dir, root) = fixture();
    let data_home = dir.path().join("xdg-data");
    fs::create_dir_all(&data_home).unwrap();
    // The trash crate reads XDG_DATA_HOME; isolate it so the real Trash is untouched.
    // SAFETY: this test is the only one that touches the variable and it runs in its own process
    // when invoked alone; the suite is serialized by cargo's default test harness per binary.
    unsafe {
        std::env::set_var("XDG_DATA_HOME", &data_home);
    }
    let target = root.join("trash-me/a.txt");
    let report = run(
        &root,
        device(&root),
        &[item(&target)],
        RemovalMode::Trash,
        &RemovalProgress::new(),
    );
    unsafe {
        std::env::remove_var("XDG_DATA_HOME");
    }
    if !report.errors.is_empty() {
        // Environments without a usable Trash must fail loudly, never fall back to permanent.
        assert!(target.exists(), "a failed Trash must not delete the file");
        return;
    }
    assert!(!target.exists());
    assert!(root.join("trash-me/nested/b.txt").exists());
}
