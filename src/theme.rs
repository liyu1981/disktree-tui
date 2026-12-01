use ratatui::style::Color;

use crate::model::{Category, Metric, NodeKind};

use crate::state::ColorMode;

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub bg: Color,
    pub panel: Color,
    pub panel_alt: Color,
    pub line: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_dim: Color,
    pub amber: Color,
    pub danger: Color,
    pub info: Color,
    pub selection_bg: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            bg: Color::Rgb(7, 7, 8),
            panel: Color::Rgb(16, 16, 18),
            panel_alt: Color::Rgb(20, 20, 22),
            line: Color::Rgb(41, 41, 45),
            text: Color::Rgb(237, 237, 240),
            muted: Color::Rgb(133, 133, 143),
            accent: Color::Rgb(101, 241, 147),
            accent_dim: Color::Rgb(50, 125, 87),
            amber: Color::Rgb(255, 211, 108),
            danger: Color::Rgb(255, 107, 107),
            info: Color::Rgb(114, 164, 182),
            selection_bg: Color::Rgb(27, 42, 32),
        }
    }

    /// Light terminal background: dark text, saturated accents.
    pub fn light() -> Self {
        Self {
            bg: Color::Rgb(250, 250, 252),
            panel: Color::Rgb(240, 240, 245),
            panel_alt: Color::Rgb(232, 232, 238),
            line: Color::Rgb(198, 198, 208),
            text: Color::Rgb(24, 24, 28),
            muted: Color::Rgb(104, 104, 116),
            accent: Color::Rgb(23, 138, 74),
            accent_dim: Color::Rgb(120, 196, 154),
            amber: Color::Rgb(178, 110, 0),
            danger: Color::Rgb(190, 34, 34),
            info: Color::Rgb(50, 106, 140),
            selection_bg: Color::Rgb(220, 238, 226),
        }
    }

    pub fn ansi() -> Self {
        Self {
            bg: Color::Black,
            panel: Color::Black,
            panel_alt: Color::DarkGray,
            line: Color::DarkGray,
            text: Color::White,
            muted: Color::Gray,
            accent: Color::Green,
            accent_dim: Color::Green,
            amber: Color::Yellow,
            danger: Color::Red,
            info: Color::Cyan,
            selection_bg: Color::DarkGray,
        }
    }

    pub fn mono() -> Self {
        Self {
            bg: Color::Black,
            panel: Color::Black,
            panel_alt: Color::Black,
            line: Color::Gray,
            text: Color::White,
            muted: Color::Gray,
            accent: Color::White,
            accent_dim: Color::Gray,
            amber: Color::White,
            danger: Color::White,
            info: Color::Gray,
            selection_bg: Color::DarkGray,
        }
    }

    pub fn size_color(bytes: u64) -> Color {
        const MB: u64 = 1024 * 1024;
        const GB: u64 = 1024 * MB;
        const STOPS: [(u64, (u8, u8, u8)); 6] = [
            (MB, (59, 66, 82)),
            (10 * MB, (76, 95, 184)),
            (100 * MB, (47, 181, 154)),
            (GB, (156, 193, 63)),
            (4 * GB, (232, 162, 58)),
            (10 * GB, (229, 72, 77)),
        ];

        if bytes <= STOPS[0].0 {
            return rgb(STOPS[0].1);
        }
        for pair in STOPS.windows(2) {
            let (lo_b, lo_c) = pair[0];
            let (hi_b, hi_c) = pair[1];
            if bytes <= hi_b {
                let t = (bytes as f64 - lo_b as f64) / (hi_b as f64 - lo_b as f64);
                return rgb(lerp(lo_c, hi_c, t));
            }
        }
        rgb(STOPS[STOPS.len() - 1].1)
    }

    pub fn category_color(category: Category) -> Color {
        match category {
            Category::Code => Color::Rgb(71, 125, 224),
            Category::Git => Color::Rgb(230, 88, 131),
            Category::Caches => Color::Rgb(233, 182, 77),
            Category::Builds => Color::Rgb(67, 205, 161),
            Category::Toolchains => Color::Rgb(158, 203, 78),
            Category::AgentData => Color::Rgb(227, 139, 81),
            Category::Media => Color::Rgb(170, 110, 229),
            Category::Documents => Color::Rgb(114, 164, 182),
            Category::Synced => Color::Rgb(66, 185, 198),
            Category::Other => Color::Rgb(98, 109, 129),
        }
    }

    pub fn kind_color(kind: NodeKind) -> Color {
        match kind {
            NodeKind::Directory => Color::Rgb(101, 241, 147),
            NodeKind::File => Color::Rgb(237, 237, 240),
            NodeKind::Symlink => Color::Rgb(114, 164, 182),
            NodeKind::Other => Color::Rgb(133, 133, 143),
        }
    }

    /// Color a tile by size or by category, depending on the active color mode.
    pub fn tile_color(mode: ColorMode, node: &crate::treemap::TileNode, metric: Metric) -> Color {
        match mode {
            ColorMode::Size => {
                let weight = match metric {
                    Metric::Disk => node.size,
                    Metric::Apparent => node.apparent,
                    Metric::Files => node.files,
                };
                Self::size_color(weight)
            }
            ColorMode::Kind => Self::category_color(node.category),
        }
    }

    pub fn text_on(bg: Color) -> Color {
        match bg {
            Color::Rgb(r, g, b) => {
                let luma = 0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64;
                if luma > 150.0 {
                    Color::Rgb(10, 10, 12)
                } else {
                    Color::Rgb(240, 240, 244)
                }
            }
            Color::White | Color::Yellow | Color::Cyan | Color::LightGreen => Color::Black,
            _ => Color::White,
        }
    }
}

fn rgb((r, g, b): (u8, u8, u8)) -> Color {
    Color::Rgb(r, g, b)
}

fn lerp(a: (u8, u8, u8), b: (u8, u8, u8), t: f64) -> (u8, u8, u8) {
    let t = t.clamp(0.0, 1.0);
    (
        (a.0 as f64 + (b.0 as f64 - a.0 as f64) * t).round() as u8,
        (a.1 as f64 + (b.1 as f64 - a.1 as f64) * t).round() as u8,
        (a.2 as f64 + (b.2 as f64 - a.2 as f64) * t).round() as u8,
    )
}
