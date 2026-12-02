use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, TryRecvError, bounded};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

use crate::cli::Options;
use crate::index::Index;
use crate::map::{LayoutCache, LayoutKey, MapProjection};
use crate::marks::{Mark, MarkOutcome, Marks};
use crate::model::{Metric, Node, NodeId, format_bytes};
use crate::platform::{self, DiskSpace};
use crate::remove::{
    self, Identity, RemovalHandle, RemovalItem, RemovalMode, RemovalReport, RemovalSnapshot,
};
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

/// Review modal state: every marked item with its full path, plus per-item exclusion.
pub struct ReviewState {
    pub items: Vec<Mark>,
    pub focus: usize,
    pub scroll: usize,
    pub mode: RemovalMode,
    pub confirm_input: Option<InputState>,
    pub error: Option<String>,
}

/// Trash dialog state: a snapshot of what is in the system Trash, plus scroll offset.
pub struct TrashView {
    pub summary: remove::TrashSummary,
    pub scroll: usize,
}

impl ReviewState {
    pub fn new(items: Vec<Mark>) -> Self {
        Self {
            items,
            focus: 0,
            scroll: 0,
            mode: RemovalMode::Trash,
            confirm_input: None,
            error: None,
        }
    }

    pub fn total_size(&self) -> u64 {
        self.items.iter().map(|mark| mark.size).sum()
    }

    pub fn total_files(&self) -> u64 {
        self.items.iter().map(|mark| mark.files).sum()
    }

    pub fn focused(&self) -> Option<&Mark> {
        self.items.get(self.focus)
    }

    pub fn exclude_focused(&mut self) {
        if self.items.is_empty() {
            return;
        }
        let focus = self.focus.min(self.items.len() - 1);
        self.items.remove(focus);
        if self.focus >= self.items.len() {
            self.focus = self.items.len().saturating_sub(1);
            self.scroll = self.scroll.min(self.focus);
        }
    }

    pub fn message_wrong_word(&mut self, word: &str) {
        self.error = Some(format!("Type {word} exactly, then press Enter."));
    }

    pub fn move_focus(&mut self, delta: i64) {
        if self.items.is_empty() {
            return;
        }
        let max = self.items.len() - 1;
        self.focus = (self.focus as i64 + delta).clamp(0, max as i64) as usize;
        if self.focus < self.scroll {
            self.scroll = self.focus;
        }
    }
}

/// One clickable region recorded while drawing. Regions are pushed in draw order, so the last
/// (topmost) match wins: overlays and modals naturally cover the views underneath.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitAction {
    /// A treemap tile (negative ids are aggregate tiles).
    MapTile(NodeId),
    /// A list row, by absolute index in the current directory.
    ListRow(usize),
    /// A breadcrumb segment.
    Breadcrumb(NodeId),
    /// Go to the parent directory.
    GoParent,
    /// Copy the current directory path to the clipboard.
    CopyPath,
    /// Status bar button: open / confirm.
    StatusEnter,
    /// Status bar button: toggle mark.
    StatusSpace,
    /// Status bar button: open review modal.
    StatusR,
    /// Status bar button: open filter field.
    StatusFilter,
    /// Status bar button: show help overlay.
    StatusHelp,
    /// Status bar button: quit the app.
    StatusQuit,
    /// Status bar button: cancel an in-progress scan.
    StatusCancelScan,
    /// A metric tab in the header (0 = disk, 1 = apparent, 2 = files).
    MetricTab(u8),
    /// Focus the filter field in the header.
    FilterOpen,
    /// Clear the applied filter.
    FilterClear,
    /// A sidebar page tab (0 = Contents, 1 = Details, 2 = Disk).
    SidebarTab(u8),
    /// A row in the sidebar's Contents page.
    SidebarRow(usize),
    /// A row in the Review list.
    ReviewRow(usize),
    /// Review actions.
    ReviewExclude,
    ReviewTrash,
    ReviewPermanent,
    /// Confirm/cancel the armed permanent-deletion step.
    ReviewDeleteConfirm,
    ReviewDeleteCancel,
    ReviewBack,
    /// Status bar button: open the Trash dialog.
    StatusTrash,
    /// Trash dialog actions.
    TrashEmpty,
    TrashClose,
    /// Confirmation modal actions.
    ConfirmSubmit,
    ConfirmCancel,
    /// Dismiss the removal report / help overlay.
    Dismiss,
    /// Inside a modal but not on a control: consume the click so it cannot reach the view below.
    Swallow,
    /// A context-menu entry.
    ContextItem(usize),
}

/// A clickable region: a rectangle plus what clicking it does.
pub type HitRegion = (Rect, HitAction);

/// State for drag-to-pan on the map.
#[derive(Clone, Copy, Debug)]
pub struct DragState {
    pub start_x: u16,
    pub start_y: u16,
    pub pan_x: f64,
    pub pan_y: f64,
    pub moved: bool,
}

/// A right-click context menu anchored at a screen position.
pub struct ContextMenu {
    pub x: u16,
    pub y: u16,
    pub node: Option<NodeId>,
    pub path: PathBuf,
    pub is_dir: bool,
    pub aggregate: bool,
    pub marked: bool,
    pub is_root: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextAction {
    Open,
    ToggleMark,
    Review,
    CopyPath,
    Parent,
}

impl ContextMenu {
    /// Items offered for this target; the first four are always present so keyboard/mouse users
    /// see a stable menu.
    pub fn items(&self) -> Vec<(ContextAction, &'static str)> {
        let mut items = Vec::new();
        if self.is_dir && !self.aggregate {
            items.push((ContextAction::Open, "Open folder"));
        }
        if !self.aggregate && !self.is_root {
            items.push((
                ContextAction::ToggleMark,
                if self.marked { "Unmark" } else { "Mark" },
            ));
        }
        items.push((ContextAction::Review, "Review marked"));
        items.push((ContextAction::CopyPath, "Copy path"));
        items.push((ContextAction::Parent, "Parent folder"));
        items
    }
}

impl ContextAction {
    pub fn label(self) -> &'static str {
        match self {
            ContextAction::Open => "Open folder",
            ContextAction::ToggleMark => "Mark / unmark",
            ContextAction::Review => "Review marked",
            ContextAction::CopyPath => "Copy path",
            ContextAction::Parent => "Parent folder",
        }
    }
}

