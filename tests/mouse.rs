//! Mouse interaction tests. Regions come from a real draw, so these exercise the same hit testing
//! the user gets.

use std::fs;
use std::sync::Arc;

use disktree_tui::app::{App, HitAction};
use disktree_tui::cli::Options;
use disktree_tui::model::Metric;
use disktree_tui::scan::{ScanOptions, ScanProgress, scan};
use disktree_tui::ui;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

fn app_with_view(view: &str, width: u16, height: u16) -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(root.join("alpha")).unwrap();
    fs::create_dir_all(root.join("beta")).unwrap();
    fs::write(root.join("alpha/a.bin"), vec![0u8; 4096]).unwrap();
    fs::write(root.join("beta/b.bin"), vec![0u8; 2048]).unwrap();
    fs::write(root.join("zeta.txt"), b"z").unwrap();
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
    app.state.view = view.to_string();
    app.refresh_view(20);
    draw(&mut app, width, height);
    (dir, app)
}

fn draw(app: &mut App, width: u16, height: u16) {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| ui::draw(frame, app)).unwrap();
}

fn click(app: &mut App, x: u16, y: u16) {
    app.on_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    });
}

fn center_of(app: &App, action: HitAction) -> (u16, u16) {
    let (rect, _) = app
        .hit_regions
        .iter()
        .find(|(_, candidate)| *candidate == action)
        .unwrap_or_else(|| panic!("no region for {action:?}: {:?}", app.hit_regions));
    (rect.x + rect.width / 2, rect.y + rect.height / 2)
}

#[test]
fn clicking_a_list_row_selects_it() {
    let (_dir, mut app) = app_with_view("list", 120, 40);
    let region = app
        .hit_regions
        .iter()
        .find(|(_, action)| matches!(action, HitAction::ListRow(1)))
        .map(|(rect, _)| *rect)
        .expect("second row is clickable");
    let expected = app.items[1].id;
    click(&mut app, region.x + 2, region.y);
    draw(&mut app, 120, 40);
    assert_eq!(app.selection, expected);
}

#[test]
fn clicking_the_same_folder_twice_opens_it() {
    let (_dir, mut app) = app_with_view("list", 120, 40);
    let row = app
        .hit_regions
        .iter()
        .find(|(_, action)| *action == HitAction::ListRow(0))
        .map(|(rect, _)| *rect)
        .unwrap();
    click(&mut app, row.x + 2, row.y);
    draw(&mut app, 120, 40);
    let first = app.items[0].id;
    assert_eq!(app.selection, first);
    // Second click on the already-selected folder enters it.
    click(&mut app, row.x + 2, row.y);
    assert_eq!(app.current, first);
}

#[test]
fn sidebar_tabs_and_rows_are_clickable() {
    let (_dir, mut app) = app_with_view("list", 120, 40);
    let (x, y) = center_of(&app, HitAction::SidebarTab(1));
    click(&mut app, x, y);
    assert_eq!(app.sidebar_page, 1);

    draw(&mut app, 120, 40);
    let (x, y) = center_of(&app, HitAction::SidebarTab(0));
    click(&mut app, x, y);
    assert_eq!(app.sidebar_page, 0);

    draw(&mut app, 120, 40);
    let expected = app.items[1].id;
    let (x, y) = center_of(&app, HitAction::SidebarRow(1));
    click(&mut app, x, y);
    assert_eq!(app.selection, expected);
}

#[test]
fn metric_tabs_switch_the_metric() {
    let (_dir, mut app) = app_with_view("map", 120, 40);
    assert_eq!(app.state.metric, Metric::Disk);
    let (x, y) = center_of(&app, HitAction::MetricTab(1));
    click(&mut app, x, y);
    draw(&mut app, 120, 40);
    assert_eq!(app.state.metric, Metric::Apparent);
    let (x, y) = center_of(&app, HitAction::MetricTab(2));
    click(&mut app, x, y);
    assert_eq!(app.state.metric, Metric::Files);
}

#[test]
fn filter_field_opens_and_clears() {
    let (_dir, mut app) = app_with_view("list", 120, 40);
    let (x, y) = center_of(&app, HitAction::FilterOpen);
    click(&mut app, x, y);
    assert!(app.filter_input.is_some());

    // Apply a filter, then clear it from the chip's cross.
    app.filter = Some("a".to_string());
    app.filter_input = None;
    app.refresh_view(20);
    draw(&mut app, 120, 40);
    let (x, y) = center_of(&app, HitAction::FilterClear);
    click(&mut app, x, y);
    assert!(app.filter.is_none());
}

#[test]
fn sidebar_tab_regions_sit_on_the_rendered_labels() {
    let (_dir, mut app) = app_with_view("list", 120, 40);
    let (rect, _) = app
        .hit_regions
        .iter()
        .find(|(_, action)| *action == HitAction::SidebarTab(1))
        .copied()
        .expect("details tab is clickable");
    let backend = TestBackend::new(120, 40);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| ui::draw(frame, &mut app)).unwrap();
    let buffer = terminal.backend().buffer();
    let label: String = (rect.x..rect.x + rect.width)
        .map(|x| buffer[(x, rect.y)].symbol())
        .collect();
    assert_eq!(label, "Details");
}

#[test]
fn breadcrumb_clicks_navigate_up() {
    let (_dir, mut app) = app_with_view("list", 120, 40);
    let child = app.items[0].id;
    app.enter();
    draw(&mut app, 120, 40);
    assert_eq!(app.current, child);
    let (x, y) = center_of(&app, HitAction::Breadcrumb(0));
    click(&mut app, x, y);
    assert_eq!(app.current, 0);
}

