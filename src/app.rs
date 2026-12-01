use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, TryRecvError, bounded};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

use crate::cli::Options;
use crate::index::Index;
use crate::model::{Node, NodeId, format_bytes};
use crate::platform::{self, DiskSpace};
use crate::scan::{self, ProgressSnapshot, ScanOptions, ScanProgress, ScanResult};
use crate::state::{PersistentState, state_path};
use crate::theme::Theme;
use crate::treemap::TileNode;

pub struct ScanHandle {
    pub progress: Arc<ScanProgress>,
    rx: Receiver<WorkerEvent>,
    _join: thread::JoinHandle<()>,
}

enum WorkerEvent {
    Done(Result<ScanResult, String>),
}

pub struct InputState {
    pub text: String,
    pub cursor: usize,
}

impl InputState {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let cursor = text.chars().count();
        Self { text, cursor }
    }

    pub fn insert(&mut self, ch: char) {
        let byte = char_to_byte(&self.text, self.cursor);
        self.text.insert(byte, ch);
        self.cursor += 1;
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let end = char_to_byte(&self.text, self.cursor);
        let start = char_to_byte(&self.text, self.cursor - 1);
        self.text.replace_range(start..end, "");
        self.cursor -= 1;
    }

    pub fn delete(&mut self) {
        if self.cursor >= self.text.chars().count() {
            return;
        }
        let start = char_to_byte(&self.text, self.cursor);
        let end = char_to_byte(&self.text, self.cursor + 1);
        self.text.replace_range(start..end, "");
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.text.chars().count());
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.text.chars().count();
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }
}

fn char_to_byte(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}

pub struct App {
    pub options: Options,
    pub state: PersistentState,
    pub state_path: PathBuf,
    pub theme: Theme,
    pub index: Option<Index>,
    pub root: Option<Node>,
    pub current: NodeId,
    pub selection: NodeId,
    pub items: Vec<Node>,
    pub items_offset: usize,
    pub total_items: u64,
    pub selected_index: usize,
    pub filter: Option<String>,
    pub filter_input: Option<InputState>,
    pub path_input: Option<InputState>,
    pub show_help: bool,
    pub message: String,
    pub should_quit: bool,
    pub scan: Option<ScanHandle>,
    pub progress: Option<ProgressSnapshot>,
    pub disk: Option<DiskSpace>,
    pub map_nodes: Vec<TileNode>,
    pub history_back: Vec<NodeId>,
    pub history_forward: Vec<NodeId>,
    pub last_list_height: usize,
    pub dirty: bool,
    pub list_rect: Rect,
    pub tile_hits: Vec<(Rect, NodeId)>,
    pub last_click: Option<(Instant, NodeId)>,
    pub sidebar_page: u8,
}

impl App {
    fn blank(options: Options) -> Self {
        let state_file = options.state.clone().unwrap_or_else(state_path);
        let state = PersistentState::load(&state_file);
        let theme = theme_for(&options, &state);
        Self {
            options,
            state,
            state_path: state_file,
            theme,
            index: None,
            root: None,
            current: 0,
            selection: 0,
            items: Vec::new(),
            items_offset: 0,
            total_items: 0,
            selected_index: 0,
            filter: None,
            filter_input: None,
            path_input: None,
            show_help: false,
            message: String::new(),
            should_quit: false,
            scan: None,
            progress: None,
            disk: None,
            map_nodes: Vec::new(),
            history_back: Vec::new(),
            history_forward: Vec::new(),
            last_list_height: 0,
            dirty: true,
            list_rect: Rect::default(),
            tile_hits: Vec::new(),
            last_click: None,
            sidebar_page: 0,
        }
    }

    pub fn new(options: Options) -> Self {
        let mut app = Self::blank(options);
        let path = app.initial_path();
        app.start_scan(path);
        app
    }

    /// Build an app around an already completed scan. Useful for tests and
    /// for restoring a saved index in a future phase.
    pub fn with_result(options: Options, result: ScanResult) -> Self {
        let mut app = Self::blank(options);
        app.apply_scan_result(result);
        app
    }

