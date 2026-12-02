//! iocraft-based UI for dtui.
//!
//! Declarative React-like UI replacing the ratatui-based `ui.rs`. The `App` struct
//! remains the source of truth for application state; iocraft components render from
//! it and call into it for user actions.

use std::sync::Arc;
use std::sync::Mutex;

use crossterm::event::KeyEventKind;
use iocraft::prelude::*;

use crate::app::App;
use crate::model::{format_bytes, format_count, Metric, NodeKind};
use crate::remove::RemovalMode;
use crate::theme::Theme;
use crate::treemap::TileNode;

/// Props shared by UI components: a reference to the application state.
#[derive(Default, Props)]
pub struct AppProps {
    pub app: Option<Arc<Mutex<App>>>,
}

/// Props for a metric tab button.
#[derive(Props, Default)]
pub struct MetricTabProps {
    pub app: Option<Arc<Mutex<App>>>,
    pub metric: Metric,
    pub label: &'static str,
}

/// Props for a status bar button.
#[derive(Props, Default)]
pub struct StatusButtonProps {
    pub app: Option<Arc<Mutex<App>>>,
    pub action: StatusAction,
    pub label: &'static str,
}

/// Props for a sidebar tab button.
#[derive(Props, Default)]
pub struct TabButtonProps {
    pub label: &'static str,
}

/// Props for the treemap.
#[derive(Props, Default)]
pub struct TreemapProps {
    pub app: Option<Arc<Mutex<App>>>,
}

/// Props for the status bar.
#[derive(Props, Default)]
pub struct StatusBarProps {
    pub app: Option<Arc<Mutex<App>>>,
}

/// Props for list view.
#[derive(Props, Default)]
pub struct ListViewProps {
    pub app: Option<Arc<Mutex<App>>>,
}

/// Props for breadcrumbs.
#[derive(Props, Default)]
pub struct BreadcrumbsProps {
    pub app: Option<Arc<Mutex<App>>>,
}

/// Status of a button click.
#[derive(Default, Copy, Clone, PartialEq)]
pub enum StatusAction {
    #[default]
    Enter,
    Space,
    R,
    Filter,
    Help,
    Quit,
}

/// Root component: owns the `App` state and runs the render loop.
#[component]
pub fn DtuiApp(mut hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let app = props.app.clone().unwrap();

    // Process terminal events (keyboard, mouse, resize)
    let app_events = app.clone();
    hooks.use_terminal_events(move |event| {
        let mut app = match app_events.lock() {
            Ok(a) => a,
            Err(_) => return,
        };
        match event {
            TerminalEvent::Key(key) if key.kind != KeyEventKind::Release => {
                let crossterm_key = crossterm::event::KeyEvent {
                    code: key.code,
                    modifiers: key.modifiers,
                    kind: key.kind,
                    state: crossterm::event::KeyEventState::NONE,
                };
                app.on_key(crossterm_key);
            }
            TerminalEvent::FullscreenMouse(mouse) => {
                let crossterm_mouse = crossterm::event::MouseEvent {
                    kind: mouse.kind,
                    modifiers: mouse.modifiers,
                    column: mouse.column,
                    row: mouse.row,
                };
                app.on_mouse(crossterm_mouse);
            }
            TerminalEvent::Resize(_, _) => {
                app.dirty = true;
            }
            _ => {}
        }
    });

    // Periodic tick to update scan progress, removals, etc.
    let app_tick = app.clone();
    hooks.use_future(async move {
        loop {
            {
                let mut app = app_tick.lock().unwrap();
                app.tick();
            }
            smol::Timer::after(std::time::Duration::from_millis(50)).await;
        }
    });

    element! {
        Box(flex_direction: FlexDirection::Column, height: 100pct) {
            TopBar(app: Some(app.clone()))
            Body(app: Some(app.clone()))
            StatusBar(app: Some(app.clone()))
            ReviewModal(app: Some(app.clone()))
        }
    }
}

/// Top bar: app title, breadcrumbs, metric tabs, filter field.
#[component]
fn TopBar(mut hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let app = props.app.clone().unwrap();
    let _filter_focused = hooks.use_state(|| false);

    element! {
        Box(flex_direction: FlexDirection::Column, height: 3) {
            Box(flex_direction: FlexDirection::Row, height: 1, padding_left: 1, padding_right: 1) {
                Box(background_color: Color::Green) {
                    Text(content: " dtui ", color: Color::Black, weight: Weight::Bold)
                }
                Text(content: "  ", color: Color::White)
            }
            Box(flex_direction: FlexDirection::Row, height: 1, padding_left: 1, padding_right: 1) {
                Breadcrumbs(app: Some(app.clone()))
                Box(flex_direction: FlexDirection::Row) {
                    MetricTab(app: Some(app.clone()), metric: Metric::Disk, label: "Disk")
                    MetricTab(app: Some(app.clone()), metric: Metric::Apparent, label: "Apparent")
                    MetricTab(app: Some(app.clone()), metric: Metric::Files, label: "Files")
                }
            }
        }
    }
}

