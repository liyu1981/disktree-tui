//! iocraft-based UI for dtui.
//!
//! Declarative React-like UI replacing the ratatui-based `ui.rs`. The `App` struct
//! remains the source of truth for application state; iocraft components render from
//! it and call into it for user actions.

use std::sync::Arc;
use std::sync::Mutex;

use iocraft::prelude::*;

use crate::app::App;

/// Props shared by UI components: a reference to the application state.
pub struct AppProps {
    pub app: Option<Arc<Mutex<App>>>,
}

impl Default for AppProps {
    fn default() -> Self {
        Self { app: None }
    }
}

unsafe impl Props for AppProps {}

/// Root component: owns the `App` state and renders the full UI.
#[component]
pub fn DtuiApp(mut hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let app = props.app.as_ref().unwrap().clone();
    hooks.use_terminal_events(|_event| {});

    element! {
        Box(flex_direction: FlexDirection::Column, height: 100pct) {
            TopBar(app: app.clone())
            Body(app: app.clone())
            StatusBar(app: app.clone())
        }
    }
}

/// Top bar: app title, breadcrumb area, metric tabs, filter.
#[component]
pub fn TopBar(mut hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let _app = props.app.as_ref().unwrap().clone();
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
                    Button(handler: move |_| {}, has_focus: false) {
                        Box(background_color: Color::DarkGrey) {
                            Text(content: " Disk ", color: Color::White)
                        }
                    }
                    Button(handler: move |_| {}, has_focus: false) {
                        Box(background_color: Color::DarkGrey) {
                            Text(content: " Apparent ", color: Color::White)
                        }
                    }
                    Button(handler: move |_| {}, has_focus: false) {
                        Box(background_color: Color::DarkGrey) {
                            Text(content: " Files ", color: Color::White)
                        }
                    }
                }
            }
        }
    }
}

/// Body: treemap or list view with sidebar.
#[component]
pub fn Body(hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let _hooks = hooks;
    let app = props.app.as_ref().unwrap().clone();

    element! {
        Box(flex_direction: FlexDirection::Column, height: 100pct) {
            Box(flex_direction: FlexDirection::Row, height: 100pct) {
                Sidebar(app: app.clone())
                MainArea(app: app.clone())
            }
        }
    }
}

/// Sidebar: Contents / Details / Disk pages.
#[component]
pub fn Sidebar(hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let _hooks = hooks;
    let _app = props.app.as_ref().unwrap().clone();

    element! {
        Box(width: 40, flex_direction: FlexDirection::Column, border_style: BorderStyle::Round) {
            Box(flex_direction: FlexDirection::Row, height: 1, padding_left: 1) {
                Button(handler: move |_| {}, has_focus: false) {
                    Text(content: " Contents ")
                }
                Button(handler: move |_| {}, has_focus: false) {
                    Text(content: " Details ")
                }
                Button(handler: move |_| {}, has_focus: false) {
                    Text(content: " Disk ")
                }
            }
            Box(height: 100pct, padding_left: 1, padding_right: 1) {
                Text(content: "Sidebar content")
            }
        }
    }
}

/// Main area: treemap or list.
#[component]
pub fn MainArea(hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let _hooks = hooks;
    let _app = props.app.as_ref().unwrap().clone();

    element! {
        Box(flex_direction: FlexDirection::Column, height: 100pct, padding_left: 1, padding_right: 1) {
            Box(height: 100pct, border_style: BorderStyle::Round) {
                Text(content: "Map/List content")
            }
        }
    }
}

/// Status bar: mode, marks, message, clickable hint chips.
#[component]
pub fn StatusBar(hooks: Hooks, props: &AppProps) -> impl Into<AnyElement<'static>> {
    let _hooks = hooks;
    let _app = props.app.as_ref().unwrap().clone();

    element! {
        Box(height: 1, padding_left: 1, padding_right: 1, border_style: BorderStyle::Round) {
            Box(flex_direction: FlexDirection::Row, height: 1) {
                Text(content: " READY ", color: Color::DarkGrey)
                Box(flex_direction: FlexDirection::Row) {
                    Button(handler: move |_| {}, has_focus: false) {
                        Text(content: " Enter open ")
                    }
                    Button(handler: move |_| {}, has_focus: false) {
                        Text(content: " Space mark ")
                    }
                    Button(handler: move |_| {}, has_focus: false) {
                        Text(content: " R review ")
                    }
                    Button(handler: move |_| {}, has_focus: false) {
                        Text(content: " / Filter ")
                    }
                    Button(handler: move |_| {}, has_focus: false) {
                        Text(content: " ? Help ")
                    }
                    Button(handler: move |_| {}, has_focus: false) {
                        Text(content: " Q Quit ")
                    }
                }
            }
        }
    }
}