    fn apply_scan_result(&mut self, result: ScanResult) {
        self.index = Some(result.index);
        self.current = 0;
        self.selection = 0;
        self.selected_index = 0;
        self.items_offset = 0;
        self.history_back.clear();
        self.history_forward.clear();
        self.root = self.index.as_ref().and_then(|index| index.root().ok());
        if let Some(root) = &self.root {
            self.state.last_path = Some(PathBuf::from(&root.name));
            self.disk = platform::disk_space(&PathBuf::from(&root.name)).ok();
        }
        self.filter = None;
        self.refresh_view(self.last_list_height.max(20));
        self.message = if result.error_count > 0 {
            format!(
                "Scan complete · {} unreadable paths; totals exclude them.",
                result.error_count
            )
        } else {
            "Scan complete.".to_string()
        };
        if result.skipped_mounts > 0 {
            self.message
                .push_str(&format!(" {} mount(s) skipped.", result.skipped_mounts));
        }
        let _ = self.save_state();
        self.dirty = true;
    }

    pub fn initial_path(&self) -> PathBuf {
        self.options
            .path
            .clone()
            .or_else(|| std::env::var_os("DISKTREE_ROOT").map(PathBuf::from))
            .or_else(|| self.state.last_path.clone())
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("/"))
    }

    pub fn start_scan(&mut self, path: PathBuf) {
        if let Some(old) = self.scan.take() {
            old.progress.cancel();
        }
        let progress = Arc::new(ScanProgress::new());
        let (tx, rx) = bounded(1);
        let scan_progress = Arc::clone(&progress);
        let threads = if self.options.threads == 0 {
            ScanOptions::default().threads
        } else {
            self.options.threads
        };
        let path_for_thread = path.clone();
        let join = thread::spawn(move || {
            let result = scan::scan(
                path_for_thread,
                ScanOptions { threads },
                Arc::clone(&scan_progress),
            )
            .map_err(|error| error.to_string());
            let _ = tx.send(WorkerEvent::Done(result));
        });
        self.progress = Some(progress.snapshot());
        self.message = format!("Scanning {}…", path.display());
        self.scan = Some(ScanHandle {
            progress,
            rx,
            _join: join,
        });
        self.dirty = true;
    }

    pub fn cancel_scan(&mut self) {
        if let Some(scan) = &self.scan {
            scan.progress.cancel();
            self.message = "Cancelling scan…".to_string();
        }
    }

    pub fn tick(&mut self) {
        if let Some(scan) = &self.scan {
            self.progress = Some(scan.progress.snapshot());
            self.dirty = true;
        }
        let event = self
            .scan
            .as_ref()
            .and_then(|scan| match scan.rx.try_recv() {
                Ok(event) => Some(event),
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => None,
            });
        let Some(WorkerEvent::Done(result)) = event else {
            return;
        };
        self.scan = None;
        match result {
            Ok(result) if result.cancelled => {
                self.message = "Scan cancelled.".to_string();
            }
            Ok(result) => self.apply_scan_result(result),
            Err(error) => {
                self.message = format!("Scan failed: {error}");
            }
        }
        self.dirty = true;
    }

    pub fn refresh_view(&mut self, list_height: usize) {
        self.last_list_height = list_height;
        let Some(index) = self.index.as_ref() else {
            return;
        };
        let limit = list_height.max(10) + 40;
        let total = index
            .child_count(self.current, self.filter.as_deref(), self.state.hidden)
            .unwrap_or(0);
        self.total_items = total;
        let max_index = total.saturating_sub(1) as usize;
        self.selected_index = self.selected_index.min(max_index);
        let max_offset = total.saturating_sub(limit as u64) as usize;
        let offset = self.selected_index.saturating_sub(20).min(max_offset);
        let items = index
            .children_page(
                self.current,
                self.state.sort,
                self.state.metric,
                offset,
                limit,
                self.filter.as_deref(),
                self.state.hidden,
                self.state.reverse,
            )
            .unwrap_or_default();
        self.items_offset = offset;
        self.items = items;
        if !self.items.is_empty() {
            let index_in_items = self
                .selected_index
                .saturating_sub(self.items_offset)
                .min(self.items.len() - 1);
            self.selection = self.items[index_in_items].id;
        } else {
            self.selection = self.current;
        }
        self.map_nodes = index
            .preview(
                self.current,
                self.state.metric,
                240,
                self.state.hidden,
                self.filter.as_deref(),
                self.state.depth,
            )
            .unwrap_or_default();
        self.dirty = true;
    }

    pub fn current_node(&self) -> Option<Node> {
        self.index.as_ref()?.node(self.current).ok().flatten()
    }

    pub fn selected_node(&self) -> Option<Node> {
        self.index.as_ref()?.node(self.selection).ok().flatten()
    }

    pub fn root_path(&self) -> PathBuf {
        self.root
            .as_ref()
            .map(|root| PathBuf::from(&root.name))
            .unwrap_or_default()
    }

    pub fn current_path(&self) -> PathBuf {
        self.index
            .as_ref()
            .and_then(|index| index.path(self.current).ok())
            .unwrap_or_else(|| self.root_path())
    }

    pub fn selected_path(&self) -> PathBuf {
        self.index
            .as_ref()
            .and_then(|index| index.path(self.selection).ok())
            .unwrap_or_else(|| self.current_path())
    }

    pub fn percent_of_root(&self, node: &Node) -> f64 {
        let total = self.root.as_ref().map(|root| root.size).unwrap_or(0);
        if total == 0 {
            0.0
        } else {
            node.size as f64 * 100.0 / total as f64
        }
    }

    pub fn move_selection(&mut self, delta: i64) {
        if self.total_items == 0 {
            return;
        }
        let max = self.total_items.saturating_sub(1) as i64;
        let next = (self.selected_index as i64 + delta).clamp(0, max) as usize;
        self.selected_index = next;
        self.refresh_view(self.last_list_height);
    }

    pub fn page(&mut self, delta: i64) {
        let page = self.last_list_height.saturating_sub(2).max(1) as i64;
        self.move_selection(delta * page);
    }

    pub fn first(&mut self) {
        self.selected_index = 0;
        self.refresh_view(self.last_list_height);
    }

    pub fn last(&mut self) {
        self.selected_index = self.total_items.saturating_sub(1) as usize;
        self.refresh_view(self.last_list_height);
    }

    pub fn enter(&mut self) {
        let Some(node) = self.selected_node() else {
            return;
        };
        if node.kind.is_dir() && node.id != self.current {
            self.history_back.push(self.current);
            self.history_forward.clear();
            self.current = node.id;
            self.selected_index = 0;
            self.filter = None;
            self.refresh_view(self.last_list_height);
            self.message = format!("Opened {}", node.name);
        } else if !node.kind.is_dir() {
            self.message = format!("{} · {}", node.name, format_bytes(node.size));
        }
    }

    pub fn go_parent(&mut self) {
        let Some(current) = self.current_node() else {
            return;
        };
        if let Some(parent) = current.parent {
            self.history_back.push(self.current);
            self.history_forward.clear();
            self.current = parent;
            self.selected_index = 0;
            self.filter = None;
            self.refresh_view(self.last_list_height);
        } else {
            self.message = "Already at the scan root.".to_string();
        }
    }

    pub fn history_back(&mut self) {
        if let Some(previous) = self.history_back.pop() {
            self.history_forward.push(self.current);
            self.current = previous;
            self.selected_index = 0;
            self.refresh_view(self.last_list_height);
        }
    }

    pub fn history_forward(&mut self) {
        if let Some(next) = self.history_forward.pop() {
            self.history_back.push(self.current);
            self.current = next;
            self.selected_index = 0;
            self.refresh_view(self.last_list_height);
        }
    }

    pub fn save_state(&mut self) -> anyhow::Result<()> {
        self.state.last_path = Some(self.current_path());
        self.state.theme = if self.options.no_color {
            "mono".to_string()
        } else {
            self.options.theme.clone()
        };
        self.state.save(&self.state_path)
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        if key.kind != crossterm::event::KeyEventKind::Press {
            return;
        }
        if self.path_input.is_some() {
            self.handle_path_input(key);
            return;
        }
        if self.filter_input.is_some() {
            self.handle_filter_input(key);
            return;
        }
        if self.show_help {
            match key.code {
                KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::F(1) => {
                    self.show_help = false;
                }
                _ => {}
            }
            return;
        }

        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.should_quit = true;
            }
            KeyCode::Char('?') | KeyCode::F(1) => self.show_help = true,
            KeyCode::Esc => {
                if self.filter.is_some() {
                    self.filter = None;
                    self.selected_index = 0;
                    self.refresh_view(self.last_list_height);
                    self.message = "Filter cleared.".to_string();
                } else if self.scan.is_some() {
                    self.cancel_scan();
                }
            }
            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                let path = self.root_path();
                self.start_scan(path);
            }
            KeyCode::Char('p') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.path_input = Some(InputState::new(self.root_path().display().to_string()));
            }
            KeyCode::Char('l') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.path_input = Some(InputState::new(self.root_path().display().to_string()));
            }
            KeyCode::Char('p') => {
                self.path_input = Some(InputState::new(self.root_path().display().to_string()));
            }
            KeyCode::Char('m') => {
                self.state.metric = self.state.metric.next();
                self.selected_index = 0;
                self.refresh_view(self.last_list_height);
                self.message = format!("Metric: {}", self.state.metric.label());
            }
            KeyCode::Char('H') => {
                self.state.hidden = !self.state.hidden;
                self.selected_index = 0;
                self.refresh_view(self.last_list_height);
                self.message = format!(
                    "Hidden files: {}",
                    if self.state.hidden { "shown" } else { "hidden" }
                );
            }
            KeyCode::Char('1') => self.set_depth(1),
            KeyCode::Char('2') => self.set_depth(2),
            KeyCode::Char('3') => self.set_depth(3),
            KeyCode::Char('s') => {
                self.state.sort = self.state.sort.next();
                self.selected_index = 0;
                self.refresh_view(self.last_list_height);
                self.message = format!("Sort: {}", self.state.sort.label());
            }
            KeyCode::Char('S') => {
                self.state.reverse = !self.state.reverse;
                self.refresh_view(self.last_list_height);
                self.message = format!("Reverse: {}", self.state.reverse);
            }
            KeyCode::Char('/') => {
                self.filter_input = Some(InputState::new(self.filter.clone().unwrap_or_default()));
            }
            KeyCode::Char('v') => {
                self.state.view = if self.state.view == "map" {
                    "list".to_string()
                } else {
                    "map".to_string()
                };
            }
            KeyCode::Tab => {
                self.sidebar_page = (self.sidebar_page + 1) % 3;
            }
            KeyCode::BackTab => {
                self.sidebar_page = (self.sidebar_page + 2) % 3;
            }
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::PageDown => self.page(1),
            KeyCode::PageUp => self.page(-1),
            KeyCode::Char('g') => self.first(),
            KeyCode::Char('G') => self.last(),
            KeyCode::Enter => self.enter(),
            KeyCode::Backspace => self.go_parent(),
            KeyCode::Left if key.modifiers.contains(KeyModifiers::ALT) => self.history_back(),
            KeyCode::Right if key.modifiers.contains(KeyModifiers::ALT) => self.history_forward(),
            _ => {}
        }
        self.dirty = true;
    }

    fn set_depth(&mut self, depth: u8) {
        self.state.depth = depth.clamp(1, 3);
        self.refresh_view(self.last_list_height);
        self.message = format!("Map depth: {}", self.state.depth);
    }

    pub fn cell_aspect(&self) -> f64 {
        2.0
    }

    pub fn on_mouse(&mut self, mouse: MouseEvent) {
        match mouse.kind {
            MouseEventKind::ScrollDown => self.move_selection(3),
            MouseEventKind::ScrollUp => self.move_selection(-3),
            MouseEventKind::Down(MouseButton::Left) => {
                let point = (mouse.column, mouse.row);
                if contains(self.list_rect, point)
                    && self.list_rect.height > 0
                    && self.state.view == "list"
                {
                    let row = mouse.row.saturating_sub(self.list_rect.y + 1) as usize;
                    let index = self.items_offset + row;
                    if (index as u64) < self.total_items {
                        self.selected_index = index;
                        self.refresh_view(self.last_list_height);
                    }
                    return;
                }
                if let Some(id) = self
                    .tile_hits
                    .iter()
                    .rev()
                    .find(|(rect, _)| contains(*rect, point))
                    .map(|(_, id)| *id)
                {
                    let now = Instant::now();
                    let double = self
                        .last_click
                        .map(|(when, last)| {
                            last == id && now.duration_since(when) < Duration::from_millis(400)
                        })
                        .unwrap_or(false);
                    self.last_click = Some((now, id));
                    if id < 0 {
                        return;
                    }
                    self.select_node_by_id(id);
                    if double {
                        self.enter();
                    }
                }
            }
            _ => {}
        }
        self.dirty = true;
    }

    fn select_node_by_id(&mut self, id: NodeId) {
        if let Some(position) = self.items.iter().position(|node| node.id == id) {
            self.selected_index = self.items_offset + position;
        }
        self.selection = id;
    }

    fn handle_path_input(&mut self, key: KeyEvent) {
        let Some(mut input) = self.path_input.take() else {
            return;
        };
        match key.code {
            KeyCode::Esc => {
                self.dirty = true;
            }
            KeyCode::Enter => {
                let raw = input.text.trim().to_string();
                let path = expand_path(&raw);
                if path.is_dir() {
                    self.start_scan(path);
                } else {
                    self.message = format!("Not a directory: {}", path.display());
                    self.path_input = Some(input);
                }
                self.dirty = true;
                return;
            }
            KeyCode::Backspace => input.backspace(),
            KeyCode::Delete => input.delete(),
            KeyCode::Left => input.left(),
            KeyCode::Right => input.right(),
            KeyCode::Home => input.home(),
            KeyCode::End => input.end(),
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => input.clear(),
            KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => input.insert(ch),
            _ => {}
        }
        if !matches!(key.code, KeyCode::Esc | KeyCode::Enter) {
            self.path_input = Some(input);
        }
        self.dirty = true;
    }

    fn handle_filter_input(&mut self, key: KeyEvent) {
        let Some(mut input) = self.filter_input.take() else {
            return;
        };
        match key.code {
            KeyCode::Esc => {
                self.filter = None;
                self.selected_index = 0;
                self.refresh_view(self.last_list_height);
            }
            KeyCode::Enter => {
                self.filter = if input.text.is_empty() {
                    None
                } else {
                    Some(input.text.clone())
                };
                self.selected_index = 0;
                self.refresh_view(self.last_list_height);
            }
            KeyCode::Backspace => {
                input.backspace();
                self.apply_live_filter(input.text.clone());
            }
            KeyCode::Delete => input.delete(),
            KeyCode::Left => input.left(),
            KeyCode::Right => input.right(),
            KeyCode::Home => input.home(),
            KeyCode::End => input.end(),
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                input.clear();
                self.apply_live_filter(String::new());
            }
            KeyCode::Char('w') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                while input.cursor > 0 {
                    let ch = input.text.chars().nth(input.cursor - 1).unwrap_or(' ');
                    input.backspace();
                    if ch.is_whitespace() {
                        break;
                    }
                }
                self.apply_live_filter(input.text.clone());
            }
            KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                input.insert(ch);
                self.apply_live_filter(input.text.clone());
            }
            _ => {}
        }
        if !matches!(key.code, KeyCode::Esc | KeyCode::Enter) {
            self.filter_input = Some(input);
        }
        self.dirty = true;
    }

    fn apply_live_filter(&mut self, text: String) {
        self.filter = if text.is_empty() { None } else { Some(text) };
        self.selected_index = 0;
        self.refresh_view(self.last_list_height);
    }
}