#[test]
fn map_tiles_are_clickable_and_click_again_enters() {
    let (_dir, mut app) = app_with_view("map", 120, 40);
    // Pick a point and resolve which tile is actually on top there (children cover parents).
    let point = app
        .hit_regions
        .iter()
        .find_map(|(rect, action)| match action {
            HitAction::MapTile(id) if *id > 0 => {
                let p = (rect.x + rect.width / 2, rect.y + rect.height / 2);
                match app.hit_at(p) {
                    Some(HitAction::MapTile(top)) if top == *id => Some((p, top)),
                    _ => None,
                }
            }
            _ => None,
        })
        .expect("a tile is directly clickable");
    let (p, id) = point;
    // A directory tile can be opened by clicking it twice.
    let is_dir = app
        .map_nodes
        .iter()
        .find(|node| node.id == id)
        .map(|node| node.kind.is_dir())
        .unwrap_or(false);
    click(&mut app, p.0, p.1);
    assert_eq!(app.selection, id);
    if is_dir {
        click(&mut app, p.0, p.1);
        assert_eq!(app.current, id, "a double click on a folder opens it");
    }
}

#[test]
fn right_click_opens_the_context_menu_and_clicks_run_items() {
    let (_dir, mut app) = app_with_view("list", 120, 40);
    let row = app
        .hit_regions
        .iter()
        .find(|(_, action)| *action == HitAction::ListRow(0))
        .map(|(rect, _)| *rect)
        .unwrap();
    app.on_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Right),
        column: row.x + 2,
        row: row.y,
        modifiers: KeyModifiers::NONE,
    });
    assert!(app.context_menu.is_some());
    draw(&mut app, 120, 40);
    // The "Mark" entry is clickable.
    let mark_index = app
        .context_menu
        .as_ref()
        .unwrap()
        .items()
        .iter()
        .position(|(_, label)| *label == "Mark")
        .unwrap();
    let (x, y) = center_of(&app, HitAction::ContextItem(mark_index));
    click(&mut app, x, y);
    assert!(app.context_menu.is_none());
    assert_eq!(app.marks.len(), 1);
}

#[test]
fn review_rows_and_buttons_are_clickable() {
    let (dir, mut app) = app_with_view("list", 120, 40);
    // SAFETY: isolated Trash for this test binary.
    unsafe {
        std::env::set_var("XDG_DATA_HOME", dir.path().join("xdg"));
    }
    app.selection = app.items[0].id;
    app.toggle_mark();
    app.open_review();
    draw(&mut app, 120, 40);
    assert!(
        app.hit_regions
            .iter()
            .any(|(_, a)| matches!(a, HitAction::ReviewRow(0)))
    );
    // Clicking "Move to Trash" starts the removal.
    let (x, y) = center_of(&app, HitAction::ReviewTrash);
    click(&mut app, x, y);
    unsafe {
        std::env::remove_var("XDG_DATA_HOME");
    }
    assert!(
        app.removal.is_some() || app.removal_result.is_some() || app.message.contains("changed")
    );
}

#[test]
fn confirm_modal_buttons_are_clickable() {
    let (_dir, mut app) = app_with_view("list", 120, 40);
    app.confirm = Some(disktree_tui::app::ConfirmState {
        kind: disktree_tui::app::ConfirmKind::QuitWithMarks { marks: 1 },
        input: disktree_tui::app::InputState::new("QUIT"),
        message: "Quit?".to_string(),
    });
    draw(&mut app, 120, 40);
    let (x, y) = center_of(&app, HitAction::ConfirmSubmit);
    click(&mut app, x, y);
    assert!(app.should_quit, "clicking confirm submits the typed word");
}

#[test]
fn wheel_over_the_map_does_not_move_the_list_selection() {
    let (_dir, mut app) = app_with_view("map", 120, 40);
    let before = app.selection;
    let rect: Rect = app.map_rect;
    app.on_mouse(MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: rect.x + rect.width / 2,
        row: rect.y + rect.height / 2,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(app.selection, before);
}

#[test]
fn wheel_over_the_list_scrolls_it() {
    let (_dir, mut app) = app_with_view("list", 120, 40);
    let before = app.selected_index;
    app.on_mouse(MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 20,
        row: 10,
        modifiers: KeyModifiers::NONE,
    });
    assert!(app.selected_index > before);
}

#[test]
fn drag_pans_a_zoomed_map_and_a_click_does_not() {
    let (_dir, mut app) = app_with_view("map", 120, 40);
    app.zoom_map_in();
    let pan_before = app.map_pan;
    let rect = app.map_rect;
    let (x, y) = (rect.x + 2, rect.y + 2);
    draw(&mut app, 120, 40);
    app.on_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    });
    app.on_mouse(MouseEvent {
        kind: MouseEventKind::Drag(MouseButton::Left),
        column: x + 6,
        row: y + 3,
        modifiers: KeyModifiers::NONE,
    });
    app.on_mouse(MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        column: x + 6,
        row: y + 3,
        modifiers: KeyModifiers::NONE,
    });
    assert_ne!(app.map_pan, pan_before, "drag pans the map");
    assert!(app.drag.is_none(), "the drag ends on release");
}

#[test]
fn clicking_empty_space_closes_help() {
    let (_dir, mut app) = app_with_view("list", 120, 40);
    app.show_help = true;
    draw(&mut app, 120, 40);
    // Click inside the help popup dismisses it.
    let (x, y) = center_of(&app, HitAction::Dismiss);
    click(&mut app, x, y);
    assert!(!app.show_help);
}