/// A typed confirmation (Empty Trash, quit with marks).
pub struct ConfirmState {
    pub kind: ConfirmKind,
    pub input: InputState,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmKind {
    EmptyTrash { items: usize },
}

impl ConfirmKind {
    /// Whether confirming requires typing [`word`](Self::word). Emptying the Trash is a simple
    /// click-or-Enter confirmation; service prompts that need a deliberate typed word would
    /// return `true` here.
    pub fn requires_word(self) -> bool {
        match self {
            ConfirmKind::EmptyTrash { .. } => false,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            ConfirmKind::EmptyTrash { .. } => "EMPTY",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            ConfirmKind::EmptyTrash { .. } => " Empty Trash ",
        }
    }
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
    pub help_scroll: usize,
    pub message: String,
    pub should_quit: bool,
    pub scan: Option<ScanHandle>,
    pub progress: Option<ProgressSnapshot>,
    pub disk: Option<DiskSpace>,
    pub map_nodes: Vec<TileNode>,
    pub layout_cache: LayoutCache,
    pub marks: Marks,
    pub review: Option<ReviewState>,
    pub confirm: Option<ConfirmState>,
    /// The Trash dialog: a live listing of what is in the system Trash.
    pub trash: Option<TrashView>,
    pub removal: Option<RemovalHandle>,
    pub removal_progress: Option<RemovalSnapshot>,
    pub removal_result: Option<RemovalReport>,
    pub context_menu: Option<ContextMenu>,
    /// Interactive regions recorded by the last draw, in draw order.
    pub hit_regions: Vec<HitRegion>,
    /// Drag state for panning a zoomed map.
    pub drag: Option<DragState>,
    /// Width of the body area from the last draw, so keys can adapt to the layout.
    pub last_body_width: u16,
    title: Option<String>,
    pub copy_icon_reset_at: Option<Instant>,
    pub hover: Option<NodeId>,
    pub status_hover: Option<HitAction>,
    pub generation: u64,
    pub map_zoom: f64,
    pub map_pan: (f64, f64),
    pub map_zoom_changed_at: Option<Instant>,
    pub last_map_rect: Rect,
    pub map_rect: Rect,
    pub scan_errors: u64,
    pub errors: Option<Vec<scan::ScanIssue>>,
    pub error_log: Vec<String>,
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
        let mut state = PersistentState::load(&state_file);
        // An explicit `--hidden` / `--no-hidden` wins over the saved preference.
        if let Some(hidden) = options.hidden {
            state.hidden = hidden;
        }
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
            help_scroll: 0,
            message: String::new(),
            should_quit: false,
            scan: None,
            progress: None,
            disk: None,
            map_nodes: Vec::new(),
            layout_cache: LayoutCache::default(),
            marks: Marks::default(),
            review: None,
            confirm: None,
            trash: None,
            removal: None,
            removal_progress: None,
            removal_result: None,
            context_menu: None,
            hit_regions: Vec::new(),
            drag: None,
            last_body_width: u16::MAX,
            title: None,
            copy_icon_reset_at: None,
            hover: None,
            status_hover: None,
            generation: 0,
            map_zoom: 1.0,
            map_pan: (0.0, 0.0),
            map_zoom_changed_at: None,
            last_map_rect: Rect::default(),
            map_rect: Rect::default(),
            scan_errors: 0,
            errors: None,
            error_log: Vec::new(),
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
        self.scan_errors = result.error_count;
        self.errors = Some(result.issues.clone());
        self.generation = self.generation.saturating_add(1);
        self.reset_map();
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
        // Restore the copy icon after 2 seconds.
        if let Some(shown_at) = self.copy_icon_reset_at
            && shown_at.elapsed() >= Duration::from_secs(2)
        {
            self.copy_icon_reset_at = None;
            self.dirty = true;
        }
        self.poll_removal();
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
        // The scan is over: drop the snapshot so the progress dialog cannot outlive it.
        self.progress = None;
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

    /// Root-to-current chain of directory ids, used by clickable breadcrumbs.
    pub fn ancestors(&self) -> Vec<(String, NodeId)> {
        let mut chain = Vec::new();
        let Some(index) = self.index.as_ref() else {
            return chain;
        };
        let mut current = Some(self.current);
        while let Some(id) = current {
            let Ok(Some(node)) = index.node(id) else {
                break;
            };
            let label = if node.parent.is_none() {
                self.root_path()
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| node.name.clone())
            } else {
                node.name.clone()
            };
            chain.push((label, id));
            current = node.parent;
        }
        chain.reverse();
        chain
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

    /// Visible path of any indexed node. Used by the list to test marks.
    pub fn node_path(&self, id: NodeId) -> PathBuf {
        self.index
            .as_ref()
            .and_then(|index| index.path(id).ok())
            .unwrap_or_default()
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

    /// Jump to an indexed directory (breadcrumbs, history, context menu).
    pub fn navigate_to(&mut self, id: NodeId) {
        if id == self.current {
            return;
        }
        let Some(node) = self
            .index
            .as_ref()
            .and_then(|index| index.node(id).ok().flatten())
        else {
            return;
        };
        if !node.kind.is_dir() {
            self.selection = id;
            return;
        }
        self.history_back.push(self.current);
        self.history_forward.clear();
        self.current = id;
        self.selection = id;
        self.selected_index = 0;
        self.filter = None;
        self.reset_map();
        self.refresh_view(self.last_list_height);
        self.dirty = true;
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

    /// Title for the terminal window, refreshed when the location changes.
    pub fn take_title(&mut self) -> Option<String> {
        let title = format!(
            "disktree-tui · {}{}",
            self.current_path().display(),
            if self.marks.is_empty() {
                String::new()
            } else {
                format!(" · {} marked", self.marks.len())
            }
        );
        if self.title.as_deref() == Some(title.as_str()) {
            return None;
        }
        self.title = Some(title.clone());
        Some(title)
    }

    pub fn save_state(&mut self) -> anyhow::Result<()> {
        self.state.last_path = Some(self.current_path());
        self.state.theme = if self.options.no_color {
            "mono".to_string()
        } else {
            self.options.theme.clone()
        };
        if let Some(errors) = &self.errors {
            self.error_log = errors
                .iter()
                .map(|issue| format!("{}: {}", issue.path.display(), issue.message))
                .collect();
        }
        self.state.save(&self.state_path)
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        if key.kind != crossterm::event::KeyEventKind::Press {
            return;
        }
        if self.context_menu.is_some() {
            self.handle_context_key(key);
            return;
        }
        if self.removal_result.is_some() {
            self.removal_result = None;
            self.dirty = true;
            return;
        }
        if self.confirm.is_some() {
            self.handle_confirm_input(key);
            return;
        }
        if self.review.is_some() {
            self.handle_review_key(key);
            return;
        }
        if self.trash.is_some() {
            self.handle_trash_key(key);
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
                    self.help_scroll = 0;
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.help_scroll = self.help_scroll.saturating_add(1);
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.help_scroll = self.help_scroll.saturating_sub(1);
                }
                KeyCode::PageDown | KeyCode::Char(' ') => {
                    self.help_scroll = self.help_scroll.saturating_add(10);
                }
                KeyCode::PageUp => {
                    self.help_scroll = self.help_scroll.saturating_sub(10);
                }
                _ => {}
            }
            self.dirty = true;
            return;
        }

        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);