fn theme_for(options: &Options, state: &PersistentState) -> Theme {
    if options.no_color || std::env::var_os("NO_COLOR").is_some() {
        return Theme::mono();
    }
    match options.theme.as_str() {
        "ansi" => Theme::ansi(),
        "mono" => Theme::mono(),
        _ => match state.theme.as_str() {
            "ansi" => Theme::ansi(),
            "mono" => Theme::mono(),
            _ => Theme::dark(),
        },
    }
}

fn expand_path(raw: &str) -> PathBuf {
    if raw == "~" {
        return std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));
    }
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(raw)
}

fn contains(rect: Rect, point: (u16, u16)) -> bool {
    rect.width > 0
        && rect.height > 0
        && point.0 >= rect.x
        && point.0 < rect.x + rect.width
        && point.1 >= rect.y
        && point.1 < rect.y + rect.height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_state_edits_by_char() {
        let mut input = InputState::new("abc");
        input.insert('d');
        assert_eq!(input.text, "abcd");
        input.backspace();
        assert_eq!(input.text, "abc");
        input.left();
        input.left();
        input.delete();
        assert_eq!(input.text, "ac");
        input.home();
        input.insert('é');
        assert_eq!(input.text, "éac");
        assert_eq!(input.cursor, 1);
    }

    #[test]
    fn input_state_handles_wide_chars() {
        let mut input = InputState::new("日本語");
        assert_eq!(input.cursor, 3);
        input.backspace();
        assert_eq!(input.text, "日本");
    }
}
