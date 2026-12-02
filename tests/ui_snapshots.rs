use std::fs;
use std::sync::Arc;
use std::time::Duration;

use disktree_tui::app::App;
use disktree_tui::cli::Options;
use disktree_tui::scan::{ProgressSnapshot, ScanOptions, ScanPhase, ScanProgress, scan};
use disktree_tui::ui;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

fn fixture() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("target")).unwrap();
    fs::write(root.join("src/main.rs"), vec![0u8; 4096]).unwrap();
    fs::write(root.join("src/ui.rs"), vec![0u8; 2048]).unwrap();
    fs::write(root.join("README.md"), b"# fixture\n").unwrap();
    fs::write(root.join("target/big.bin"), vec![0u8; 8192]).unwrap();

    let options = Options {
        path: Some(root.clone()),
        state: Some(dir.path().join("state.json")),
        no_color: true,
        ..Options::default()
    };
    let result = scan(
        &root,
        ScanOptions { threads: 1 },
        Arc::new(ScanProgress::new()),
    )
    .unwrap();
    let mut app = App::with_result(options, result);
    normalize(&mut app);
    (dir, app)
}

/// Make snapshots independent of the host: replace the absolute scan root with
/// a stable label, drop live disk information, and pin modification times.
fn normalize(app: &mut App) {
    app.disk = None;
    if let Some(index) = app.index.as_mut() {
        let _ = index
            .conn_mut()
            .execute("UPDATE nodes SET name = 'fixture' WHERE id = 0", []);
        let _ = index
            .conn_mut()
            .execute("UPDATE nodes SET modified = 0", []);
    }
    if let Some(root) = app.root.as_mut() {
        root.name = "fixture".to_string();
        root.modified = Some(0);
    }
    app.message = "Scan complete.".to_string();
}

fn render(app: &mut App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| ui::draw(frame, app)).unwrap();
    terminal.backend().to_string()
}

#[test]
fn list_80x24() {
    let (_dir, mut app) = fixture();
    app.state.view = "list".to_string();
    insta::assert_snapshot!("list_80x24", render(&mut app, 80, 24));
}

#[test]
fn list_120x40() {
    let (_dir, mut app) = fixture();
    app.state.view = "list".to_string();
    insta::assert_snapshot!("list_120x40", render(&mut app, 120, 40));
}

#[test]
fn list_200x60() {
    let (_dir, mut app) = fixture();
    app.state.view = "list".to_string();
    insta::assert_snapshot!("list_200x60", render(&mut app, 200, 60));
}

#[test]
fn map_120x40() {
    let (_dir, mut app) = fixture();
    app.state.view = "map".to_string();
    insta::assert_snapshot!("map_120x40", render(&mut app, 120, 40));
}

#[test]
fn details_120x40() {
    let (_dir, mut app) = fixture();
    app.state.view = "list".to_string();
    app.sidebar_page = 1;
    insta::assert_snapshot!("details_120x40", render(&mut app, 120, 40));
}

#[test]
fn disk_120x40() {
    let (_dir, mut app) = fixture();
    app.state.view = "list".to_string();
    app.sidebar_page = 2;
    insta::assert_snapshot!("disk_120x40", render(&mut app, 120, 40));
}

fn select_first_child(app: &mut App) {
    if let Some(node) = app.items.first() {
        let id = node.id;
        app.selection = id;
    }
}

#[test]
fn map_80x24() {
    let (_dir, mut app) = fixture();
    app.state.view = "map".to_string();
    insta::assert_snapshot!("map_80x24", render(&mut app, 80, 24));
}

#[test]
fn map_200x60() {
    let (_dir, mut app) = fixture();
    app.state.view = "map".to_string();
    insta::assert_snapshot!("map_200x60", render(&mut app, 200, 60));
}

#[test]
fn map_marked_120x40() {
    let (_dir, mut app) = fixture();
    app.state.view = "map".to_string();
    select_first_child(&mut app);
    app.toggle_mark();
    insta::assert_snapshot!("map_marked_120x40", render(&mut app, 120, 40));
}

#[test]
fn list_marked_120x40() {
    let (_dir, mut app) = fixture();
    app.state.view = "list".to_string();
    select_first_child(&mut app);
    app.toggle_mark();
    insta::assert_snapshot!("list_marked_120x40", render(&mut app, 120, 40));
}

#[test]
fn map_ascii_120x40() {
    let (_dir, mut app) = fixture();
    app.state.view = "map".to_string();
    app.options.ascii = true;
    insta::assert_snapshot!("map_ascii_120x40", render(&mut app, 120, 40));
}

#[test]
fn review_120x40() {
    let (_dir, mut app) = fixture();
    select_first_child(&mut app);
    app.toggle_mark();
    app.open_review();
    insta::assert_snapshot!("review_120x40", render(&mut app, 120, 40));
}

#[test]
fn help_120x40() {
    let (_dir, mut app) = fixture();
    app.show_help = true;
    insta::assert_snapshot!("help_120x40", render(&mut app, 120, 40));
}

/// The scan dialog is driven by a snapshot, so it can be rendered without a live scan.
fn progress(percent: Option<u8>, phase: ScanPhase, elapsed_ms: u64) -> ProgressSnapshot {
    ProgressSnapshot {
        dirs_done: 3412,
        dirs_queued: 4200,
        files: 41309,
        bytes: 2_412_000_000,
        errors: 2,
        elapsed: Duration::from_millis(elapsed_ms),
        current: "/home/user/projects/webapp/src/components".to_string(),
        percent,
        phase,
        cancelled: false,
    }
}

#[test]
fn progress_120x40() {
    let (_dir, mut app) = fixture();
    app.progress = Some(progress(Some(61), ScanPhase::Reducing, 1200));
    insta::assert_snapshot!("progress_120x40", render(&mut app, 120, 40));
}