        // Global keys first, then mode-specific movement.
        match key.code {
            KeyCode::Char('q') if !ctrl => {
                self.should_quit = true;
                self.dirty = true;
                return;
            }
            KeyCode::Char('c') if ctrl => self.should_quit = true,
            KeyCode::Char('?') | KeyCode::F(1) => self.show_help = true,
            KeyCode::Char('e') if self.has_scan_errors() && !ctrl && !alt => {
                self.show_errors();
            }
            KeyCode::Esc => {
                if self.filter.is_some() {
                    self.filter = None;
                    self.selected_index = 0;
                    self.refresh_view(self.last_list_height);
                    self.message = "Filter cleared.".to_string();
                } else if self.scan.is_some() {
                    self.cancel_scan();
                } else if self.map_zoom() > 1.0 {
                    self.reset_map();
                } else {
                    self.select_current();
                }
            }
            KeyCode::Char('r') if ctrl => {
                let path = self.root_path();
                self.start_scan(path);
            }
            KeyCode::Char('p') if ctrl => {
                self.path_input = Some(InputState::new(self.root_path().display().to_string()));
            }
            KeyCode::Char('l') if ctrl => {
                self.path_input = Some(InputState::new(self.root_path().display().to_string()));
            }
            KeyCode::Char('p') if !alt && !shift => {
                self.path_input = Some(InputState::new(self.root_path().display().to_string()));
            }
            KeyCode::Char('m') => self.set_metric(self.state.metric.next()),
            KeyCode::Char('c') => {
                self.state.color_mode = self.state.color_mode.next();
                self.message = format!("Color mode: {}", self.state.color_mode.label());
            }
            KeyCode::Char('H') => {
                self.state.hidden = !self.state.hidden;
                self.selected_index = 0;
                self.refresh_view(self.last_list_height);
                self.message = format!(
                    "Dot-prefixed entries: {}",
                    if self.state.hidden { "shown" } else { "hidden" }
                );
            }
            KeyCode::Char('1') => self.set_depth(1),
            KeyCode::Char('2') => self.set_depth(2),
            KeyCode::Char('3') => self.set_depth(3),
            KeyCode::Char('s') if !ctrl => {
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
                self.message = format!("View: {}", self.state.view);
            }
            KeyCode::Char('t') => {
                // Wide terminals collapse the sidebar; narrow ones show it as an overlay.
                if self.last_body_width >= 104 {
                    self.state.sidebar_hidden = !self.state.sidebar_hidden;
                } else {
                    self.state.sidebar_overlay = !self.state.sidebar_overlay;
                }
                self.message = format!(
                    "Sidebar: {}",
                    if self.state.sidebar_hidden && self.state.sidebar_overlay {
                        "hidden"
                    } else if self.state.sidebar_overlay {
                        "overlay"
                    } else if self.state.sidebar_hidden {
                        "hidden"
                    } else {
                        "shown"
                    }
                );
            }
            KeyCode::Tab => {
                self.sidebar_page = (self.sidebar_page + 1) % 3;
            }
            KeyCode::BackTab => {
                self.sidebar_page = (self.sidebar_page + 2) % 3;
            }
            KeyCode::Char(' ') => self.toggle_mark(),
            KeyCode::Char('u') if ctrl => self.page(-1),
            KeyCode::Char('u') => self.unmark_selection(),
            KeyCode::Char('U') => self.clear_marks(),
            KeyCode::Char('R') => self.open_review(),
            KeyCode::Char('E') | KeyCode::Char('T') => self.open_trash(),
            KeyCode::Char('y') => self.copy_selected_path(),
            KeyCode::Char('+') | KeyCode::Char('=') => self.zoom_map_in(),
            KeyCode::Char('-') if !alt => self.zoom_map_out(),
            KeyCode::Char('_') => self.zoom_map_out(),
            KeyCode::Char('0') => self.reset_map(),
            KeyCode::Char('j') if shift => self.pan_map(0.0, -2.0),
            KeyCode::Char('k') if shift => self.pan_map(0.0, 2.0),
            KeyCode::Char('h') if shift => self.pan_map(2.0, 0.0),
            KeyCode::Char('l') if shift => self.pan_map(-2.0, 0.0),
            KeyCode::PageDown => self.page(1),
            KeyCode::PageUp => self.page(-1),
            KeyCode::Char('d') if ctrl => self.page(1),
            KeyCode::Char('g') => self.first(),
            KeyCode::Char('G') => self.last(),
            KeyCode::Enter => self.enter(),
            KeyCode::Backspace => self.go_parent(),
            KeyCode::Left if alt => self.history_back(),
            KeyCode::Right if alt => self.history_forward(),
            KeyCode::Down if shift => self.pan_map(0.0, -2.0),
            KeyCode::Up if shift => self.pan_map(0.0, 2.0),
            KeyCode::Left if shift => self.pan_map(2.0, 0.0),
            KeyCode::Right if shift => self.pan_map(-2.0, 0.0),
            _ => self.navigate(key),
        }
        self.dirty = true;
    }

    /// Arrows and Vim keys: spatial in the map, linear in the list.
    fn navigate(&mut self, key: KeyEvent) {
        let (dx, dy) = match key.code {
            KeyCode::Left | KeyCode::Char('h') => (-1, 0),
            KeyCode::Right | KeyCode::Char('l') => (1, 0),
            KeyCode::Up | KeyCode::Char('k') => (0, -1),
            KeyCode::Down | KeyCode::Char('j') => (0, 1),
            _ => return,
        };
        if self.state.view == "map" && self.map_nodes.len() > 1 {
            if self.map_zoom() > 1.0 {
                return;
            }
            let from = self.selection;
            if let Some(next) = self
                .map_projection(self.last_map_rect)
                .spatial(from, dx, dy)
                .or_else(|| {
                    // Selection may be the current folder: start from its largest child.
                    let first = self
                        .map_nodes
                        .iter()
                        .find(|node| node.parent == Some(self.current) && !node.aggregate)
                        .map(|node| node.id)?;
                    self.map_projection(self.last_map_rect)
                        .spatial(first, dx, dy)
                })
            {
                self.select_map_tile(next);
            }
            return;
        }
        match (dx, dy) {
            (0, 1) => self.move_selection(1),
            (0, -1) => self.move_selection(-1),
            (1, 0) => self.enter(),
            (-1, 0) => self.go_parent(),
            _ => {}
        }
    }

    /// Switch the active metric and rebuild the views.
    fn set_metric(&mut self, metric: Metric) {
        if metric == self.state.metric {
            return;
        }
        self.state.metric = metric;
        self.selected_index = 0;
        self.reset_map();
        self.refresh_view(self.last_list_height);
        self.message = format!("Metric: {}", metric.label());
        self.dirty = true;
    }

    fn set_metric_index(&mut self, index: u8) {
        self.set_metric(Metric::ALL[(index as usize).min(Metric::ALL.len() - 1)]);
    }

    /// Focus the header's filter field, pre-filled with the applied filter.
    fn open_filter(&mut self) {
        if self.filter_input.is_none() {
            self.filter_input = Some(InputState::new(self.filter.clone().unwrap_or_default()));
            self.dirty = true;
        }
    }