/// A metric tab button.
#[component]
fn MetricTab(_hooks: Hooks, props: &MetricTabProps) -> impl Into<AnyElement<'static>> {
    let app = props.app.clone().unwrap();
    let metric = props.metric;
    let handler = move |_: ()| {
        let mut app = app.lock().unwrap();
        app.set_metric(metric.next());
    };

    element! {
        Button(handler: handler, has_focus: false) {
            Box(background_color: Color::DarkGrey) {
                Text(content: format!(" {} ", props.label), color: Color::White)
            }
        }
    }
}

/// Body: treemap or list view with sidebar.
#[component]
fn Body(_hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let app = props.app.clone().unwrap();

    element! {
        Box(flex_direction: FlexDirection::Column, height: 100pct) {
            Box(flex_direction: FlexDirection::Row, height: 100pct) {
                Sidebar(app: Some(app.clone()))
                MainArea(app: Some(app.clone()))
            }
        }
    }
}

/// Sidebar: Contents / Details / Disk pages.
#[component]
fn Sidebar(_hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let _app = props.app.clone().unwrap();

    element! {
        Box(width: 40, flex_direction: FlexDirection::Column, border_style: BorderStyle::Round) {
            Box(flex_direction: FlexDirection::Row, height: 1, padding_left: 1) {
                TabButton(label: "Contents")
                TabButton(label: "Details")
                TabButton(label: "Disk")
            }
            Box(height: 100pct, padding_left: 1, padding_right: 1) {
                Text(content: "Sidebar content")
            }
        }
    }
}

/// A sidebar tab button.
#[component]
fn TabButton(_hooks: Hooks, props: &TabButtonProps) -> impl Into<AnyElement<'static>> {
    let _label = props.label;
    let handler = move |_: ()| {};

    element! {
        Button(handler: handler, has_focus: false) {
            Text(content: format!(" {} ", _label))
        }
    }
}

/// Main area: treemap or list view.
#[component]
fn MainArea(hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let _hooks = hooks;
    let app = props.app.clone().unwrap();
    let view = app.lock().unwrap().state.view.clone();

    let main_content: AnyElement<'static> = if view == "list" {
        element! {
            ListView(app: app.clone())
        }.into()
    } else {
        element! {
            TreemapCanvas(app: app.clone())
        }.into()
    };

    element! {
        Box(flex_direction: FlexDirection::Column, height: 100pct, padding_left: 1, padding_right: 1) {
            Box(height: 100pct, border_style: BorderStyle::Round) {
                #(main_content)
            }
        }
    }
}

/// Custom canvas-drawing component for the treemap.
struct TreemapCanvas {
    app: Arc<Mutex<App>>,
}

impl Component for TreemapCanvas {
    type Props<'a> = TreemapCanvasProps;

    fn new(props: &Self::Props<'_>) -> Self {
        Self {
            app: props.app.clone().unwrap(),
        }
    }

    fn draw(&mut self, drawer: &mut ComponentDrawer<'_>) {
        let app = match self.app.lock() {
            Ok(a) => a,
            Err(_) => return,
        };

        let size = drawer.size();
        let mut canvas = drawer.canvas();

        // Clear background
        canvas.set_background_color(0, 0, size.width as usize, size.height as usize, Color::Black);

        // Get tiles from map_nodes via the projection
        let tiles: Vec<&TileNode> = app
            .map_nodes
            .iter()
            .filter(|t| t.id >= 0)
            .collect();

        if tiles.is_empty() {
            canvas.set_text(1, 1, "No data", CanvasTextStyle::default());
            return;
        }

        let area_w = size.width as usize;
        let area_h = size.height as usize;
        let total_size: u64 = tiles.iter().map(|t| t.size).sum();

        if total_size == 0 {
            canvas.set_text(1, 1, "No size data", CanvasTextStyle::default());
            return;
        }

        // Simple squarify-like layout
        let mut x = 0usize;
        let mut y = 0usize;
        let mut row_h = 0usize;
        let col_w = (area_w / 4).max(1);

        for tile in tiles.iter().take(100) {
            let tile_w = ((tile.size as f64 / total_size as f64) * area_w as f64) as usize;
            let tile_w = tile_w.clamp(1, col_w);
            let tile_h = row_h.max(1);

            if x + tile_w > area_w {
                x = 0;
                y += row_h;
                row_h = 0;
            }

            if y + tile_h > area_h {
                break;
            }

            let is_dir = tile.kind == NodeKind::Directory;
            let is_marked = app.marks.contains_node(tile.id);
            let is_selected = tile.id == app.selection;

            let fill_color = if is_marked {
                Color::Yellow
            } else if is_dir {
                Theme::category_color(crate::model::Category::Code)
            } else {
                Theme::category_color(crate::model::Category::Other)
            };

            canvas.set_background_color(x as isize, y as isize, tile_w, tile_h.max(1), fill_color);

            // Draw tile label if it fits
            if tile_w >= 8 && tile_h >= 2 {
                let name = tile.name.as_str();
                let display = if name.len() > tile_w - 2 {
                    let len = tile_w.saturating_sub(4).min(name.len());
                    format!("{}&hellip;", &name[..len])
                } else {
                    name.to_string()
                };
                let text_color = if is_marked { Color::Black } else { Color::White };
                let mut text_style = CanvasTextStyle::default();
                text_style.color = Some(text_color);
                text_style.weight = if is_selected { Weight::Bold } else { Weight::Normal };
                canvas.set_text((x + 1) as isize, y as isize, &display, text_style);
            }

            x += tile_w;
            row_h = row_h.max(tile_h);
        }

        // Draw path info at bottom
        let path_info = format!(" {} ", app.current_path().display());
        let mut path_style = CanvasTextStyle::default();
        path_style.color = Some(Color::White);
        path_style.weight = Weight::Normal;
        canvas.set_text(0, size.height.saturating_sub(1) as isize, &path_info, path_style);
    }
}

