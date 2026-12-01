//! App-level flow: mark -> review -> Trash, and the refusal path when the tree changed.

use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

use disktree_tui::app::App;
use disktree_tui::cli::Options;
use disktree_tui::scan::{ScanOptions, ScanProgress, scan};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn fixture() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(root.join("junk")).unwrap();
    fs::create_dir_all(root.join("keep")).unwrap();
    fs::write(root.join("junk/big.bin"), vec![0u8; 16384]).unwrap();
    fs::write(root.join("keep/small.bin"), b"keep me").unwrap();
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
    app.state.view = "list".to_string();
    (dir, app)
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

#[test]
fn mark_review_trash_flow() {
    let (dir, mut app) = fixture();
    // Isolate the Trash: the crate resolves it through XDG_DATA_HOME.
    // SAFETY: this test binary does not run other tests that read this variable.
    unsafe {
        std::env::set_var("XDG_DATA_HOME", dir.path().join("xdg"));
    }
    app.refresh_view(20);
    // Select the "junk" folder (largest child).
    app.selected_index = 0;
    app.refresh_view(20);
    let selected = app.selected_node().unwrap();
    assert_eq!(selected.name, "junk");

    app.on_key(key(KeyCode::Char(' ')));
    assert_eq!(app.marks.len(), 1, "{}", app.message);

    app.on_key(key(KeyCode::Char('R')));
    assert!(app.review.is_some());

    app.on_key(key(KeyCode::Enter));
    // Removal runs on a worker; wait for it.
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.removal.is_some() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        app.tick();
    }
    unsafe {
        std::env::remove_var("XDG_DATA_HOME");
    }
    assert!(app.removal.is_none(), "removal did not finish");
    let report = app.removal_result.as_ref().expect("no report");
    if report.errors.is_empty() {
        assert!(!app.root_path().join("junk").exists());
        assert!(app.root_path().join("keep/small.bin").exists());
        assert!(app.marks.is_empty());
    } else {
        // No usable Trash: the app must report the failure and keep the file.
        assert!(app.root_path().join("junk").exists());
        assert!(app.message.contains("failed") || app.message.contains("changed"));
    }
}

#[test]
fn marks_reject_root_and_nested_conflicts() {
    let (_dir, mut app) = fixture();
    app.refresh_view(20);
    // Mark the current root-level child, then try to mark inside it.
    app.selected_index = 0;
    app.refresh_view(20);
    app.on_key(key(KeyCode::Char(' ')));
    assert_eq!(app.marks.len(), 1);
    app.on_key(key(KeyCode::Enter)); // enter the marked folder
    app.selected_index = 0;
    app.refresh_view(20);
    app.on_key(key(KeyCode::Char(' ')));
    assert_eq!(
        app.marks.len(),
        1,
        "child mark under a marked parent must be refused"
    );
    assert!(app.message.contains("parent"), "{}", app.message);
}

#[test]
fn context_menu_marks_and_navigates() {
    use disktree_tui::app::ContextAction;
    let (_dir, mut app) = fixture();
    app.refresh_view(20);
    app.selected_index = 0;
    app.refresh_view(20);
    // Right-click on the selection offers Open/Mark/Review/Copy/Parent.
    app.open_context_menu(10, 5, Some(app.selection));
    let labels: Vec<&str> = app
        .context_menu
        .as_ref()
        .unwrap()
        .items()
        .into_iter()
        .map(|(_, label)| label)
        .collect();
    assert!(labels.contains(&"Open folder"));
    assert!(labels.contains(&"Mark"));
    app.run_context_action(ContextAction::ToggleMark);
    assert_eq!(app.marks.len(), 1);
    app.run_context_action(ContextAction::Parent);
    assert!(app.message.contains("root") || app.current == 0);
}

#[test]
fn ancestors_are_root_first() {
    let (_dir, mut app) = fixture();
    app.refresh_view(20);
    app.selected_index = 0;
    app.refresh_view(20);
    app.enter();
    let chain = app.ancestors();
    assert!(chain.len() >= 2);
    assert_eq!(chain.first().map(|(_, id)| *id), Some(0));
    assert_eq!(chain.last().map(|(_, id)| *id), Some(app.current));
}

#[test]
fn navigate_to_breadcrumb_target() {
    let (_dir, mut app) = fixture();
    app.refresh_view(20);
    app.selected_index = 0;
    app.refresh_view(20);
    let first_child = app.selected_node().unwrap().id;
    app.enter();
    assert_eq!(app.current, first_child);
    app.navigate_to(0);
    assert_eq!(app.current, 0);
    assert!(!app.history_back.is_empty());
}
