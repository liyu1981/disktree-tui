use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Widget, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::app::App;
use crate::model::{Category, NodeKind, format_bytes, format_count, format_metric};
use crate::theme::Theme;
use crate::treemap::{self, TileNode};

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let theme = app.theme;
    frame.render_widget(Block::default().style(Style::default().bg(theme.bg)), area);

    if area.width < 60 || area.height < 20 {
        draw_too_small(frame, area, &theme);
        return;
    }

    let wide = area.width >= 110;
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(5),
            Constraint::Length(1),
        ])
        .split(area);

    draw_topbar(frame, rows[0], app);
    if wide {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(40), Constraint::Length(36)])
            .split(rows[1]);
        draw_map(frame, cols[0], app);
        draw_sidebar(frame, cols[1], app);
    } else {
        draw_map(frame, rows[1], app);
    }
    draw_status(frame, rows[2], app);

    if app.show_help {
        draw_help(frame, area, &theme);
    }
}

fn draw_topbar(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme;
    let title = Line::from(vec![
        Span::styled(
            " disktree-tui ",
            Style::default()
                .fg(theme.bg)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(app.path_label(), Style::default().fg(theme.text)),
    ]);
    let meta = Line::from(vec![
        Span::styled(
            format!(
                " {} · {} files ",
                format_bytes(app.root_size()),
                format_count(app.root_files())
            ),
            Style::default().fg(theme.muted),
        ),
        Span::styled(
            format!(" [{}] ", app.metric.label()),
            Style::default().fg(theme.accent),
        ),
    ]);
    let block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(theme.line));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(Paragraph::new(vec![title, meta]), inner);
}