    fn clear_filter(&mut self) {
        self.filter = None;
        self.filter_input = None;
        self.selected_index = 0;
        self.refresh_view(self.last_list_height);
        self.dirty = true;
    }

    fn set_depth(&mut self, depth: u8) {
        self.state.depth = depth.clamp(1, 3);
        self.reset_map();
        self.refresh_view(self.last_list_height);
        self.message = format!("Map depth: {}", self.state.depth);
    }

    pub fn map_zoom(&self) -> f64 {
        self.map_zoom
    }

    pub fn has_scan_errors(&self) -> bool {
        self.scan_errors > 0
    }

    fn show_errors(&mut self) {
        if let Some(errors) = &self.errors {
            let first = errors
                .first()
                .map(|issue| format!("{}: {}", issue.path.display(), issue.message))
                .unwrap_or_else(|| "No unreadable paths.".to_string());
            self.message = format!("{} unreadable path(s) · {first}", errors.len());
        } else {
            self.message = "No unreadable paths recorded.".to_string();
        }
        self.state.view = self.state.view.clone();
    }

    pub fn map_projection(&self, area: Rect) -> MapProjection {
        let key = LayoutKey::new(
            area,
            self.current,
            self.state.metric,
            self.state.depth,
            self.generation,
            self.state.hidden,
            self.map_nodes.len(),
        );
        let tiles = self.layout_cache.get(
            key,
            crate::map::LayoutInput {
                area,
                nodes: &self.map_nodes,
                dir: self.current,
                depth: self.state.depth,
                metric: self.state.metric,
                cell_aspect: self.cell_aspect(),
            },
        );
        let mut projection = MapProjection::new(area, (*tiles).clone());
        projection.zoom = self.map_zoom;
        projection.pan_x = self.map_pan.0;
        projection.pan_y = self.map_pan.1;
        projection.clamp_pan();
        projection
    }

    pub fn zoom_map_in(&mut self) {
        let mut projection = self.map_projection(self.last_map_rect);
        projection.zoom_in();
        self.map_zoom = projection.zoom;
        self.map_pan = (projection.pan_x, projection.pan_y);
        self.map_zoom_changed_at = Some(Instant::now());
        self.dirty = true;
    }

    pub fn zoom_map_out(&mut self) {
        let mut projection = self.map_projection(self.last_map_rect);
        projection.zoom_out();
        self.map_zoom = projection.zoom;
        self.map_pan = (projection.pan_x, projection.pan_y);
        self.dirty = true;
    }

    pub fn reset_map(&mut self) {
        self.map_zoom = 1.0;
        self.map_pan = (0.0, 0.0);
        self.dirty = true;
    }

    pub fn pan_map(&mut self, dx: f64, dy: f64) {
        if self.map_zoom <= 1.0 {
            return;
        }
        let mut projection = self.map_projection(self.last_map_rect);
        projection.pan(dx, dy);
        self.map_pan = (projection.pan_x, projection.pan_y);
        self.dirty = true;
    }

    pub fn select_current(&mut self) {
        self.selection = self.current;
        self.dirty = true;
    }

    pub fn select_map_tile(&mut self, id: NodeId) {
        self.selection = id;
        if let Some(position) = self.items.iter().position(|node| node.id == id) {
            self.selected_index = self.items_offset + position;
        } else if let Some(node) = self
            .index
            .as_ref()
            .and_then(|index| index.node(id).ok().flatten())
        {
            let _ = node;
        }
        self.dirty = true;
    }

    /// Build the mark payload for the selection, if it can be marked.
    fn selection_mark(&self) -> Result<Mark, MarkOutcome> {
        if self.selection < 0 {
            return Err(MarkOutcome::Aggregate);
        }
        if self.selection == 0 {
            return Err(MarkOutcome::Root);
        }
        let node = if self.selection == self.current {
            self.current_node()
        } else {
            self.selected_node()
        };
        let Some(node) = node else {
            return Err(MarkOutcome::NotMarked);
        };
        if node.id == 0 {
            return Err(MarkOutcome::Root);
        }
        Ok(Mark {
            node_id: node.id,
            path: self.selected_path(),
            size: node.size,
            apparent: node.apparent,
            files: node.files,
            is_dir: node.kind.is_dir(),
        })
    }

    pub fn toggle_mark(&mut self) {
        let path = self.selected_path();
        if self.marks.contains_path(&path) {
            self.marks.remove_subtree(&path);
            self.message = format!("Unmarked {}.", path.display());
            self.dirty = true;
            return;
        }
        self.mark_selection();
    }

    pub fn unmark_selection(&mut self) {
        let path = self.selected_path();
        match self.marks.unmark(&path) {
            MarkOutcome::Unmarked => {
                self.message = format!("Unmarked {}.", path.display());
            }
            _ => {
                self.message = "Selection is not marked.".to_string();
            }
        }
        self.dirty = true;
    }

    pub fn clear_marks(&mut self) {
        let count = self.marks.len();
        self.marks.clear();
        self.message = if count == 0 {
            "No marks to clear.".to_string()
        } else {
            format!("Cleared {count} mark(s).")
        };
        self.dirty = true;
    }

    fn mark_selection(&mut self) {
        match self.selection_mark() {
            Ok(mark) => {
                let path = mark.path.clone();
                match self.marks.mark(mark, false) {
                    MarkOutcome::Marked => {
                        self.message = format!("Marked {}.", path.display());
                    }
                    MarkOutcome::AlreadyMarked => {
                        self.message = format!("{} is already marked.", path.display());
                    }
                    MarkOutcome::ReplacedDescendants(count) => {
                        self.message =
                            format!("Marked parent folder; {count} child mark(s) removed.");
                    }
                    MarkOutcome::ParentMarked(parent) => {
                        self.message =
                            format!("A parent folder is already marked: {}.", parent.display());
                    }
                    MarkOutcome::Root => {
                        self.message = "The scan root cannot be marked.".to_string();
                    }
                    MarkOutcome::Aggregate | MarkOutcome::NotMarked | MarkOutcome::Unmarked => {
                        self.message = "Aggregate tile — enter the folder or filter to mark items."
                            .to_string();
                    }
                }
            }
            Err(MarkOutcome::Aggregate) => {
                self.message =
                    "Aggregate tile — enter the folder or filter to mark items.".to_string();
            }
            Err(MarkOutcome::Root) => {
                self.message = "The scan root cannot be marked.".to_string();
            }
            Err(_) => {
                self.message = "Nothing to mark.".to_string();
            }
        }
        self.dirty = true;
    }

    pub fn copy_selected_path(&mut self) {
        let path = self.selected_path();
        let delivered = write_clipboard(&path.display().to_string());
        self.message = if delivered {
            format!("Copied {} (OSC 52 clipboard).", path.display())
        } else {
            format!("Clipboard unavailable; selected path: {}", path.display())
        };
        self.dirty = true;
    }