#[test]
fn progress_walking_120x40() {
    let (_dir, mut app) = fixture();
    app.progress = Some(progress(None, ScanPhase::Walking, 600));
    insta::assert_snapshot!("progress_walking_120x40", render(&mut app, 120, 40));
}

#[test]
fn filter_field_idle_120x40() {
    let (_dir, mut app) = fixture();
    insta::assert_snapshot!("filter_idle_120x40", render(&mut app, 120, 40));
}

#[test]
fn filter_field_applied_120x40() {
    let (_dir, mut app) = fixture();
    app.filter = Some("src".to_string());
    app.refresh_view(40);
    insta::assert_snapshot!("filter_applied_120x40", render(&mut app, 120, 40));
}

#[test]
fn filter_field_editing_120x40() {
    let (_dir, mut app) = fixture();
    app.filter_input = Some(disktree_tui::app::InputState::new("ui".to_string()));
    insta::assert_snapshot!("filter_editing_120x40", render(&mut app, 120, 40));
}

#[test]
fn too_small_50x14() {
    let (_dir, mut app) = fixture();
    insta::assert_snapshot!("too_small_50x14", render(&mut app, 50, 14));
}

fn mark_two(app: &mut App) -> Vec<disktree_tui::marks::Mark> {
    // Mark the two largest children so Review has a realistic list.
    let mut marks = Vec::new();
    for index in 0..app.items.len().min(2) {
        app.selected_index = index;
        app.refresh_view(20);
        app.toggle_mark();
    }
    marks.extend(app.marks.reviewable());
    marks
}

#[test]
fn review_permanent_120x40() {
    let (_dir, mut app) = fixture();
    mark_two(&mut app);
    app.open_review();
    if let Some(review) = app.review.as_mut() {
        review.mode = disktree_tui::remove::RemovalMode::Permanent;
        review.confirm_input = Some(disktree_tui::app::InputState::new(""));
    }
    insta::assert_snapshot!("review_permanent_120x40", render(&mut app, 120, 40));
}

#[test]
fn empty_trash_confirm_120x40() {
    let (_dir, mut app) = fixture();
    app.confirm = Some(disktree_tui::app::ConfirmState {
        kind: disktree_tui::app::ConfirmKind::EmptyTrash { items: 7 },
        input: disktree_tui::app::InputState::new(""),
        message: "Empty the Trash? This permanently deletes 7 item(s) (2.3 MB).".to_string(),
    });
    insta::assert_snapshot!("empty_trash_confirm_120x40", render(&mut app, 120, 40));
}

#[test]
fn removal_partial_failure_120x40() {
    use disktree_tui::remove::{RemovalError, RemovalMode, RemovalReport};
    let (_dir, mut app) = fixture();
    let mut report = RemovalReport {
        mode: Some(RemovalMode::Permanent),
        ..RemovalReport::default()
    };
    report
        .removed
        .push(std::path::PathBuf::from("/fixture/target"));
    report.removed_files = 12;
    report.removed_bytes = 5 * 1024 * 1024;
    report.errors.push(RemovalError {
        path: std::path::PathBuf::from("/fixture/src"),
        message: "Selection changed since scan".to_string(),
    });
    app.removal_result = Some(report);
    insta::assert_snapshot!("removal_partial_failure_120x40", render(&mut app, 120, 40));
}

#[test]
fn map_kind_colors_120x40() {
    let (_dir, mut app) = fixture();
    app.state.view = "map".to_string();
    app.state.color_mode = disktree_tui::state::ColorMode::Kind;
    insta::assert_snapshot!("map_kind_colors_120x40", render(&mut app, 120, 40));
}

#[test]
fn context_menu_120x40() {
    let (_dir, mut app) = fixture();
    app.refresh_view(20);
    app.selected_index = 0;
    app.refresh_view(20);
    app.open_context_menu(40, 12, Some(app.selection));
    insta::assert_snapshot!("context_menu_120x40", render(&mut app, 120, 40));
}

#[test]
fn narrow_sidebar_overlay_80x24() {
    let (_dir, mut app) = fixture();
    app.state.view = "list".to_string();
    app.state.sidebar_overlay = true;
    insta::assert_snapshot!("narrow_sidebar_overlay_80x24", render(&mut app, 80, 24));
}

#[test]
fn trash_120x40() {
    use disktree_tui::app::TrashView;
    use disktree_tui::remove::{TrashEntry, TrashSummary};

    let (_dir, mut app) = fixture();
    let entries = vec![
        TrashEntry {
            name: "old-build".to_string(),
            original: Some(std::path::PathBuf::from("/home/user/project")),
            size: 2_400_000,
            is_dir: true,
        },
        TrashEntry {
            name: "notes.txt".to_string(),
            original: Some(std::path::PathBuf::from("/home/user")),
            size: 1_024,
            is_dir: false,
        },
        TrashEntry {
            name: "screenshot.png".to_string(),
            original: None,
            size: 48_512,
            is_dir: false,
        },
    ];
    let total_size = entries.iter().map(|e| e.size).sum();
    let summary = TrashSummary {
        items: entries.len(),
        entries,
        total_size,
    };
    app.trash = Some(TrashView { summary, scroll: 0 });
    insta::assert_snapshot!("trash_120x40", render(&mut app, 120, 40));
}

#[test]
fn trash_empty_120x40() {
    use disktree_tui::app::TrashView;
    use disktree_tui::remove::TrashSummary;

    let (_dir, mut app) = fixture();
    app.trash = Some(TrashView {
        summary: TrashSummary::default(),
        scroll: 0,
    });
    insta::assert_snapshot!("trash_empty_120x40", render(&mut app, 120, 40));
}