fn draw_map(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.line))
        .title(Span::styled(" MAP ", Style::default().fg(theme.muted)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 4 || inner.height < 2 {
        return;
    }

    let tiles = treemap::layout(inner, &app.nodes, 0, app.depth, app.metric, app.cell_aspect);
    let buf = frame.buffer_mut();
    for tile in &tiles {
        let node = &app.nodes[tile.index];
        let base = if node.aggregate {
            theme.panel_alt
        } else {
            Theme::size_color(node.metric_value(app.metric))
        };
        let fill = if app.selected == Some(tile.id) {
            blend(base, theme.accent, 0.28)
        } else {
            base
        };
        buf.set_style(tile.rect, Style::default().bg(fill));
    }

    for tile in &tiles {
        let node = &app.nodes[tile.index];
        let border = if app.selected == Some(tile.id) {
            theme.accent
        } else if node.aggregate {
            theme.muted
        } else {
            theme.line
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(border));
        block.render(tile.rect, buf);
    }

    for tile in &tiles {
        if tile.rect.width < 4 || tile.rect.height < 2 {
            continue;
        }
        let node = &app.nodes[tile.index];
        let inner = Rect {
            x: tile.rect.x + 1,
            y: tile.rect.y + 1,
            width: tile.rect.width.saturating_sub(2),
            height: tile.rect.height.saturating_sub(2),
        };
        let bg = if app.selected == Some(tile.id) {
            blend(
                if node.aggregate {
                    theme.panel_alt
                } else {
                    Theme::size_color(node.metric_value(app.metric))
                },
                theme.accent,
                0.28,
            )
        } else if node.aggregate {
            theme.panel_alt
        } else {
            Theme::size_color(node.metric_value(app.metric))
        };
        let fg = Theme::text_on(bg);
        let name = if node.aggregate {
            format!("▒ {} more", node.name)
        } else {
            node.name.clone()
        };
        let name = truncate(&name, inner.width as usize);
        buf.set_stringn(
            inner.x,
            inner.y,
            &name,
            inner.width as usize,
            Style::default().fg(fg).add_modifier(Modifier::BOLD),
        );
        if inner.height >= 2 && inner.width >= 8 {
            let value = if node.aggregate {
                format_bytes(node.size)
            } else {
                format_metric(app.metric, &node_as_node(node))
            };
            buf.set_stringn(
                inner.x,
                inner.y + 1,
                truncate(&value, inner.width as usize),
                inner.width as usize,
                Style::default().fg(fg),
            );
        }
        if inner.height >= 3 && inner.width >= 18 && !node.aggregate {
            let extra = format!(
                "{} · {} files",
                node.category.label(),
                format_count(node.files)
            );
            buf.set_stringn(
                inner.x,
                inner.y + 2,
                truncate(&extra, inner.width as usize),
                inner.width as usize,
                Style::default().fg(fg),
            );
        }
    }
}

fn node_as_node(node: &TileNode) -> crate::model::Node {
    crate::model::Node {
        id: node.id,
        parent: node.parent,
        name: node.name.clone(),
        kind: node.kind,
        size: node.size,
        apparent: node.apparent,
        files: node.files,
        modified: None,
        category: node.category,
    }
}

fn draw_sidebar(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.line))
        .title(Span::styled(
            " SELECTION ",
            Style::default().fg(theme.muted),
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let selected = app
        .selected
        .and_then(|id| app.nodes.iter().find(|node| node.id == id));
    let mut lines = Vec::new();
    if let Some(node) = selected {
        lines.push(Line::from(Span::styled(
            truncate(&node.name, inner.width as usize),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(Span::styled(
            truncate(&app.path_for(node), inner.width as usize),
            Style::default().fg(theme.muted),
        )));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format_bytes(node.size),
            Style::default().fg(theme.accent),
        )));
        lines.push(Line::from(format!("{} files", format_count(node.files))));
        lines.push(Line::from(format!("kind: {}", node.category.label())));
        if node.aggregate {
            lines.push(Line::from(Span::styled(
                "aggregate · not markable",
                Style::default().fg(theme.amber),
            )));
        }
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled("[Open] ", Style::default().fg(theme.accent)),
            Span::styled("[Mark] ", Style::default().fg(theme.muted)),
            Span::styled("[Copy path]", Style::default().fg(theme.muted)),
        ]));
    } else {
        lines.push(Line::from(Span::styled(
            "Select a tile",
            Style::default().fg(theme.muted),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!("CONTENTS · {} items", app.nodes.len()),
        Style::default().fg(theme.muted),
    )));
    for node in app
        .nodes
        .iter()
        .filter(|node| node.parent == Some(0))
        .take(8)
    {
        let marker = match node.kind {
            NodeKind::Directory => "▸",
            NodeKind::File => "·",
            NodeKind::Symlink => "↳",
            NodeKind::Other => "?",
        };
        lines.push(Line::from(vec![
            Span::styled(
                format!("{marker} "),
                Style::default().fg(Theme::category_color(node.category)),
            ),
            Span::styled(truncate(&node.name, 20), Style::default().fg(theme.text)),
            Span::styled(
                format!(" {:>9}", format_bytes(node.size)),
                Style::default().fg(theme.muted),
            ),
        ]));
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn draw_status(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme;
    let text = if app.show_help {
        "HELP · ? or Esc close"
    } else {
        "READY · ↑↓←→ select  Enter open  Space mark  R review  ? help  q quit"
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!(" {text}"),
            Style::default().fg(theme.muted).bg(theme.panel),
        ))),
        area,
    );
}