    pub fn copy_current_path(&mut self) {
        let path = self.current_path();
        let delivered = write_clipboard(&path.display().to_string());
        if delivered {
            self.copy_icon_reset_at = Some(Instant::now());
        } else {
            self.message = format!("Clipboard unavailable; path: {}", path.display());
        }
        self.dirty = true;
    }

    pub fn open_review(&mut self) {
        if self.removal.is_some() {
            self.message = "Removal in progress; please wait.".to_string();
            return;
        }
        self.review = Some(ReviewState::new(self.marks.reviewable()));
        self.dirty = true;
    }

    /// Open the Trash dialog: a live listing of what is currently in the system Trash.
    pub fn open_trash(&mut self) {
        if self.removal.is_some() {
            self.message = "Removal in progress; please wait.".to_string();
            return;
        }
        match remove::trash_summary() {
            Ok(summary) => {
                self.message = if summary.items == 0 {
                    "The Trash is empty.".to_string()
                } else {
                    format!(
                        "Trash: {} item(s) · {}",
                        summary.items,
                        format_bytes(summary.total_size)
                    )
                };
                self.trash = Some(TrashView { summary, scroll: 0 });
            }
            Err(error) => {
                self.message = format!("Cannot read the Trash: {error}");
            }
        }
        self.dirty = true;
    }

