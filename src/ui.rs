use std::collections::HashSet;

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Widget, Wrap};
use unicode_width::UnicodeWidthChar;
use unicode_width::UnicodeWidthStr;

use crate::app::App;
use crate::model::{Metric, Node, NodeKind, format_bytes, format_count, format_metric};
use crate::theme::Theme;
use crate::treemap;

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let theme = app.theme;
    frame.render_widget(Block::default().style(Style::default().bg(theme.bg)), area);

    if area.width < 60 || area.height < 18 {
        draw_too_small(frame, area, &theme);
        return;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(5),
            Constraint::Length(1),
        ])
        .split(area);

    draw_topbar(frame, rows[0], app);
    draw_body(frame, rows[1], app);
    draw_status(frame, rows[2], app);

    if app.show_help {
        draw_help(frame, area, &theme);
    }
    if app.scan.is_some() {
        draw_progress(frame, area, app);
    }
}

fn draw_body(frame: &mut Frame, area: Rect, app: &mut App) {
    let wide = area.width >= 104;
    if wide {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(40), Constraint::Length(38)])
            .split(area);
        draw_main_panel(frame, cols[0], app);
        draw_sidebar(frame, cols[1], app);
    } else {
        draw_main_panel(frame, area, app);
    }
}

fn draw_main_panel(frame: &mut Frame, area: Rect, app: &mut App) {
    if app.state.view == "list" {
        draw_list(frame, area, app);
    } else {
        draw_map(frame, area, app);
    }
}

fn draw_topbar(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme;
    let root = app.root.as_ref();
    let root_name = root.map(|node| node.name.clone()).unwrap_or_default();
    let total_size = root.map(|node| node.size).unwrap_or(0);
    let total_files = root.map(|node| node.files).unwrap_or(0);

    let title = Line::from(vec![
        Span::styled(
            " disktree-tui ",
            Style::default()
                .fg(theme.bg)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            truncate(&root_name, area.width.saturating_sub(20) as usize),
            Style::default().fg(theme.text),
        ),
    ]);
    let disk = app
        .disk
        .map(|disk| {
            format!(
                "disk {} / {} free",
                format_bytes(disk.available),
                format_bytes(disk.total)
            )
        })
        .unwrap_or_else(|| "disk ?".to_string());
    let meta = Line::from(vec![
        Span::styled(
            format!(
                " {} · {} files ",
                format_bytes(total_size),
                format_count(total_files)
            ),
            Style::default().fg(theme.muted),
        ),
        Span::styled(
            format!("[{}] ", app.state.metric.short()),
            Style::default().fg(theme.accent),
        ),
        Span::styled(format!("· {} ", disk), Style::default().fg(theme.muted)),
        Span::styled(
            format!("· depth {} ", app.state.depth),
            Style::default().fg(theme.muted),
        ),
    ]);
    let crumb = breadcrumb(app, area.width.saturating_sub(2) as usize);
    let crumb_line = Line::from(vec![
        Span::styled("  ", Style::default()),
        Span::styled(
            truncate(&crumb, area.width.saturating_sub(4) as usize),
            Style::default().fg(theme.muted),
        ),
    ]);
    let block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(theme.line));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(Paragraph::new(vec![title, crumb_line, meta]), inner);
}

fn breadcrumb(app: &App, width: usize) -> String {
    let root = app.root_path();
    let current = app.current_path();
    let root_label = root
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| root.display().to_string());
    let mut parts = vec![root_label];
    if let Ok(relative) = current.strip_prefix(&root) {
        for segment in relative.components() {
            parts.push(segment.as_os_str().to_string_lossy().to_string());
        }
    }
    let full = parts.join(" › ");
    if full.width() <= width {
        return full;
    }
    if parts.len() <= 3 {
        return truncate(&full, width);
    }
    let head = parts.first().cloned().unwrap_or_default();
    let tail: Vec<String> = parts.iter().skip(parts.len() - 2).cloned().collect();
    truncate(&format!("{head} › … › {}", tail.join(" › ")), width)
}