fn draw_help(frame: &mut Frame, area: Rect, theme: &Theme) {
    let width = area.width.min(74);
    let height = area.height.min(26);
    let popup = Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, popup);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(Span::styled(" Help ", Style::default().fg(theme.accent)));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let lines = vec![
        Line::from(Span::styled(
            "Navigation",
            Style::default().fg(theme.accent),
        )),
        Line::from("  ↑↓←→ / hjkl   move selection"),
        Line::from("  Enter          open folder / show details"),
        Line::from("  Backspace      parent folder"),
        Line::from("  Tab            switch focus"),
        Line::from(""),
        Line::from(Span::styled("View", Style::default().fg(theme.accent))),
        Line::from("  m              metric: disk / apparent / files"),
        Line::from("  H              hidden files"),
        Line::from("  1 / 2 / 3      map depth"),
        Line::from("  s / S          sort / reverse"),
        Line::from("  /              filter"),
        Line::from("  + - 0          zoom / fit"),
        Line::from(""),
        Line::from(Span::styled("Selection", Style::default().fg(theme.accent))),
        Line::from("  Space          mark / unmark"),
        Line::from("  R              review marked"),
        Line::from("  U              clear marks"),
        Line::from(""),
        Line::from(Span::styled("Removal", Style::default().fg(theme.accent))),
        Line::from("  Enter          confirm (in Review)"),
        Line::from("  D              permanent delete (type DELETE)"),
        Line::from("  E              empty Trash (type EMPTY)"),
        Line::from(""),
        Line::from(Span::styled("Mouse", Style::default().fg(theme.accent))),
        Line::from("  click select · double-click open · right-click menu"),
        Line::from("  wheel scroll · Ctrl+wheel zoom · drag pan"),
        Line::from(""),
        Line::from(Span::styled(
            "? / Esc close · q quit",
            Style::default().fg(theme.muted),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

fn draw_too_small(frame: &mut Frame, area: Rect, theme: &Theme) {
    let text = format!(
        "disktree-tui needs at least 60×20.\nCurrent: {}×{}.\nResize the terminal or press q to quit.",
        area.width, area.height
    );
    frame.render_widget(
        Paragraph::new(text)
            .style(Style::default().fg(theme.text).bg(theme.bg))
            .wrap(Wrap { trim: true }),
        area,
    );
}

pub fn truncate(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if text.width() <= width {
        return text.to_string();
    }
    if width == 1 {
        return "…".to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w + 1 > width {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}

fn blend(a: ratatui::style::Color, b: ratatui::style::Color, t: f32) -> ratatui::style::Color {
    let (ar, ag, ab) = color_rgb(a);
    let (br, bg, bb) = color_rgb(b);
    let t = t.clamp(0.0, 1.0);
    ratatui::style::Color::Rgb(
        (ar as f32 + (br as f32 - ar as f32) * t).round() as u8,
        (ag as f32 + (bg as f32 - ag as f32) * t).round() as u8,
        (ab as f32 + (bb as f32 - ab as f32) * t).round() as u8,
    )
}

fn color_rgb(color: ratatui::style::Color) -> (u8, u8, u8) {
    match color {
        ratatui::style::Color::Rgb(r, g, b) => (r, g, b),
        ratatui::style::Color::Black => (0, 0, 0),
        ratatui::style::Color::White => (255, 255, 255),
        ratatui::style::Color::Gray => (128, 128, 128),
        ratatui::style::Color::DarkGray => (64, 64, 64),
        ratatui::style::Color::Red => (255, 0, 0),
        ratatui::style::Color::Green => (0, 255, 0),
        ratatui::style::Color::Yellow => (255, 255, 0),
        ratatui::style::Color::Blue => (0, 0, 255),
        ratatui::style::Color::Magenta => (255, 0, 255),
        ratatui::style::Color::Cyan => (0, 255, 255),
        _ => (128, 128, 128),
    }
}

pub fn demo_nodes() -> Vec<TileNode> {
    let mut nodes = Vec::new();
    let specs = [
        (
            1,
            "node_modules",
            4_200_000_000u64,
            Category::Caches,
            NodeKind::Directory,
        ),
        (
            2,
            "target",
            2_100_000_000,
            Category::Builds,
            NodeKind::Directory,
        ),
        (3, ".git", 1_100_000_000, Category::Git, NodeKind::Directory),
        (4, "src", 800_000_000, Category::Code, NodeKind::Directory),
        (
            5,
            "assets",
            400_000_000,
            Category::Media,
            NodeKind::Directory,
        ),
        (6, "README.md", 12_000, Category::Documents, NodeKind::File),
        (7, "more", 900_000_000, Category::Other, NodeKind::Directory),
    ];
    for (id, name, size, category, kind) in specs {
        nodes.push(TileNode {
            id,
            parent: Some(0),
            name: name.to_string(),
            kind,
            size,
            apparent: size,
            files: if kind.is_dir() { size / 100_000 } else { 1 },
            category,
            depth: 1,
            aggregate: id == 7,
        });
    }
    // Nested children under src.
    for (i, (name, size)) in [
        ("main.rs", 40_000_000u64),
        ("ui.rs", 30_000_000),
        ("model.rs", 20_000_000),
        ("tests", 10_000_000),
    ]
    .into_iter()
    .enumerate()
    {
        nodes.push(TileNode {
            id: 100 + i as i64,
            parent: Some(4),
            name: name.to_string(),
            kind: if name == "tests" {
                NodeKind::Directory
            } else {
                NodeKind::File
            },
            size,
            apparent: size,
            files: 1,
            category: Category::Code,
            depth: 2,
            aggregate: false,
        });
    }
    nodes
}
