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
use crate::model::Metric;

/// Props shared by UI components: a reference to the application state.
#[derive(Props)]
pub struct AppProps {
    pub app: Option<Arc<Mutex<App>>>,
}

impl Default for AppProps {
    fn default() -> Self {
        Self { app: None }
    }
}

/// Props for a metric tab button.
#[derive(Props)]
pub struct MetricTabProps {
    pub app: Option<Arc<Mutex<App>>>,
    pub metric: Metric,
    pub label: &'static str,
}

impl Default for MetricTabProps {
    fn default() -> Self {
        Self {
            app: None,
            metric: Metric::default(),
            label: "",
        }
    }
}

/// Props for a status bar button.
#[derive(Props)]
pub struct StatusButtonProps {
    pub app: Option<Arc<Mutex<App>>>,
    pub action: StatusAction,
    pub label: &'static str,
}

impl Default for StatusButtonProps {
    fn default() -> Self {
        Self {
            app: None,
            action: StatusAction::default(),
            label: "",
        }
    }
}

/// Props for a sidebar tab button.
#[derive(Props)]
pub struct TabButtonProps {
    pub label: &'static str,
}

impl Default for TabButtonProps {
    fn default() -> Self {
        Self { label: "" }
    }
}

/// Props for the treemap.
#[derive(Props)]
pub struct TreemapProps {
    pub app: Option<Arc<Mutex<App>>>,
}

impl Default for TreemapProps {
    fn default() -> Self {
        Self { app: None }
    }
}

/// Props for the status bar.
#[derive(Props)]
pub struct StatusBarProps {
    pub app: Option<Arc<Mutex<App>>>,
}

impl Default for StatusBarProps {
    fn default() -> Self {
        Self { app: None }
    }
}

/// Status of a button click.
#[derive(Default, Copy, Clone)]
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
                Text(content: " / filter… ", color: Color::DarkGrey)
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
    let handler = move |_| {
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
fn Sidebar(hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let _hooks = hooks;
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
fn TabButton(hooks: Hooks, props: &TabButtonProps) -> impl Into<AnyElement<'static>> {
    let _hooks = hooks;
    let _label = props.label;
    let handler = move |_| {};

    element! {
        Button(handler: handler, has_focus: false) {
            Text(content: format!(" {} ", _label))
        }
    }
}

/// Main area: treemap or list.
#[component]
fn MainArea(hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let _hooks = hooks;
    let app = props.app.clone().unwrap();

    element! {
        Box(flex_direction: FlexDirection::Column, height: 100pct, padding_left: 1, padding_right: 1) {
            Box(height: 100pct, border_style: BorderStyle::Round) {
                Treemap(app: Some(app.clone()))
            }
        }
    }
}

/// Treemap visualization.
#[component]
fn Treemap(hooks: Hooks, props: &TreemapProps) -> impl Into<AnyElement<'static>> {
    let _hooks = hooks;
    let _app = props.app.clone().unwrap();

    element! {
        Box(height: 100pct, border_style: BorderStyle::Round) {
            Text(content: "Treemap visualization")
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
    let handler = move |_| {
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