fn draw_map(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme;
    let title = format!(" MAP · {} ", current_label(app));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.line))
        .title(Span::styled(title, Style::default().fg(theme.muted)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.tile_hits.clear();
    if inner.width < 4 || inner.height < 2 {
        return;
    }
    if app.map_nodes.is_empty() {
        frame.render_widget(
            Paragraph::new(Span::styled(
                "No data to map.",
                Style::default().fg(theme.muted),
            )),
            inner,
        );
        return;
    }

    let tiles = treemap::layout(
        inner,
        &app.map_nodes,
        app.current,
        app.state.depth,
        app.state.metric,
        app.cell_aspect(),
    );
    let buf = frame.buffer_mut();
    let mut parents: HashSet<i64> = HashSet::new();
    for tile in &tiles {
        if let Some(parent) = app.map_nodes[tile.index].parent {
            parents.insert(parent);
        }
    }
    for tile in &tiles {
        let node = &app.map_nodes[tile.index];
        let base = tile_fill(&theme, app, node);
        buf.set_style(tile.rect, Style::default().bg(base));
    }
    for tile in &tiles {
        let node = &app.map_nodes[tile.index];
        let selected = app.selection == tile.id && tile.id >= 0;
        let border = if selected {
            theme.accent
        } else if node.aggregate {
            theme.muted
        } else {
            theme.line
        };
        let mut block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(border));
        if parents.contains(&tile.id) && tile.rect.width >= 4 {
            let label = format!(
                " {} ",
                truncate(&node.name, tile.rect.width.saturating_sub(4) as usize)
            );
            block = block.title(Span::styled(label, Style::default().fg(theme.text)));
        }
        block.render(tile.rect, buf);
        app.tile_hits.push((tile.rect, tile.id));
    }
    for tile in &tiles {
        if parents.contains(&tile.id) {
            continue;
        }
        if tile.rect.width < 4 || tile.rect.height < 2 {
            continue;
        }
        let node = &app.map_nodes[tile.index];
        let inner = Rect {
            x: tile.rect.x + 1,
            y: tile.rect.y + 1,
            width: tile.rect.width.saturating_sub(2),
            height: tile.rect.height.saturating_sub(2),
        };
        let bg = tile_fill(&theme, app, node);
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
        if inner.height >= 2 && inner.width >= 6 {
            let value = if node.aggregate {
                format_bytes(node.size)
            } else {
                match app.state.metric {
                    Metric::Files => format!("{} files", format_count(node.files)),
                    _ => format_bytes(node.metric_value(app.state.metric)),
                }
            };
            buf.set_stringn(
                inner.x,
                inner.y + 1,
                truncate(&value, inner.width as usize),
                inner.width as usize,
                Style::default().fg(fg),
            );
        }
        if inner.height >= 3 && inner.width >= 16 && !node.aggregate {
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

fn tile_fill(theme: &Theme, app: &App, node: &crate::treemap::TileNode) -> Color {
    let base = if node.aggregate {
        theme.panel_alt
    } else {
        match app.state.metric {
            Metric::Files => Theme::category_color(node.category),
            _ => Theme::size_color(node.metric_value(app.state.metric)),
        }
    };
    if app.selection == node.id && node.id >= 0 {
        blend(base, theme.accent, 0.28)
    } else {
        base
    }
}

fn draw_list(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme;
    let title = format!(
        " LIST · {}{} ",
        current_label(app),
        app.filter
            .as_ref()
            .map(|filter| format!(" · /{filter}/"))
            .unwrap_or_default()
    );
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.line))
        .title(Span::styled(title, Style::default().fg(theme.muted)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.list_rect = inner;
    if inner.width < 8 || inner.height < 1 {
        return;
    }

    let files_w = 9u16.min(inner.width / 6).max(1);
    let size_w = 9u16.min(inner.width / 6).max(1);
    let pct_w = 5u16;
    let fixed = 2 + size_w + 1 + pct_w + 1 + files_w;
    let name_w = inner.width.saturating_sub(fixed);

    let header_style = Style::default()
        .fg(theme.muted)
        .add_modifier(Modifier::BOLD);
    let buf = frame.buffer_mut();
    let header = Rect {
        x: inner.x,
        y: inner.y,
        width: inner.width,
        height: 1,
    };
    buf.set_style(header, Style::default().bg(theme.panel));
    let mut x = inner.x;
    buf.set_stringn(x, inner.y, pad("", 2), 2, header_style);
    x += 2;
    buf.set_stringn(
        x,
        inner.y,
        pad("NAME", name_w as usize),
        name_w as usize,
        header_style,
    );
    x += name_w;
    buf.set_stringn(
        x,
        inner.y,
        right("SIZE", size_w as usize),
        size_w as usize,
        header_style,
    );
    x += size_w;
    buf.set_stringn(x, inner.y, " ", 1, header_style);
    x += 1;
    buf.set_stringn(
        x,
        inner.y,
        right("%", pct_w as usize),
        pct_w as usize,
        header_style,
    );
    x += pct_w;
    buf.set_stringn(x, inner.y, " ", 1, header_style);
    x += 1;
    buf.set_stringn(
        x,
        inner.y,
        right("FILES", files_w as usize),
        files_w as usize,
        header_style,
    );

    let root_size = app.root.as_ref().map(|node| node.size).unwrap_or(0);
    let visible = inner.height.saturating_sub(1) as usize;
    let mut y = inner.y + 1;
    for (i, node) in app.items.iter().enumerate().take(visible) {
        let _ = i;
        if y >= inner.bottom() {
            break;
        }
        let selected = node.id == app.selection;
        let row_style = if selected {
            Style::default()
                .bg(theme.selection_bg)
                .fg(theme.text)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        let row = Rect {
            x: inner.x,
            y,
            width: inner.width,
            height: 1,
        };
        buf.set_style(row, row_style);
        let marker = match node.kind {
            NodeKind::Directory => "▸ ",
            NodeKind::File => "· ",
            NodeKind::Symlink => "↳ ",
            NodeKind::Other => "? ",
        };
        let mut x = inner.x;
        buf.set_stringn(
            x,
            y,
            marker,
            2,
            Style::default()
                .fg(Theme::category_color(node.category))
                .bg(if selected {
                    theme.selection_bg
                } else {
                    theme.bg
                }),
        );
        x += 2;
        let name_style = if node.kind.is_dir() {
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.muted)
        };
        let name_style = if selected {
            name_style.bg(theme.selection_bg)
        } else {
            name_style
        };
        buf.set_stringn(
            x,
            y,
            pad_trunc(&node.name, name_w as usize),
            name_w as usize,
            name_style,
        );
        x += name_w;
        let size = format_bytes(node.size);
        buf.set_stringn(
            x,
            y,
            right(&size, size_w as usize),
            size_w as usize,
            Style::default().fg(if selected { theme.accent } else { theme.text }),
        );
        x += size_w + 1;
        let pct = if root_size == 0 {
            "0%".to_string()
        } else {
            format!("{:.0}%", node.size as f64 * 100.0 / root_size as f64)
        };
        buf.set_stringn(
            x,
            y,
            right(&pct, pct_w as usize),
            pct_w as usize,
            Style::default().fg(theme.muted),
        );
        x += pct_w + 1;
        let files = format_count(node.files);
        buf.set_stringn(
            x,
            y,
            right(&files, files_w as usize),
            files_w as usize,
            Style::default().fg(theme.muted),
        );
        y += 1;
    }

    if app.items.is_empty() && y < inner.bottom() {
        let text = if app.filter.is_some() {
            "No matches for filter."
        } else {
            "Empty directory."
        };
        buf.set_stringn(
            inner.x + 2,
            y,
            text,
            inner.width.saturating_sub(2) as usize,
            Style::default().fg(theme.muted),
        );
    }
}

fn draw_sidebar(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme;
    let page = app.sidebar_page % 3;
    let title = match page {
        0 => " CONTENTS ",
        1 => " DETAILS ",
        _ => " DISK ",
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.line))
        .title(Span::styled(title, Style::default().fg(theme.muted)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let width = inner.width.max(1) as usize;
    let lines = match page {
        0 => contents_lines(app, width),
        1 => details_lines(app, width),
        _ => disk_lines(app, width),
    };
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn contents_lines(app: &App, width: usize) -> Vec<Line<'static>> {
    let theme = app.theme;
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        format!(
            "{} · {} items",
            current_label(app),
            format_count(app.total_items)
        ),
        Style::default()
            .fg(theme.muted)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(""));
    for node in app.items.iter().take(16) {
        let selected = node.id == app.selection;
        let style = if selected {
            Style::default()
                .fg(theme.text)
                .bg(theme.selection_bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        lines.push(Line::from(vec![
            Span::styled(
                format!("{} ", kind_marker(node.kind)),
                Style::default().fg(Theme::category_color(node.category)),
            ),
            Span::styled(truncate(&node.name, width.saturating_sub(12)), style),
            Span::styled(
                format!(" {:>9}", format_bytes(node.size)),
                Style::default().fg(theme.muted),
            ),
        ]));
    }
    if app.items.is_empty() {
        lines.push(Line::from(Span::styled(
            "Empty directory.",
            Style::default().fg(theme.muted),
        )));
    }
    lines
}

fn details_lines(app: &App, width: usize) -> Vec<Line<'static>> {
    let theme = app.theme;
    let mut lines = Vec::new();
    let Some(node) = app.selected_node() else {
        lines.push(Line::from(Span::styled(
            "Nothing selected.",
            Style::default().fg(theme.muted),
        )));
        return lines;
    };
    lines.push(Line::from(Span::styled(
        truncate(&node.name, width),
        Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        truncate(&app.selected_path().display().to_string(), width),
        Style::default().fg(theme.muted),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled(
            format!("{:<10}", format_bytes(node.size)),
            Style::default().fg(theme.accent),
        ),
        Span::styled(
            format!("{} files", format_count(node.files)),
            Style::default().fg(theme.text),
        ),
    ]));
    lines.push(Line::from(vec![
        Span::styled("apparent  ", Style::default().fg(theme.muted)),
        Span::styled(format_bytes(node.apparent), Style::default().fg(theme.text)),
    ]));
    lines.push(Line::from(vec![
        Span::styled("of root   ", Style::default().fg(theme.muted)),
        Span::styled(
            format!("{:.1}%", app.percent_of_root(&node)),
            Style::default().fg(theme.text),
        ),
    ]));
    lines.push(Line::from(vec![
        Span::styled("kind      ", Style::default().fg(theme.muted)),
        Span::styled(
            format!("{} · {}", kind_label(node.kind), node.category.label()),
            Style::default().fg(Theme::category_color(node.category)),
        ),
    ]));
    if let Some(modified) = node.modified {
        lines.push(Line::from(vec![
            Span::styled("modified  ", Style::default().fg(theme.muted)),
            Span::styled(format_time(modified), Style::default().fg(theme.text)),
        ]));
    }
    lines.push(Line::from(""));
    if node.kind.is_dir() {
        lines.push(Line::from(Span::styled(
            "[Enter] open   [Space] mark",
            Style::default().fg(theme.muted),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            "[Space] mark   [y] copy path",
            Style::default().fg(theme.muted),
        )));
    }
    lines
}

fn disk_lines(app: &App, width: usize) -> Vec<Line<'static>> {
    let theme = app.theme;
    let mut lines = Vec::new();
    if let Some(disk) = app.disk {
        lines.push(Line::from(Span::styled(
            "Root filesystem",
            Style::default()
                .fg(theme.muted)
                .add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(""));
        lines.push(disk_bar(disk.used, disk.total, width, &theme));
        lines.push(Line::from(""));
        let pct = if disk.total == 0 {
            0.0
        } else {
            disk.used as f64 * 100.0 / disk.total as f64
        };
        lines.push(Line::from(vec![
            Span::styled("used      ", Style::default().fg(theme.muted)),
            Span::styled(
                format!("{} ({pct:.1}%)", format_bytes(disk.used)),
                Style::default().fg(theme.text),
            ),
        ]));
        lines.push(Line::from(vec![
            Span::styled("available ", Style::default().fg(theme.muted)),
            Span::styled(
                format_bytes(disk.available),
                Style::default().fg(theme.text),
            ),
        ]));
        lines.push(Line::from(vec![
            Span::styled("free      ", Style::default().fg(theme.muted)),
            Span::styled(format_bytes(disk.free), Style::default().fg(theme.text)),
        ]));
        lines.push(Line::from(vec![
            Span::styled("total     ", Style::default().fg(theme.muted)),
            Span::styled(format_bytes(disk.total), Style::default().fg(theme.text)),
        ]));
    } else {
        lines.push(Line::from(Span::styled(
            "Disk information unavailable.",
            Style::default().fg(theme.muted),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Scanned totals",
        Style::default()
            .fg(theme.muted)
            .add_modifier(Modifier::BOLD),
    )));
    if let Some(root) = &app.root {
        lines.push(Line::from(vec![
            Span::styled("on disk   ", Style::default().fg(theme.muted)),
            Span::styled(format_bytes(root.size), Style::default().fg(theme.text)),
        ]));
        lines.push(Line::from(vec![
            Span::styled("apparent  ", Style::default().fg(theme.muted)),
            Span::styled(format_bytes(root.apparent), Style::default().fg(theme.text)),
        ]));
        lines.push(Line::from(vec![
            Span::styled("files     ", Style::default().fg(theme.muted)),
            Span::styled(format_count(root.files), Style::default().fg(theme.text)),
        ]));
    }
    lines
}

fn draw_status(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme;
    if let Some(input) = &app.filter_input {
        let text = format!("/{}", input.text);
        draw_input_line(frame, area, app, "FILTER", &text, input.cursor + 1);
        return;
    }
    if let Some(input) = &app.path_input {
        let text = input.text.clone();
        draw_input_line(frame, area, app, "PATH", &text, input.cursor);
        return;
    }

    let hints = if app.show_help {
        "HELP · ? or Esc close"
    } else {
        "↑↓ select  Enter open  ⌫ parent  Tab sidebar  Space mark  / filter  ? help  q quit"
    };
    let message = if app.message.is_empty() {
        hints.to_string()
    } else {
        format!("{}  ·  {}", app.message, hints)
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!(
                " {}",
                truncate(&message, area.width.saturating_sub(2) as usize)
            ),
            Style::default().fg(theme.muted).bg(theme.panel),
        ))),
        area,
    );
}

fn draw_input_line(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    label: &str,
    text: &str,
    cursor: usize,
) {
    let theme = app.theme;
    let prompt = format!(" {label}: ");
    let available = area.width.saturating_sub(prompt.width() as u16 + 1) as usize;
    let shown = visible_tail(text, available);
    let mut spans = vec![
        Span::styled(prompt, Style::default().fg(theme.accent).bg(theme.panel)),
        Span::styled(shown, Style::default().fg(theme.text).bg(theme.panel)),
    ];
    let _ = cursor;
    spans.push(Span::styled(
        "▏",
        Style::default().fg(theme.accent).bg(theme.panel),
    ));
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.panel)),
        area,
    );
}

