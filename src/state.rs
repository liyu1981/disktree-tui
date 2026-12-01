use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::model::{Metric, Sort};

/// How treemap tiles and list markers are colored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    /// Color by the active metric's weight (default).
    #[default]
    Size,
    /// Color by the path/extension category (code, caches, builds, media, ...).
    Kind,
}

impl ColorMode {
    pub fn next(self) -> Self {
        match self {
            ColorMode::Size => ColorMode::Kind,
            ColorMode::Kind => ColorMode::Size,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ColorMode::Size => "size",
            ColorMode::Kind => "kind",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistentState {
    pub version: u32,
    pub last_path: Option<PathBuf>,
    pub metric: Metric,
    pub hidden: bool,
    pub depth: u8,
    pub sort: Sort,
    pub reverse: bool,
    pub theme: String,
    pub color_mode: ColorMode,
    pub view: String,
    pub sidebar_width: u16,
    pub mouse: bool,
    pub sidebar_hidden: bool,
    /// On narrow terminals the sidebar is hidden by default and shown as an overlay.
    pub sidebar_overlay: bool,
    pub cell_aspect: f64,
    pub legend: bool,
}

impl Default for PersistentState {
    fn default() -> Self {
        Self {
            version: 3,
            last_path: None,
            metric: Metric::Disk,
            // Dot-prefixed entries hold a lot of real data (.git, .cache, .zig-cache); hiding
            // them by default made directory totals look wrong.
            hidden: true,
            depth: 2,
            sort: Sort::Metric,
            reverse: false,
            theme: "disktree".to_string(),
            color_mode: ColorMode::Size,
            view: "map".to_string(),
            sidebar_width: 36,
            mouse: true,
            sidebar_hidden: false,
            sidebar_overlay: false,
            // Terminal cells are about twice as tall as they are wide; the layout works in
            // square units, so one cell is worth two rows of "square" space.
            cell_aspect: 2.0,
            legend: true,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Config {
    pub scan: ScanConfig,
    pub ui: UiConfig,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ScanConfig {
    pub threads: usize,
    pub follow_mounts: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub theme: String,
    pub sidebar_width: u16,
    pub mouse: bool,
    pub ascii: bool,
    pub no_color: bool,
    pub cell_aspect: f64,
    pub depth: u8,
    pub legend: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: "disktree".to_string(),
            sidebar_width: 36,
            mouse: true,
            ascii: false,
            no_color: false,
            cell_aspect: 2.0,
            depth: 2,
            legend: true,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        toml::from_str(&text).unwrap_or_default()
    }
}

impl PersistentState {
    pub fn load(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        match serde_json::from_str::<PersistentState>(&text) {
            Ok(mut state) => {
                // v2 fixed the default cell aspect: v1 stored 1.0, which laid every tile out as a
                // tall rectangle.
                if state.version < 2 {
                    state.cell_aspect = 2.0;
                }
                // v3 shows dot-prefixed entries by default: they were always part of the scan, but
                // hiding them made a directory's total larger than the sum of what it showed.
                if state.version < 3 {
                    state.hidden = true;
                    state.version = 3;
                }
                state
            }
            Err(_) => {
                let bad = path.with_extension("json.bad");
                let _ = fs::rename(path, bad);
                Self::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
        }
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(self)?;
        fs::write(&tmp, text).with_context(|| format!("write {}", tmp.display()))?;
        fs::rename(&tmp, path).with_context(|| format!("replace {}", path.display()))?;
        Ok(())
    }
}

pub fn state_path() -> PathBuf {
    if let Some(path) = std::env::var_os("DISKTREE_STATE") {
        return PathBuf::from(path);
    }
    base_dir("state").join("state.json")
}

pub fn config_path() -> PathBuf {
    base_dir("config").join("config.toml")
}

fn base_dir(kind: &str) -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/disktree-tui")
    } else if kind == "state" {
        std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/state"))
            .join("disktree-tui")
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
            .join("disktree-tui")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/state.json");
        let state = PersistentState {
            last_path: Some(PathBuf::from("/tmp/example")),
            metric: Metric::Files,
            depth: 3,
            sort: Sort::Name,
            hidden: true,
            ..PersistentState::default()
        };
        state.save(&path).unwrap();
        let loaded = PersistentState::load(&path);
        assert_eq!(loaded.last_path, Some(PathBuf::from("/tmp/example")));
        assert_eq!(loaded.metric, Metric::Files);
        assert_eq!(loaded.depth, 3);
        assert_eq!(loaded.sort, Sort::Name);
        assert!(loaded.hidden);
    }

    #[test]
    fn old_states_get_the_new_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        std::fs::write(&path, br#"{"version":1,"cell_aspect":1.0}"#).unwrap();
        let loaded = PersistentState::load(&path);
        assert_eq!(loaded.version, 3);
        assert_eq!(loaded.cell_aspect, 2.0);
        // Dot-prefixed entries were hidden by default up to v2, making totals look wrong.
        assert!(loaded.hidden);
    }

    #[test]
    fn corrupt_state_is_backed_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        std::fs::write(&path, b"not json").unwrap();
        let loaded = PersistentState::load(&path);
        assert_eq!(loaded.metric, Metric::Disk);
        assert!(dir.path().join("state.json.bad").exists());
    }
}