#[derive(Default, Props)]
struct TreemapCanvasProps {
    pub app: Option<Arc<Mutex<App>>>,
}

/// List view: shows files in a list with marks, sizes, names.
#[component]
fn ListView(_hooks: Hooks, props: &ListViewProps) -> impl Into<AnyElement<'static>> {
    let app = props.app.clone().unwrap();

    let app_guard = match app.lock() {
        Ok(a) => a,
        Err(_) => return element! {
            Box(height: 100pct, border_style: BorderStyle::Round) {
                Text(content: "Error loading app state", color: Color::Red)
            }
        },
    };

    let items = app_guard.items.clone();
    let _selection = app_guard.selection;
    let marks = app_guard.marks.clone();

    drop(app_guard);

    let list_items: Vec<AnyElement<'static>> = items
        .iter()
        .map(|node| {
            let app = props.app.clone().unwrap();
            let id = node.id;
            let is_marked = marks.contains_node(node.id);

            let app_for_click = app.clone();
            let handler = move |_: ()| {
                let mut app = app_for_click.lock().unwrap();
                app.navigate_to(id);
            };

            let size_str = format_bytes(node.size);
            let files_str = if node.files > 1 {
                format_count(node.files)
            } else {
                String::new()
            };

            let is_dir = node.kind == NodeKind::Directory;
            let mark_char = if is_marked { "✓ " } else { "  " };
            let dir_char = if is_dir { "📁 " } else { "📄 " };

            element! {
                Button(handler: handler, has_focus: false) {
                    Box(flex_direction: FlexDirection::Row, height: 1) {
                        Box(width: 4) {
                            Text(content: mark_char, color: if is_marked { Color::Yellow } else { Color::DarkGrey })
                        }
                        Box(width: 2) {
                            Text(content: dir_char, color: Color::Cyan)
                        }
                        Box(width: 20) {
                            Text(content: format!("{:width$}", node.name, width=18), color: Color::White)
                        }
                        Box(width: 12) {
                            Text(content: format!("{:width$}", size_str, width=10), color: Color::Green)
                        }
                        Box(width: 8) {
                            Text(content: format!("{:width$}", files_str, width=6), color: Color::Grey)
                        }
                    }
                }
            }.into()
        })
        .collect();

    element! {
        Box(height: 100pct, border_style: BorderStyle::Round) {
            #(list_items)
        }
    }
}

/// Status bar: mode, marks, message, clickable hint chips.
#[component]
fn StatusBar(hooks: Hooks, props: &StatusBarProps) -> impl Into<AnyElement<'static>> {
    let _hooks = hooks;
    let app_ref = props.app.clone().unwrap();

    element! {
        Box(height: 1, padding_left: 1, padding_right: 1, border_style: BorderStyle::Round) {
            Box(flex_direction: FlexDirection::Row, height: 1) {
                Text(content: " READY ", color: Color::DarkGrey)
                Box(flex_direction: FlexDirection::Row) {
                    StatusButton(app: Some(app_ref.clone()), label: " Enter open ", action: StatusAction::Enter)
                    StatusButton(app: Some(app_ref.clone()), label: " Space mark ", action: StatusAction::Space)
                    StatusButton(app: Some(app_ref.clone()), label: " R review ", action: StatusAction::R)
                    StatusButton(app: Some(app_ref.clone()), label: " / Filter ", action: StatusAction::Filter)
                    StatusButton(app: Some(app_ref.clone()), label: " ? Help ", action: StatusAction::Help)
                    StatusButton(app: Some(app_ref.clone()), label: " Q Quit ", action: StatusAction::Quit)
                }
            }
        }
    }
}