fn draw_progress(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme;
    let Some(progress) = &app.progress else {
        return;
    };
    let width = area.width.min(64);
    let height = 8u16;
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
        .title(Span::styled(
            format!(" {} ", progress.phase.label()),
            Style::default().fg(theme.accent),
        ));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let bar_width = inner.width.saturating_sub(2) as usize;
    let percent = progress.percent.unwrap_or(0);
    let filled = (percent as usize * bar_width / 100).min(bar_width);
    let bar = format!(
        "{}{} {:>3}%",
        "█".repeat(filled),
        "░".repeat(bar_width.saturating_sub(filled)),
        percent
    );
    let lines = vec![
        Line::from(Span::styled(bar, Style::default().fg(theme.accent))),
        Line::from(""),
        Line::from(format!(
            " {} folders · {} files",
            format_count(progress.dirs_done),
            format_count(progress.files)
        )),
        Line::from(format!(
            " {} scanned · {} errors",
            format_bytes(progress.bytes),
            format_count(progress.errors)
        )),
        Line::from(Span::styled(
            format!(
                " {}",
                truncate(&progress.current, inner.width.saturating_sub(2) as usize)
            ),
            Style::default().fg(theme.muted),
        )),
        Line::from(Span::styled(
            " Esc cancel",
            Style::default().fg(theme.amber),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

fn draw_help(frame: &mut Frame, area: Rect, theme: &Theme) {
    let width = area.width.min(74);
    let height = area.height.min(28);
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
        Line::from("  ↑ ↓ / j k       move selection"),
        Line::from("  PgUp / PgDn     page"),
        Line::from("  g / G           first / last"),
        Line::from("  Enter           open folder"),
        Line::from("  Backspace       parent folder"),
        Line::from("  Alt+← / Alt+→   history back / forward"),
        Line::from(""),
        Line::from(Span::styled("View", Style::default().fg(theme.accent))),
        Line::from("  v               toggle map / list"),
        Line::from("  m               metric: disk / apparent / files"),
        Line::from("  H               toggle hidden files"),
        Line::from("  1 / 2 / 3       map depth"),
        Line::from("  s / S           sort / reverse"),
        Line::from("  /               filter"),
        Line::from("  Tab             cycle sidebar page"),
        Line::from(""),
        Line::from(Span::styled("Scan", Style::default().fg(theme.accent))),
        Line::from("  p               scan another path"),
        Line::from("  Ctrl+L          edit scan path"),
        Line::from("  Ctrl+R          rescan current root"),
        Line::from("  Esc             cancel scan / clear filter"),
        Line::from(""),
        Line::from(Span::styled("Removal", Style::default().fg(theme.accent))),
        Line::from("  Space           mark / unmark"),
        Line::from("  R               review marked"),
        Line::from("  U               clear marks"),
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
        "disktree-tui needs at least 60×18.\nCurrent: {}×{}.\nResize the terminal or press q to quit.",
        area.width, area.height
    );
    frame.render_widget(
        Paragraph::new(text)
            .style(Style::default().fg(theme.text).bg(theme.bg))
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn current_label(app: &App) -> String {
    app.current_node()
        .map(|node| node.name)
        .unwrap_or_else(|| "…".to_string())
}

fn kind_label(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Directory => "dir",
        NodeKind::File => "file",
        NodeKind::Symlink => "symlink",
        NodeKind::Other => "other",
    }
}

fn kind_marker(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Directory => "▸",
        NodeKind::File => "·",
        NodeKind::Symlink => "↳",
        NodeKind::Other => "?",
    }
}

fn disk_bar(used: u64, total: u64, width: usize, theme: &Theme) -> Line<'static> {
    let width = width.saturating_sub(2).max(4);
    let ratio = if total == 0 {
        0.0
    } else {
        (used as f64 / total as f64).clamp(0.0, 1.0)
    };
    let filled = (ratio * width as f64).round() as usize;
    let color = if ratio > 0.9 {
        theme.danger
    } else if ratio > 0.75 {
        theme.amber
    } else {
        theme.accent
    };
    Line::from(vec![
        Span::styled("█".repeat(filled), Style::default().fg(color)),
        Span::styled(
            "░".repeat(width.saturating_sub(filled)),
            Style::default().fg(theme.line),
        ),
    ])
}

fn format_time(seconds: i64) -> String {
    match chrono::DateTime::from_timestamp(seconds, 0) {
        Some(datetime) => datetime.format("%Y-%m-%d %H:%M").to_string(),
        None => "-".to_string(),
    }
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
        let w = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w + 1 > width {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}

fn pad_trunc(text: &str, width: usize) -> String {
    let truncated = truncate(text, width);
    pad(&truncated, width)
}

fn pad(text: &str, width: usize) -> String {
    let mut out = text.to_string();
    let used = text.width();
    if used < width {
        out.push_str(&" ".repeat(width - used));
    }
    out
}

fn right(text: &str, width: usize) -> String {
    let truncated = truncate(text, width);
    let used = truncated.width();
    if used < width {
        format!("{}{}", " ".repeat(width - used), truncated)
    } else {
        truncated
    }
}

fn visible_tail(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_string();
    }
    let mut out: Vec<char> = Vec::new();
    let mut used = 0;
    for ch in text.chars().rev() {
        let w = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w > width.saturating_sub(1) {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.reverse();
    format!("…{}", out.into_iter().collect::<String>())
}

fn blend(a: Color, b: Color, t: f32) -> Color {
    let (ar, ag, ab) = color_rgb(a);
    let (br, bg, bb) = color_rgb(b);
    let t = t.clamp(0.0, 1.0);
    Color::Rgb(
        (ar as f32 + (br as f32 - ar as f32) * t).round() as u8,
        (ag as f32 + (bg as f32 - ag as f32) * t).round() as u8,
        (ab as f32 + (bb as f32 - ab as f32) * t).round() as u8,
    )
}

fn color_rgb(color: Color) -> (u8, u8, u8) {
    match color {
        Color::Rgb(r, g, b) => (r, g, b),
        Color::Black => (0, 0, 0),
        Color::White => (255, 255, 255),
        Color::Gray => (128, 128, 128),
        Color::DarkGray => (64, 64, 64),
        Color::Red => (255, 0, 0),
        Color::Green => (0, 255, 0),
        Color::Yellow => (255, 255, 0),
        Color::Blue => (0, 0, 255),
        Color::Magenta => (255, 0, 255),
        Color::Cyan => (0, 255, 255),
        _ => (128, 128, 128),
    }
}

#[allow(dead_code)]
fn metric_text(metric: Metric, node: &Node) -> String {
    format_metric(metric, node)
}
