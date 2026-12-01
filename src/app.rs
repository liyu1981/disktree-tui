use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::model::{Metric, NodeId};
use crate::theme::Theme;
use crate::treemap::TileNode;
use crate::ui;

pub struct App {
    pub theme: Theme,
    pub nodes: Vec<TileNode>,
    pub selected: Option<NodeId>,
    pub show_help: bool,
    pub should_quit: bool,
    pub metric: Metric,
    pub depth: u8,
    pub cell_aspect: f64,
    pub message: String,
}

impl App {
    pub fn demo() -> Self {
        let nodes = ui::demo_nodes();
        Self {
            theme: Theme::dark(),
            selected: Some(1),
            nodes,
            show_help: false,
            should_quit: false,
            metric: Metric::Disk,
            depth: 2,
            cell_aspect: 2.0,
            message: "Demo map · Phase 0 spike".to_string(),
        }
    }

    pub fn path_label(&self) -> &'static str {
        "/home/yli/projects/disktree-tui (demo)"
    }

    pub fn root_size(&self) -> u64 {
        self.nodes
            .iter()
            .filter(|node| node.parent == Some(0))
            .map(|node| node.size)
            .sum()
    }

    pub fn root_files(&self) -> u64 {
        self.nodes
            .iter()
            .filter(|node| node.parent == Some(0))
            .map(|node| node.files)
            .sum()
    }

    pub fn path_for(&self, node: &TileNode) -> String {
        let mut parts = vec![node.name.clone()];
        let mut parent = node.parent;
        let mut guard = 0;
        while let Some(id) = parent {
            if id == 0 || guard > 32 {
                break;
            }
            if let Some(p) = self.nodes.iter().find(|candidate| candidate.id == id) {
                parts.push(p.name.clone());
                parent = p.parent;
            } else {
                break;
            }
            guard += 1;
        }
        parts.reverse();
        format!("/home/yli/projects/disktree-tui/{}", parts.join("/"))
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        if key.kind != crossterm::event::KeyEventKind::Press {
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('?') | KeyCode::F(1) => self.show_help = !self.show_help,
            KeyCode::Esc => {
                if self.show_help {
                    self.show_help = false;
                }
            }
            KeyCode::Char('m') => {
                self.metric = self.metric.next();
                self.message = format!("Metric: {}", self.metric.label());
            }
            KeyCode::Char('1') => self.depth = 1,
            KeyCode::Char('2') => self.depth = 2,
            KeyCode::Char('3') => self.depth = 3,
            KeyCode::Char('+') | KeyCode::Char('=') => {
                self.cell_aspect = (self.cell_aspect + 0.25).min(3.0);
            }
            KeyCode::Char('-') => {
                self.cell_aspect = (self.cell_aspect - 0.25).max(1.0);
            }
            KeyCode::Down | KeyCode::Char('j') => self.select_next(1),
            KeyCode::Up | KeyCode::Char('k') => self.select_next(-1),
            KeyCode::Tab => self.select_next(1),
            KeyCode::BackTab => self.select_next(-1),
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.should_quit = true;
            }
            _ => {}
        }
    }

    fn select_next(&mut self, delta: i64) {
        if self.nodes.is_empty() {
            return;
        }
        let current = self
            .selected
            .and_then(|id| self.nodes.iter().position(|node| node.id == id))
            .unwrap_or(0) as i64;
        let next = (current + delta).rem_euclid(self.nodes.len() as i64) as usize;
        self.selected = Some(self.nodes[next].id);
    }
}