/// A clickable status bar button.
#[component]
fn StatusButton(hooks: Hooks, props: &StatusButtonProps) -> impl Into<AnyElement<'static>> {
    let _hooks = hooks;
    let app = props.app.clone().unwrap();
    let action = props.action;
    let handler = move |_: ()| {
        let mut app = app.lock().unwrap();
        match action {
            StatusAction::Enter => app.enter(),
            StatusAction::Space => app.toggle_mark(),
            StatusAction::R => app.open_review(),
            StatusAction::Filter => app.open_filter(),
            StatusAction::Help => app.show_help = true,
            StatusAction::Quit => app.should_quit = true,
        }
    };

    element! {
        Button(handler: handler, has_focus: false) {
            Text(content: props.label)
        }
    }
}

/// Breadcrumbs: clickable path navigation.
#[component]
fn Breadcrumbs(_hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let app = props.app.clone().unwrap();

    let ancestors = app.lock().unwrap().ancestors();

    let mut crumbs: Vec<AnyElement<'static>> = Vec::new();
    for (i, (label, id)) in ancestors.iter().enumerate() {
        let app = props.app.clone().unwrap();
        let id = *id;
        let label = label.clone();
        let handler = move |_: ()| {
            let mut app = app.lock().unwrap();
            app.navigate_to(id);
        };
        if i > 0 {
            crumbs.push(element! {
                Text(content: " > ", color: Color::DarkGrey)
            }.into());
        }
        crumbs.push(element! {
            Button(handler: handler, has_focus: false) {
                Text(content: format!(" {} ", label), color: Color::White)
            }
        }.into());
    }

    element! {
        Box(flex_direction: FlexDirection::Row, height: 1, padding_left: 0, padding_right: 0) {
            #(crumbs)
        }
    }
}

/// Review modal: shows marked items with Trash/Permanent deletion options.
#[component]
fn ReviewModal(_hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let app = props.app.clone().unwrap();

    let review = app.lock().unwrap().review.clone();
    let review = match review {
        Some(r) => r,
        None => return element! {
            Box(height: 100pct, width: 100pct) {
                Text(content: "")
            }
        },
    };

    let items: Vec<&crate::marks::Mark> = review.items.iter().collect();
    let total_size: u64 = items.iter().map(|i| i.size).sum();
    let total_files: u64 = items.iter().map(|i| i.files).sum();

    let app_for_trash = app.clone();
    let trash_handler = move |_: ()| {
        let mut app = app_for_trash.lock().unwrap();
        app.start_removal(RemovalMode::Trash);
    };

    let app_for_perm = app.clone();
    let perm_handler = move |_: ()| {
        let mut app = app_for_perm.lock().unwrap();
        app.start_removal(RemovalMode::Permanent);
    };

    let app_for_close = app.clone();
    element! {
        Box(flex_direction: FlexDirection::Column, height: 100pct, width: 100pct) {
            Box(background_color: Color::DarkGrey) {
                Text(content: format!(" Review - {} items · {} files · {} ", items.len(), total_files, format_bytes(total_size)), color: Color::White, weight: Weight::Bold)
            }
            Box(height: 100pct, padding_left: 1, padding_right: 1) {
                #(items.iter().map(|item| {
                    let item_name = item.name();
                    element! {
                        Box(flex_direction: FlexDirection::Row, height: 1) {
                            Text(content: "✓ ", color: Color::Yellow)
                            Text(content: format!("{:width$}", item_name, width=40), color: Color::White)
                            Text(content: format!("{:width$}", format_bytes(item.size), width=12), color: Color::Green)
                        }
                    }
                }))
            }
            Box(height: 1, padding_left: 1, padding_right: 1) {
                Box(flex_direction: FlexDirection::Row) {
                    Button(handler: trash_handler, has_focus: false) {
                        Box(background_color: Color::Green) {
                            Text(content: " Enter Move to Trash ", color: Color::Black, weight: Weight::Bold)
                        }
                    }
                    Button(handler: perm_handler, has_focus: false) {
                        Box(background_color: Color::Red) {
                            Text(content: " D Permanent ", color: Color::White, weight: Weight::Bold)
                        }
                    }
                    Button(handler: move |_: ()| {
                        let mut app = app_for_close.lock().unwrap();
                        app.review = None;
                    }, has_focus: false) {
                        Text(content: " Esc back ", color: Color::White)
                    }
                }
            }
        }
    }
}
