use iocraft::Color;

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
            bg: Color::Rgb { r: 7, g: 7, b: 8 },
            panel: Color::Rgb {
                r: 16,
                g: 16,
                b: 18,
            },
            panel_alt: Color::Rgb {
                r: 20,
                g: 20,
                b: 22,
            },
            line: Color::Rgb {
                r: 41,
                g: 41,
                b: 45,
            },
            text: Color::Rgb {
                r: 237,
                g: 237,
                b: 240,
            },
            muted: Color::Rgb {
                r: 133,
                g: 133,
                b: 143,
            },
            accent: Color::Rgb {
                r: 101,
                g: 241,
                b: 147,
            },
            accent_dim: Color::Rgb {
                r: 50,
                g: 125,
                b: 87,
            },
            amber: Color::Rgb {
                r: 255,
                g: 211,
                b: 108,
            },
            danger: Color::Rgb {
                r: 255,
                g: 107,
                b: 107,
            },
            info: Color::Rgb {
                r: 114,
                g: 164,
                b: 182,
            },
            selection_bg: Color::Rgb {
                r: 27,
                g: 42,
                b: 32,
            },
        }
    }

    /// Light terminal background: dark text, saturated accents.
    pub fn light() -> Self {
        Self {
            bg: Color::Rgb {
                r: 250,
                g: 250,
                b: 252,
            },
            panel: Color::Rgb {
                r: 240,
                g: 240,
                b: 245,
            },
            panel_alt: Color::Rgb {
                r: 232,
                g: 232,
                b: 238,
            },
            line: Color::Rgb {
                r: 198,
                g: 198,
                b: 208,
            },
            text: Color::Rgb {
                r: 24,
                g: 24,
                b: 28,
            },
            muted: Color::Rgb {
                r: 104,
                g: 104,
                b: 116,
            },
            accent: Color::Rgb {
                r: 23,
                g: 138,
                b: 74,
            },
            accent_dim: Color::Rgb {
                r: 120,
                g: 196,
                b: 154,
            },
            amber: Color::Rgb {
                r: 178,
                g: 110,
                b: 0,
            },
            danger: Color::Rgb {
                r: 190,
                g: 34,
                b: 34,
            },
            info: Color::Rgb {
                r: 50,
                g: 106,
                b: 140,
            },
            selection_bg: Color::Rgb {
                r: 220,
                g: 238,
                b: 226,
            },
        }
    }

    pub fn ansi() -> Self {
        Self {
            bg: Color::Black,
            panel: Color::Black,
            panel_alt: Color::DarkGrey,
            line: Color::DarkGrey,
            text: Color::White,
            muted: Color::Grey,
            accent: Color::Green,
            accent_dim: Color::Green,
            amber: Color::Yellow,
            danger: Color::Red,
            info: Color::Cyan,
            selection_bg: Color::DarkGrey,
        }
    }

    pub fn mono() -> Self {
        Self {
            bg: Color::Black,
            panel: Color::Black,
            panel_alt: Color::Black,
            line: Color::Grey,
            text: Color::White,
            muted: Color::Grey,
            accent: Color::White,
            accent_dim: Color::Grey,
            amber: Color::White,
            danger: Color::White,
            info: Color::Grey,
            selection_bg: Color::DarkGrey,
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
            Category::Code => Color::Rgb {
                r: 71,
                g: 125,
                b: 224,
            },
            Category::Git => Color::Rgb {
                r: 230,
                g: 88,
                b: 131,
            },
            Category::Caches => Color::Rgb {
                r: 233,
                g: 182,
                b: 77,
            },
            Category::Builds => Color::Rgb {
                r: 67,
                g: 205,
                b: 161,
            },
            Category::Toolchains => Color::Rgb {
                r: 158,
                g: 203,
                b: 78,
            },
            Category::AgentData => Color::Rgb {
                r: 227,
                g: 139,
                b: 81,
            },
            Category::Media => Color::Rgb {
                r: 170,
                g: 110,
                b: 229,
            },
            Category::Documents => Color::Rgb {
                r: 114,
                g: 164,
                b: 182,
            },
            Category::Synced => Color::Rgb {
                r: 66,
                g: 185,
                b: 198,
            },
            Category::Other => Color::Rgb {
                r: 98,
                g: 109,
                b: 129,
            },
        }
    }

    pub fn kind_color(kind: NodeKind) -> Color {
        match kind {
            NodeKind::Directory => Color::Rgb {
                r: 101,
                g: 241,
                b: 147,
            },
            NodeKind::File => Color::Rgb {
                r: 237,
                g: 237,
                b: 240,
            },
            NodeKind::Symlink => Color::Rgb {
                r: 114,
                g: 164,
                b: 182,
            },
            NodeKind::Other => Color::Rgb {
                r: 133,
                g: 133,
                b: 143,
            },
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
            Color::Rgb { r, g, b } => {
                let luma = 0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64;
                if luma > 150.0 {
                    Color::Rgb {
                        r: 10,
                        g: 10,
                        b: 12,
                    }
                } else {
                    Color::Rgb {
                        r: 240,
                        g: 240,
                        b: 244,
                    }
                }
            }
            Color::White | Color::Yellow | Color::Cyan | Color::Green => Color::Black,
            _ => Color::White,
        }
    }
}

fn rgb((r, g, b): (u8, u8, u8)) -> Color {
    Color::Rgb { r, g, b }
}

fn lerp(a: (u8, u8, u8), b: (u8, u8, u8), t: f64) -> (u8, u8, u8) {
    let t = t.clamp(0.0, 1.0);
    (
        (a.0 as f64 + (b.0 as f64 - a.0 as f64) * t).round() as u8,
        (a.1 as f64 + (b.1 as f64 - a.1 as f64) * t).round() as u8,
        (a.2 as f64 + (b.2 as f64 - a.2 as f64) * t).round() as u8,
    )
}
