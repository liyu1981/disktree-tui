use std::path::Path;

use serde::{Deserialize, Serialize};

pub type NodeId = i64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Metric {
    #[default]
    Disk,
    Apparent,
    Files,
}

impl Metric {
    pub const ALL: [Metric; 3] = [Metric::Disk, Metric::Apparent, Metric::Files];

    pub fn label(self) -> &'static str {
        match self {
            Metric::Disk => "Disk size",
            Metric::Apparent => "Apparent",
            Metric::Files => "Files",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Metric::Disk => "disk",
            Metric::Apparent => "apparent",
            Metric::Files => "files",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Metric::Disk => Metric::Apparent,
            Metric::Apparent => Metric::Files,
            Metric::Files => Metric::Disk,
        }
    }

    pub fn value(self, node: &Node) -> u64 {
        match self {
            Metric::Disk => node.size,
            Metric::Apparent => node.apparent,
            Metric::Files => node.files,
        }
    }
}

/// A rectangle in screen coordinates, used for layout and hit-testing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl Rect {
    pub fn new(x: u16, y: u16, width: u16, height: u16) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> u16 {
        self.x.saturating_add(self.width)
    }

    pub fn bottom(&self) -> u16 {
        self.y.saturating_add(self.height)
    }

    pub fn area(&self) -> u32 {
        u32::from(self.width) * u32::from(self.height)
    }

    pub fn intersects(&self, point: (u16, u16)) -> bool {
        point.0 >= self.x && point.0 < self.right() && point.1 >= self.y && point.1 < self.bottom()
    }

    pub fn contains(&self, point: (u16, u16)) -> bool {
        self.intersects(point)
    }

    pub fn intersection(&self, other: &Rect) -> Option<Rect> {
        let x1 = self.x.max(other.x);
        let y1 = self.y.max(other.y);
        let x2 = self.right().min(other.right());
        let y2 = self.bottom().min(other.bottom());
        if x1 < x2 && y1 < y2 {
            Some(Rect::new(x1, y1, x2 - x1, y2 - y1))
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Metric,
    Name,
    Modified,
    Files,
}

impl Sort {
    pub fn label(self) -> &'static str {
        match self {
            Sort::Metric => "metric",
            Sort::Name => "name",
            Sort::Modified => "modified",
            Sort::Files => "files",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Sort::Metric => Sort::Name,
            Sort::Name => Sort::Modified,
            Sort::Modified => Sort::Files,
            Sort::Files => Sort::Metric,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NodeKind {
    #[default]
    Directory,
    File,
    Symlink,
    Other,
}

impl NodeKind {
    pub fn as_i64(self) -> i64 {
        match self {
            NodeKind::Directory => 0,
            NodeKind::File => 1,
            NodeKind::Symlink => 2,
            NodeKind::Other => 3,
        }
    }

    pub fn from_i64(value: i64) -> Self {
        match value {
            0 => NodeKind::Directory,
            1 => NodeKind::File,
            2 => NodeKind::Symlink,
            _ => NodeKind::Other,
        }
    }

    pub fn is_dir(self) -> bool {
        matches!(self, NodeKind::Directory)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Category {
    Code,
    Git,
    Caches,
    Builds,
    Toolchains,
    AgentData,
    Media,
    Documents,
    Synced,
    #[default]
    Other,
}

impl Category {
    pub const ALL: [Category; 10] = [
        Category::Code,
        Category::Git,
        Category::Caches,
        Category::Builds,
        Category::Toolchains,
        Category::AgentData,
        Category::Media,
        Category::Documents,
        Category::Synced,
        Category::Other,
    ];

    pub fn as_i64(self) -> i64 {
        match self {
            Category::Code => 0,
            Category::Git => 1,
            Category::Caches => 2,
            Category::Builds => 3,
            Category::Toolchains => 4,
            Category::AgentData => 5,
            Category::Media => 6,
            Category::Documents => 7,
            Category::Synced => 8,
            Category::Other => 9,
        }
    }

    pub fn from_i64(value: i64) -> Self {
        match value {
            0 => Category::Code,
            1 => Category::Git,
            2 => Category::Caches,
            3 => Category::Builds,
            4 => Category::Toolchains,
            5 => Category::AgentData,
            6 => Category::Media,
            7 => Category::Documents,
            8 => Category::Synced,
            _ => Category::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Category::Code => "Code",
            Category::Git => "Git",
            Category::Caches => "Caches",
            Category::Builds => "Builds",
            Category::Toolchains => "Toolchains",
            Category::AgentData => "Agent data",
            Category::Media => "Media",
            Category::Documents => "Documents",
            Category::Synced => "Synced",
            Category::Other => "Other",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub name: String,
    pub kind: NodeKind,
    pub size: u64,
    pub apparent: u64,
    pub files: u64,
    pub modified: Option<i64>,
    pub category: Category,
}

impl Node {
    pub fn metric_value(&self, metric: Metric) -> u64 {
        metric.value(self)
    }

    pub fn is_dir(&self) -> bool {
        self.kind.is_dir()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Totals {
    pub size: u64,
    pub apparent: u64,
    pub files: u64,
}

impl Totals {
    pub fn add(&mut self, other: Totals) {
        self.size = self.size.saturating_add(other.size);
        self.apparent = self.apparent.saturating_add(other.apparent);
        self.files = self.files.saturating_add(other.files);
    }

    pub fn metric(&self, metric: Metric) -> u64 {
        match metric {
            Metric::Disk => self.size,
            Metric::Apparent => self.apparent,
            Metric::Files => self.files,
        }
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn format_count(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn format_metric(metric: Metric, node: &Node) -> String {
    match metric {
        Metric::Files => format_count(node.files),
        _ => format_bytes(metric.value(node)),
    }
}

/// Classify a path into a coarse category using path and extension rules.
/// This is intentionally conservative; the UI uses it for an optional color mode.
pub fn classify(path: &Path) -> Category {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    if lower.contains("/.git/") || name == ".git" {
        return Category::Git;
    }
    if lower.contains("/node_modules/")
        || lower.contains("/.cache/")
        || lower.contains("/caches/")
        || lower.contains("/pkg/mod/")
        || name == "node_modules"
        || name == ".cache"
    {
        return Category::Caches;
    }
    if lower.contains("/target/")
        || lower.contains("/build/")
        || lower.contains("/dist/")
        || lower.contains("/deriveddata/")
        || name == "target"
        || name == "build"
        || name == "dist"
    {
        return Category::Builds;
    }
    if lower.contains("/.cargo/")
        || lower.contains("/.rustup/")
        || lower.contains("/toolchains/")
        || lower.contains("/.bun/")
        || lower.contains("/.npm/")
        || name == ".cargo"
        || name == ".rustup"
    {
        return Category::Toolchains;
    }
    if lower.contains("/.codex/")
        || lower.contains("/.claude/")
        || lower.contains("/.cursor/")
        || lower.contains("/sessions/")
    {
        return Category::AgentData;
    }
    if lower.contains("/dropbox/")
        || lower.contains("/onedrive/")
        || lower.contains("/icloud/")
        || lower.contains("/mobile documents/")
    {
        return Category::Synced;
    }
    if lower.contains("/pictures/")
        || lower.contains("/movies/")
        || lower.contains("/music/")
        || matches!(
            extension(&name).as_str(),
            "mp4"
                | "mkv"
                | "mov"
                | "avi"
                | "webm"
                | "mp3"
                | "flac"
                | "wav"
                | "ogg"
                | "jpg"
                | "jpeg"
                | "png"
                | "gif"
                | "webp"
                | "heic"
                | "svg"
                | "tiff"
        )
    {
        return Category::Media;
    }
    if lower.contains("/documents/")
        || matches!(
            extension(&name).as_str(),
            "pdf" | "doc" | "docx" | "txt" | "md" | "pages" | "xls" | "xlsx" | "ppt" | "pptx"
        )
    {
        return Category::Documents;
    }
    if matches!(
        extension(&name).as_str(),
        "rs" | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "py"
            | "go"
            | "rb"
            | "swift"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "java"
            | "kt"
            | "scala"
            | "sh"
            | "toml"
            | "yaml"
            | "yml"
            | "json"
    ) || lower.contains("/src/")
        || lower.contains("/code/")
    {
        return Category::Code;
    }

    Category::Other
}

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}