    fn handle_trash_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let Some(last) = self
            .trash
            .as_ref()
            .map(|t| t.summary.entries.len().saturating_sub(1))
        else {
            return;
        };
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('T') | KeyCode::Char('E') => {
                self.trash = None;
                self.message = "Trash closed.".to_string();
            }
            KeyCode::Char('c') if ctrl => {
                self.trash = None;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let Some(trash) = self.trash.as_mut() {
                    trash.scroll = (trash.scroll + 1).min(last);
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if let Some(trash) = self.trash.as_mut() {
                    trash.scroll = trash.scroll.saturating_sub(1);
                }
            }
            KeyCode::PageDown => {
                if let Some(trash) = self.trash.as_mut() {
                    trash.scroll = (trash.scroll + 10).min(last);
                }
            }
            KeyCode::PageUp => {
                if let Some(trash) = self.trash.as_mut() {
                    trash.scroll = trash.scroll.saturating_sub(10);
                }
            }
            KeyCode::Home | KeyCode::Char('g') => {
                if let Some(trash) = self.trash.as_mut() {
                    trash.scroll = 0;
                }
            }
            KeyCode::End | KeyCode::Char('G') => {
                if let Some(trash) = self.trash.as_mut() {
                    trash.scroll = last;
                }
            }
            KeyCode::Enter | KeyCode::Char('x') => {
                // Ask for the typed EMPTY confirmation; the confirm modal draws on top.
                self.open_empty_trash();
            }
            _ => {}
        }
        self.dirty = true;
    }

    pub fn open_empty_trash(&mut self) {
        if self.removal.is_some() {
            self.message = "Removal in progress; please wait.".to_string();
            return;
        }
        match remove::trash_summary() {
            Ok(summary) => {
                if summary.items == 0 {
                    self.message = "The Trash is already empty.".to_string();
                } else {
                    self.confirm = Some(ConfirmState {
                        kind: ConfirmKind::EmptyTrash {
                            items: summary.items,
                        },
                        input: InputState::new(""),
                        message: format!(
                            "Empty the Trash? This permanently deletes {} item(s) ({}).",
                            summary.items,
                            format_bytes(summary.total_size)
                        ),
                    });
                }
            }
            Err(error) => {
                self.message = format!("Cannot read the Trash: {error}");
            }
        }
        self.dirty = true;
    }

    fn start_removal(&mut self, mode: RemovalMode) {
        let Some(review) = self.review.take() else {
            return;
        };
        let root = self.root_path();
        let root_device = fs_metadata_dev(&root).unwrap_or(0);
        let mut items = Vec::new();
        for mark in &review.items {
            let identity = match Identity::lstat_path(&mark.path) {
                Ok(identity) => identity,
                Err(error) => {
                    self.message =
                        format!("Selection changed since scan. Press Ctrl+R to rescan. ({error})");
                    self.review = Some(review);
                    self.dirty = true;
                    return;
                }
            };
            items.push(RemovalItem {
                node_id: mark.node_id,
                path: mark.path.clone(),
                identity,
                size: mark.size,
                files: mark.files,
                is_dir: mark.is_dir,
            });
        }
        if let Err(error) = remove::validate(&root, root_device, &items, mode) {
            self.message =
                format!("Selection changed since scan. Press Ctrl+R to rescan. ({error})");
            let mut review = review;
            review.error = Some(error.to_string());
            self.review = Some(review);
            self.dirty = true;
            return;
        }
        self.removal = Some(remove::start(root, root_device, items, mode));
        self.removal_progress = Some(RemovalSnapshot::default());
        self.message = format!("{}…", mode.label());
        self.dirty = true;
    }

    pub fn open_context_menu(&mut self, x: u16, y: u16, node: Option<NodeId>) {
        if let Some(node) = node {
            self.select_map_tile(node);
        }
        let path = self.selected_path();
        let selected = self.selected_node();
        let is_root = self.selection == 0;
        self.context_menu = Some(ContextMenu {
            x,
            y,
            node,
            marked: self.marks.contains_path(&path) || self.marks.contains_node(self.selection),
            path,
            is_dir: selected
                .as_ref()
                .map(|node| node.kind.is_dir())
                .unwrap_or(false),
            aggregate: node.map(|id| id < 0).unwrap_or(false),
            is_root,
        });
        self.dirty = true;
    }

    fn handle_context_key(&mut self, key: KeyEvent) {
        let Some(menu) = self.context_menu.take() else {
            return;
        };
        let items = menu.items();
        let action = match key.code {
            KeyCode::Esc | KeyCode::Char('q') => None,
            KeyCode::Char('o') | KeyCode::Enter => Some(ContextAction::Open),
            KeyCode::Char(' ') => Some(ContextAction::ToggleMark),
            KeyCode::Char('R') => Some(ContextAction::Review),
            KeyCode::Char('y') => Some(ContextAction::CopyPath),
            KeyCode::Backspace => Some(ContextAction::Parent),
            _ => None,
        };
        self.context_menu = None;
        let Some(action) = action else {
            self.dirty = true;
            return;
        };
        if !items.iter().any(|(candidate, _)| *candidate == action) {
            self.message = format!("{} is not available here.", action.label());
        } else {
            self.run_context_action(action);
        }
        self.dirty = true;
    }

    pub fn run_context_action(&mut self, action: ContextAction) {
        match action {
            ContextAction::Open => self.enter(),
            ContextAction::ToggleMark => self.toggle_mark(),
            ContextAction::Review => self.open_review(),
            ContextAction::CopyPath => self.copy_selected_path(),
            ContextAction::Parent => self.go_parent(),
        }
    }

    pub fn activate_context_item(&mut self, index: usize) {
        let Some(menu) = self.context_menu.as_ref() else {
            return;
        };
        let action = menu.items().get(index).map(|(action, _)| *action);
        self.context_menu = None;
        if let Some(action) = action {
            self.run_context_action(action);
        }
        self.dirty = true;
    }

    fn handle_review_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let Some(review) = self.review.as_mut() else {
            return;
        };
        if let Some(_input) = review.confirm_input.as_ref() {
            // Permanent-removal confirmation: Enter (or a click) confirms, Esc cancels. No typed
            // word is required.
            match key.code {
                KeyCode::Esc => {
                    review.confirm_input = None;
                    review.mode = RemovalMode::Trash;
                }
                KeyCode::Enter => {
                    review.confirm_input = None;
                    review.mode = RemovalMode::Permanent;
                    self.start_removal(RemovalMode::Permanent);
                    self.dirty = true;
                    return;
                }
                _ => {}
            }
            self.dirty = true;
            return;
        }
        match key.code {
            KeyCode::Esc => {
                self.review = None;
                self.message = "Review closed; marks kept.".to_string();
            }
            KeyCode::Char('c') if ctrl => {
                self.review = None;
            }
            KeyCode::Down | KeyCode::Char('j') => review.move_focus(1),
            KeyCode::Up | KeyCode::Char('k') => review.move_focus(-1),
            KeyCode::PageDown => review.move_focus(8),
            KeyCode::PageUp => review.move_focus(-8),
            KeyCode::Char('x') | KeyCode::Delete => {
                review.exclude_focused();
                if review.items.is_empty() {
                    self.message = "Nothing to remove.".to_string();
                }
            }
            KeyCode::Char('D') => {
                review.mode = RemovalMode::Permanent;
                review.confirm_input = Some(InputState::new(""));
            }
            KeyCode::Enter => {
                if review.items.is_empty() {
                    self.review = None;
                    self.message = "Nothing to remove.".to_string();
                } else if review.mode == RemovalMode::Permanent {
                    review.confirm_input = Some(InputState::new(""));
                } else {
                    self.start_removal(RemovalMode::Trash);
                }
            }
            _ => {}
        }
        self.dirty = true;
    }

    fn handle_confirm_input(&mut self, key: KeyEvent) {
        let Some(kind) = self.confirm.as_ref().map(|confirm| confirm.kind) else {
            return;
        };
        match key.code {
            KeyCode::Esc => {
                self.confirm = None;
            }
            KeyCode::Enter => {
                if kind.requires_word() {
                    let typed = self
                        .confirm
                        .as_ref()
                        .map(|confirm| confirm.input.text.clone())
                        .unwrap_or_default();
                    if typed != kind.word() {
                        if let Some(confirm) = self.confirm.as_mut() {
                            confirm.message = format!("Type {} exactly to confirm.", kind.word());
                        }
                        self.dirty = true;
                        return;
                    }
                }
                self.confirm = None;
                match kind {
                    ConfirmKind::EmptyTrash { .. } => match remove::empty_trash() {
                        Ok(()) => {
                            self.trash = None;
                            self.message = "Trash emptied.".to_string();
                            self.disk = platform::disk_space(&self.root_path()).ok();
                        }
                        Err(error) => {
                            self.message = format!("Could not empty the Trash: {error}");
                        }
                    },
                }
            }
            _ => {
                if kind.requires_word()
                    && let Some(confirm) = self.confirm.as_mut()
                {
                    edit_input(&mut confirm.input, key);
                }
            }
        }
        self.dirty = true;
    }

    fn poll_removal(&mut self) {
        let Some(handle) = self.removal.as_ref() else {
            return;
        };
        self.removal_progress = Some(handle.progress.snapshot());
        let report = handle.poll();
        let Some(report) = report else {
            return;
        };
        self.removal = None;
        self.finish_removal(report);
    }

    fn finish_removal(&mut self, report: RemovalReport) {
        let root = self.root_path();
        let current_path = self.current_path();
        for path in &report.removed {
            if let Some(index) = self.index.as_mut() {
                let _ = index.remove_subtree_by_path(path, &root);
            }
            self.marks.remove_subtree(path);
            // If we were browsing inside a removed subtree, step back to its parent.
            if current_path.starts_with(path) {
                let parent = path.parent().unwrap_or(&root).to_path_buf();
                if let Some(index) = self.index.as_ref() {
                    self.current = index
                        .node_id_by_path(&parent, &root)
                        .ok()
                        .flatten()
                        .unwrap_or(0);
                }
                self.selection = self.current;
                self.selected_index = 0;
            }
        }
        self.generation = self.generation.saturating_add(1);
        self.removal_result = Some(report.clone());
        self.refresh_view(self.last_list_height);
        self.disk = platform::disk_space(&self.root_path()).ok();
        let mode = report.mode.unwrap_or(RemovalMode::Trash);
        if report.errors.is_empty() {
            self.message = match mode {
                RemovalMode::Trash => format!(
                    "Moved {} item(s) to Trash · {} files. {}",
                    report.removed_count(),
                    report.removed_files,
                    remove::trash_note()
                ),
                RemovalMode::Permanent => format!(
                    "Deleted {} item(s) · {} files · {} freed.",
                    report.removed_count(),
                    report.removed_files,
                    format_bytes(report.removed_bytes)
                ),
            };
        } else {
            let first = report
                .errors
                .first()
                .map(|error| format!("{}: {}", error.path.display(), error.message))
                .unwrap_or_default();
            self.message = format!(
                "Removed {} item(s); {} failed. {first}",
                report.removed_count(),
                report.failed_count()
            );
        }
        self.dirty = true;
    }

    pub fn cell_aspect(&self) -> f64 {
        self.state.cell_aspect.clamp(1.0, 3.0)
    }

    pub fn on_mouse(&mut self, mouse: MouseEvent) {
        let point = (mouse.column, mouse.row);
        let ctrl = mouse
            .modifiers
            .contains(crossterm::event::KeyModifiers::CONTROL);

        // A drag in progress owns the mouse until the button is released.
        if let Some(drag) = self.drag
            && matches!(
                mouse.kind,
                MouseEventKind::Drag(MouseButton::Left) | MouseEventKind::Up(MouseButton::Left)
            )
        {
            self.handle_drag(drag, mouse, point);
            self.dirty = true;
            return;
        }

        match mouse.kind {
            MouseEventKind::ScrollDown => self.scroll_at(point, -1, ctrl),
            MouseEventKind::ScrollUp => self.scroll_at(point, 1, ctrl),
            MouseEventKind::Moved => {
                if intersects(self.map_rect, point) && self.state.view == "map" {
                    let tile = self
                        .map_projection(self.last_map_rect)
                        .hit(mouse.column, mouse.row)
                        .map(|tile| tile.id);
                    if tile != self.hover {
                        self.hover = tile;
                        self.dirty = true;
                    }
                } else if self.hover.take().is_some() {
                    self.dirty = true;
                }
                // Track hover over status bar buttons.
                let is_status_action = |action: HitAction| {
                    matches!(
                        action,
                        HitAction::StatusEnter
                            | HitAction::StatusSpace
                            | HitAction::StatusR
                            | HitAction::StatusFilter
                            | HitAction::StatusHelp
                            | HitAction::StatusQuit
                            | HitAction::StatusCancelScan
                            | HitAction::StatusTrash
                            | HitAction::FilterClear
                            | HitAction::ReviewPermanent
                            | HitAction::ReviewExclude
                            | HitAction::ReviewDeleteConfirm
                            | HitAction::ReviewDeleteCancel
                            | HitAction::ReviewBack
                    )
                };
                if let Some(action) = self.hit_at(point) {
                    if is_status_action(action) {
                        if self.status_hover != Some(action) {
                            self.status_hover = Some(action);
                            self.dirty = true;
                        }
                    } else if self.status_hover.is_some() {
                        self.status_hover = None;
                        self.dirty = true;
                    }
                } else if self.status_hover.is_some() {
                    self.status_hover = None;
                    self.dirty = true;
                }
            }
            MouseEventKind::Down(MouseButton::Right) => self.open_context_menu_at(point),
            MouseEventKind::Down(MouseButton::Left) => {
                if self.state.view == "map"
                    && self.map_zoom() > 1.0
                    && intersects(self.map_rect, point)
                {
                    // While zoomed, a press may become a pan. The click is delivered on release
                    // only if the pointer never moved.
                    self.drag = Some(DragState {
                        start_x: mouse.column,
                        start_y: mouse.row,
                        pan_x: self.map_pan.0,
                        pan_y: self.map_pan.1,
                        moved: false,
                    });
                } else {
                    self.click_at(point);
                }
            }
            _ => {}
        }
        self.dirty = true;
    }

    /// Topmost interactive region under a point.
    pub fn hit_at(&self, point: (u16, u16)) -> Option<HitAction> {
        self.hit_regions
            .iter()
            .rev()
            .find(|(rect, _)| contains(*rect, point))
            .map(|(_, action)| *action)
    }

    fn handle_drag(&mut self, drag: DragState, mouse: MouseEvent, point: (u16, u16)) {
        if !matches!(mouse.kind, MouseEventKind::Up(_)) {
            let dx = mouse.column as f64 - drag.start_x as f64;
            let dy = mouse.row as f64 - drag.start_y as f64;
            if dx.abs() >= 1.0 || dy.abs() >= 1.0 {
                if !drag.moved {
                    self.drag = Some(DragState {
                        moved: true,
                        ..drag
                    });
                }
                let mut projection = self.map_projection(self.last_map_rect);
                projection.pan_x = drag.pan_x + dx;
                projection.pan_y = drag.pan_y + dy;
                projection.clamp_pan();
                self.map_pan = (projection.pan_x, projection.pan_y);
            }
            return;
        }
        self.drag = None;
        // A press-release without movement is an ordinary click.
        if !drag.moved {
            self.click_at(point);
        }
    }

    /// Dispatch a left click to the topmost region under the pointer.
    pub fn click_at(&mut self, point: (u16, u16)) {
        let Some(action) = self.hit_at(point) else {
            // Empty space: close a transient overlay or help, like Esc.
            if self.context_menu.take().is_some() {
                self.dirty = true;
            } else if self.removal_result.take().is_some() || self.show_help {
                self.show_help = false;
                self.dirty = true;
            }
            return;
        };
        match action {
            HitAction::MapTile(id) => self.click_map_tile(id),
            HitAction::ListRow(index) | HitAction::SidebarRow(index) => self.click_list_row(index),
            HitAction::Breadcrumb(id) => self.navigate_to(id),
            HitAction::MetricTab(index) => self.set_metric_index(index),
            HitAction::GoParent => self.go_parent(),
            HitAction::CopyPath => self.copy_current_path(),
            HitAction::FilterOpen => self.open_filter(),
            HitAction::FilterClear => self.clear_filter(),
            HitAction::SidebarTab(page) => self.sidebar_page = page,
            HitAction::ReviewRow(index) => {
                if let Some(review) = self.review.as_mut() {
                    review.focus = index.min(review.items.len().saturating_sub(1));
                }
            }
            HitAction::ReviewExclude => self.review_exclude_click(),
            HitAction::ReviewTrash => self.review_confirm_click(false),
            HitAction::ReviewPermanent => self.review_confirm_click(true),
            HitAction::ReviewDeleteConfirm => {
                if let Some(review) = self.review.as_mut() {
                    review.confirm_input = None;
                    review.mode = RemovalMode::Permanent;
                }
                self.start_removal(RemovalMode::Permanent);
            }
            HitAction::ReviewDeleteCancel => {
                if let Some(review) = self.review.as_mut() {
                    review.confirm_input = None;
                    review.mode = RemovalMode::Trash;
                }
            }
            HitAction::ReviewBack => {
                self.review = None;
                self.message = "Review closed; marks kept.".to_string();
            }
            HitAction::StatusTrash => self.open_trash(),
            HitAction::TrashEmpty => self.open_empty_trash(),
            HitAction::TrashClose => {
                self.trash = None;
                self.message = "Trash closed.".to_string();
            }
            HitAction::ConfirmSubmit => self.confirm_submit(),
            HitAction::ConfirmCancel => self.confirm = None,
            HitAction::Dismiss => {
                self.removal_result = None;
                self.show_help = false;
            }
            HitAction::Swallow => {}
            HitAction::ContextItem(index) => self.activate_context_item(index),
            HitAction::StatusEnter => self.enter(),
            HitAction::StatusSpace => self.toggle_mark(),
            HitAction::StatusR => self.open_review(),
            HitAction::StatusFilter => self.open_filter(),
            HitAction::StatusHelp => {
                self.show_help = true;
            }
            HitAction::StatusQuit => {
                self.should_quit = true;
            }
            HitAction::StatusCancelScan => {
                self.cancel_scan();
            }
        }
        self.dirty = true;
    }

    fn click_list_row(&mut self, index: usize) {
        if (index as u64) >= self.total_items {
            return;
        }
        self.selected_index = index;
        self.refresh_view(self.last_list_height);
        let node_id = self.selection;
        let is_dir = self
            .selected_node()
            .map(|node| node.kind.is_dir())
            .unwrap_or(false);
        // A second click on the same row within the double-click window opens a folder.
        let now = Instant::now();
        let double = self
            .last_click
            .map(|(when, last)| {
                last == node_id && now.duration_since(when) < Duration::from_millis(400)
            })
            .unwrap_or(false);
        self.last_click = Some((now, node_id));
        if double && is_dir {
            self.enter();
        }
    }

    fn click_map_tile(&mut self, id: NodeId) {
        if id < 0 {
            self.message = "Aggregate tile — enter the folder or filter to mark items.".to_string();
            return;
        }
        self.select_map_tile(id);
        let is_dir = self
            .map_nodes
            .iter()
            .find(|node| node.id == id)
            .map(|node| node.kind.is_dir())
            .unwrap_or(false);
        let now = Instant::now();
        let double = self
            .last_click
            .map(|(when, last)| last == id && now.duration_since(when) < Duration::from_millis(400))
            .unwrap_or(false);
        self.last_click = Some((now, id));
        if double && is_dir {
            self.enter();
        }
    }

    /// Wheel routing: zoom the map with Ctrl, scroll the list otherwise.
    fn scroll_at(&mut self, point: (u16, u16), direction: i32, ctrl: bool) {
        if intersects(self.map_rect, point) && self.state.view == "map" {
            if ctrl {
                if direction > 0 {
                    self.zoom_map_out();
                } else {
                    self.zoom_map_in();
                }
            }
            // A plain wheel over the map does nothing: the map is not scrollable.
            return;
        }
        self.move_selection(-3 * direction as i64);
    }

    fn review_exclude_click(&mut self) {
        let Some(review) = self.review.as_mut() else {
            return;
        };
        review.exclude_focused();
        if review.items.is_empty() {
            self.message = "Nothing to remove.".to_string();
        }
    }

    /// Confirm from the Review modal: Trash immediately, or arm the typed DELETE step.
    fn review_confirm_click(&mut self, permanent: bool) {
        let Some(review) = self.review.as_mut() else {
            return;
        };
        if review.items.is_empty() {
            self.review = None;
            self.message = "Nothing to remove.".to_string();
            return;
        }
        review.mode = if permanent {
            RemovalMode::Permanent
        } else {
            RemovalMode::Trash
        };
        if permanent {
            review.confirm_input = Some(InputState::new(""));
        } else {
            self.start_removal(RemovalMode::Trash);
        }
    }

    fn confirm_submit(&mut self) {
        let Some(confirm) = self.confirm.as_ref() else {
            return;
        };
        let kind = confirm.kind;
        if kind.requires_word() && confirm.input.text != kind.word() {
            if let Some(confirm) = self.confirm.as_mut() {
                confirm.message = format!("Type {} exactly to confirm.", kind.word());
            }
            return;
        }
        self.confirm = None;
        match kind {
            ConfirmKind::EmptyTrash { .. } => match remove::empty_trash() {
                Ok(()) => {
                    self.trash = None;
                    self.message = "Trash emptied.".to_string();
                    self.disk = platform::disk_space(&self.root_path()).ok();
                }
                Err(error) => {
                    self.message = format!("Could not empty the Trash: {error}");
                }
            },
        }
    }

    /// Right-click: act on whatever is under the pointer.
    fn open_context_menu_at(&mut self, point: (u16, u16)) {
        match self.hit_at(point) {
            Some(HitAction::ListRow(index)) | Some(HitAction::SidebarRow(index)) => {
                self.click_list_row(index);
                self.open_context_menu(point.0, point.1, Some(self.selection));
            }
            Some(HitAction::MapTile(id)) => self.open_context_menu(point.0, point.1, Some(id)),
            _ => self.open_context_menu(point.0, point.1, None),
        }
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
                let raw = input.text.clone();
                let path = normalize_path(&raw);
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

pub fn edit_input(input: &mut InputState, key: KeyEvent) {
    match key.code {
        KeyCode::Backspace => input.backspace(),
        KeyCode::Delete => input.delete(),
        KeyCode::Left => input.left(),
        KeyCode::Right => input.right(),
        KeyCode::Home => input.home(),
        KeyCode::End => input.end(),
        KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => input.clear(),
        KeyCode::Char(ch)
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            input.insert(ch)
        }
        _ => {}
    }
}

