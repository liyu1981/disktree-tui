use std::path::PathBuf;

use clap::Parser;

use crate::model::Metric;

#[derive(Debug, Parser)]
#[command(
    name = "disktree-tui",
    version,
    about = "a keyboard and mouse friendly terminal disk space explorer\n\n\
        dtui is a terminal disk-space explorer with a nested treemap: scan a directory,\n\
        see what is large, mark items, review the full paths, and move them to the\n\
        system Trash without leaving the terminal.\n\n\
        GitHub: https://github.com/liyu1981/disktree-tui"
)]
pub struct Cli {
    /// Directory to scan (default: saved path, $DISKTREE_ROOT, or $HOME)
    pub path: Option<PathBuf>,

    /// Initial metric: disk, apparent, or files
    #[arg(short, long)]
    pub metric: Option<String>,

    /// Initial map depth (1-3)
    #[arg(short, long)]
    pub depth: Option<u8>,

    /// Show dot-prefixed entries (default; they hold most of the data)
    #[arg(long)]
    pub hidden: bool,

    /// Hide dot-prefixed entries
    #[arg(long, conflicts_with = "hidden")]
    pub no_hidden: bool,

    /// Scanner reader threads (0 = automatic)
    #[arg(short, long, default_value_t = 0)]
    pub threads: usize,

    /// Theme: disktree, ansi, light, mono
    #[arg(long)]
    pub theme: Option<String>,

    /// Disable color
    #[arg(long)]
    pub no_color: bool,

    /// ASCII-only UI
    #[arg(long)]
    pub ascii: bool,

    /// Disable mouse capture
    #[arg(long)]
    pub no_mouse: bool,

    /// Config file
    #[arg(long)]
    pub config: Option<PathBuf>,

    /// State file (also DISKTREE_STATE)
    #[arg(long)]
    pub state: Option<PathBuf>,

    /// Scan, print totals/errors, and exit
    #[arg(long)]
    pub scan_only: bool,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub path: Option<PathBuf>,
    pub metric: Metric,
    pub depth: u8,
    /// `Some(true)` shows dot-prefixed entries, `Some(false)` hides them, `None` keeps the state.
    pub hidden: Option<bool>,
    pub threads: usize,
    pub theme: String,
    pub no_color: bool,
    pub ascii: bool,
    pub mouse: bool,
    pub config: Option<PathBuf>,
    pub state: Option<PathBuf>,
    pub scan_only: bool,
}

impl Options {
    pub fn from_cli(cli: Cli) -> Self {
        let metric = match cli.metric.as_deref() {
            Some("apparent") => Metric::Apparent,
            Some("files") => Metric::Files,
            _ => Metric::Disk,
        };
        Self {
            path: cli.path,
            metric,
            depth: cli.depth.unwrap_or(2).clamp(1, 3),
            hidden: if cli.no_hidden {
                Some(false)
            } else if cli.hidden {
                Some(true)
            } else {
                None
            },
            threads: cli.threads,
            theme: cli.theme.unwrap_or_else(|| "disktree".to_string()),
            no_color: cli.no_color,
            ascii: cli.ascii,
            mouse: !cli.no_mouse,
            config: cli.config,
            state: cli.state,
            scan_only: cli.scan_only,
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            path: None,
            metric: Metric::Disk,
            depth: 2,
            hidden: None,
            threads: 0,
            theme: "disktree".to_string(),
            no_color: false,
            ascii: false,
            mouse: true,
            config: None,
            state: None,
            scan_only: false,
        }
    }
}
