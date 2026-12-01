//! Dot-prefixed entries are part of the scan and shown by default: `.git`, `.cache`, `.zig-cache`
//! and friends hold a lot of real data, and hiding them by default made a directory's total larger
//! than anything the map or list could show.

use std::fs;
use std::sync::Arc;

use disktree_tui::app::App;
use disktree_tui::cli::Options;
use disktree_tui::scan::{ScanOptions, ScanProgress, scan};
use disktree_tui::ui;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

/// `root/.cache/big.bin` (4096 bytes) and `root/visible.txt` (10 bytes).
fn fixture(hidden: Option<bool>) -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(root.join(".cache")).unwrap();
    fs::write(root.join(".cache/big.bin"), vec![0u8; 4096]).unwrap();
    fs::write(root.join("visible.txt"), vec![0u8; 10]).unwrap();

    let options = Options {
        path: Some(root.clone()),
        state: Some(dir.path().join("state.json")),
        hidden,
        no_color: true,
        ..Options::default()
    };
    let result = scan(
        &root,
        ScanOptions { threads: 1 },
        Arc::new(ScanProgress::new()),
    )
    .unwrap();
    (dir, App::with_result(options, result))
}

fn names(app: &App) -> Vec<String> {
    app.items.iter().map(|node| node.name.clone()).collect()
}

fn render(app: &mut App) -> String {
    let backend = TestBackend::new(120, 40);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| ui::draw(frame, app)).unwrap();
    terminal.backend().to_string()
}

#[test]
fn hidden_entries_are_shown_by_default() {
    let (_dir, app) = fixture(None);
    assert!(names(&app).iter().any(|name| name == ".cache"));
    // The map nests them too.
    assert!(app.map_nodes.iter().any(|node| node.name == ".cache"));
    // And the total the children add up to is the directory's own size.
    let total = app.items.iter().map(|node| node.size).sum::<u64>();
    let root = app.root.as_ref().expect("root node");
    assert_eq!(root.size, total, "children must add up to the parent");
    assert!(total >= 4096 + 10, "both files are accounted for: {total}");
    let mut app = app;
    let screen = render(&mut app);
    assert!(!screen.contains("hidden off"), "{screen}");
}

#[test]
fn no_hidden_hides_them_again() {
    let (_dir, mut app) = fixture(Some(false));
    assert_eq!(names(&app), vec!["visible.txt".to_string()]);
    assert!(app.map_nodes.iter().all(|node| node.name != ".cache"));
    // The header says data is being left out.
    let screen = render(&mut app);
    assert!(screen.contains("hidden off"), "{screen}");
}

#[test]
fn explicit_flag_overrides_the_saved_state() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(root.join(".cache")).unwrap();
    fs::write(root.join(".cache/big.bin"), vec![0u8; 4096]).unwrap();
    fs::write(root.join("visible.txt"), b"x").unwrap();
    // Saved state says "hidden off"; the flag asks for them.
    fs::write(
        dir.path().join("state.json"),
        br#"{"version":3,"hidden":false}"#,
    )
    .unwrap();
    let options = Options {
        path: Some(root.clone()),
        state: Some(dir.path().join("state.json")),
        hidden: Some(true),
        no_color: true,
        ..Options::default()
    };
    let result = scan(
        &root,
        ScanOptions { threads: 1 },
        Arc::new(ScanProgress::new()),
    )
    .unwrap();
    let app = App::with_result(options, result);
    assert!(names(&app).iter().any(|name| name == ".cache"));
}