fn fs_metadata_dev(path: &std::path::Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path)
        .ok()
        .map(|metadata| metadata.dev())
}

/// Send an OSC 52 clipboard request. Returns false when it cannot be delivered (NO_COLOR-like
/// environments or a closed stdout), so the caller can show the path instead.
fn write_clipboard(text: &str) -> bool {
    use std::io::{IsTerminal, Write};
    let mut out = std::io::stdout();
    if !out.is_terminal() {
        return false;
    }
    let encoded = base64_encode(text.as_bytes());
    let sequence = format!("\x1b]52;c;{encoded}\x07");
    out.write_all(sequence.as_bytes()).is_ok() && out.flush().is_ok()
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(triple >> 18) as usize & 0x3f] as char);
        out.push(TABLE[(triple >> 12) as usize & 0x3f] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(triple >> 6) as usize & 0x3f] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[triple as usize & 0x3f] as char
        } else {
            '='
        });
    }
    out
}

fn intersects(rect: Rect, point: (u16, u16)) -> bool {
    contains(rect, point)
}

fn theme_for(options: &Options, state: &PersistentState) -> Theme {
    if options.no_color || std::env::var_os("NO_COLOR").is_some() {
        return Theme::mono();
    }
    let name = if options.theme == "disktree" {
        state.theme.as_str()
    } else {
        options.theme.as_str()
    };
    match name {
        "ansi" => Theme::ansi(),
        "mono" => Theme::mono(),
        "light" => Theme::light(),
        _ => Theme::dark(),
    }
}

/// Normalize a path typed into the path editor.
///
/// Expands a leading `~`, makes the path absolute relative to the current directory, and folds
/// `.`/`..` lexically so `..` never resolves through a symlink while it is being typed.
pub fn normalize_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    let expanded = if trimmed.is_empty() || trimmed == "~" {
        home_dir()
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        home_dir().join(rest)
    } else {
        PathBuf::from(trimmed)
    };
    let absolute = if expanded.is_absolute() {
        expanded
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(&expanded))
            .unwrap_or(expanded)
    };
    lexical_normalize(&absolute)
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn lexical_normalize(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(Path::new("/")),
            Component::CurDir => {}
            Component::ParentDir => {
                if out.parent().is_none() {
                    // Already at the root: `..` stays put.
                    continue;
                }
                out.pop();
            }
            Component::Normal(part) => out.push(part),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from("/")
    } else {
        out
    }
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
    fn normalize_path_expands_and_folds() {
        let cwd = std::env::current_dir().unwrap();
        assert_eq!(normalize_path(""), home_dir());
        assert_eq!(normalize_path("   "), home_dir());
        assert_eq!(normalize_path("~"), home_dir());
        assert_eq!(normalize_path("~/x"), home_dir().join("x"));
        assert_eq!(normalize_path("./a/./b"), cwd.join("a/b"));
        assert_eq!(normalize_path("/a/b/../c"), PathBuf::from("/a/c"));
        assert_eq!(normalize_path("/.."), PathBuf::from("/"));
        // Whitespace around the input is ignored.
        assert_eq!(normalize_path("  /tmp/x  "), PathBuf::from("/tmp/x"));
    }

    #[test]
    fn input_state_handles_wide_chars() {
        let mut input = InputState::new("日本語");
        assert_eq!(input.cursor, 3);
        input.backspace();
        assert_eq!(input.text, "日本");
    }
}
