use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use std::time::Duration;
use unicode_width::UnicodeWidthChar;
use unicode_width::UnicodeWidthStr;

use crate::app::{App, HitAction, HitRegion};
use crate::model::{Category, Metric, Node, NodeKind, format_bytes, format_count, format_metric};
use crate::remove::RemovalMode;
use crate::state::ColorMode;
use crate::theme::Theme;
use crate::treemap;

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let theme = app.theme;
    // Rebuilt every frame: nothing may stay clickable after it stops being drawn.
    app.hit_regions.clear();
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

    if let Some(review) = &app.review {
        draw_review(frame, area, &theme, review, &mut app.hit_regions);
    }
    if let Some(trash) = &app.trash {
        draw_trash(frame, area, &theme, trash, &mut app.hit_regions);
    }
    if let Some(confirm) = &app.confirm {
        draw_confirm(frame, area, &theme, confirm, &mut app.hit_regions);
    }
    if let Some(removal) = &app.removal_progress
        && app.removal.is_some()
    {
        draw_removal(frame, area, &theme, removal);
    }
    if let Some(report) = &app.removal_result {
        draw_removal_report(frame, area, &theme, report, &mut app.hit_regions);
    }
    if app.show_help {
        draw_help(frame, area, &theme, app.help_scroll, &mut app.hit_regions);
    }
    if app.progress.is_some() {
        draw_progress(frame, area, app);
    }
    if app.context_menu.is_some() {
        draw_context_menu(frame, area, app);
    }
}

fn draw_body(frame: &mut Frame, area: Rect, app: &mut App) {
    app.last_body_width = area.width;
    let wide = area.width >= 104 && !app.state.sidebar_hidden;
    if wide {
        let sidebar = app.state.sidebar_width.clamp(30, 44);
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(40), Constraint::Length(sidebar)])
            .split(area);
        draw_main_panel(frame, cols[0], app);
        draw_sidebar(frame, cols[1], app);
    } else {
        draw_main_panel(frame, area, app);
        // Narrow terminals show the sidebar as an explicit overlay (t), so the map keeps the
        // full width by default.
        if app.state.sidebar_overlay {
            let width = (area.width.saturating_sub(4)).clamp(30, 60);
            let popup = Rect {
                x: area.right().saturating_sub(width + 1),
                y: area.y + 1,
                width,
                height: area.height.saturating_sub(2),
            };
            opaque(frame, popup, &app.theme);
            draw_sidebar(frame, popup, app);
        }
    }
}

fn draw_context_menu(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme;
    let Some(menu) = app.context_menu.as_ref() else {
        return;
    };
    let items = menu.items();
    let width = items
        .iter()
        .map(|(_, label)| label.width() + 4)
        .max()
        .unwrap_or(16)
        .max(18) as u16;
    let height = items.len() as u16 + 2;
    let x = menu.x.min(area.right().saturating_sub(width + 1));
    let y = menu.y.min(area.bottom().saturating_sub(height + 1));
    let popup = Rect {
        x,
        y,
        width,
        height,
    };
    opaque(frame, popup, &theme);
    app.hit_regions.push((popup, HitAction::Swallow));
    let title = truncate(
        &menu
            .path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| menu.path.display().to_string()),
        width.saturating_sub(4) as usize,
    );
    let block = dialog_block(&theme, theme.accent, title_line(&title, theme.text));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let buf = frame.buffer_mut();
    for (index, (_, label)) in items.iter().enumerate() {
        let row = Rect {
            x: inner.x,
            y: inner.y + index as u16,
            width: inner.width,
            height: 1,
        };
        if row.y >= inner.bottom() {
            break;
        }
        app.hit_regions.push((row, HitAction::ContextItem(index)));
        buf.set_stringn(
            row.x + 1,
            row.y,
            truncate(label, inner.width.saturating_sub(2) as usize),
            inner.width.saturating_sub(2) as usize,
            Style::default().fg(theme.text),
        );
    }
    let _ = items;
}

fn draw_main_panel(frame: &mut Frame, area: Rect, app: &mut App) {
    if app.state.view == "list" {
        draw_list(frame, area, app);
    } else {
        draw_map(frame, area, app);
    }
}

fn draw_topbar(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme;
    let root_name = app
        .root_path()
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| app.root_path().display().to_string());
    let root = app.root.as_ref();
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
            truncate(&root_name, area.width.saturating_sub(26) as usize),
            Style::default().fg(theme.text),
        ),
    ]);
    let block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(theme.line));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(Paragraph::new(title), inner);
    if inner.height < 2 {
        return;
    }
    // Header controls live on the right: metric tabs on the title row; the filter field on the
    // breadcrumb row, with the scanned totals tucked in just before it. All are clickable.
    draw_metric_tabs(
        frame,
        Rect {
            x: inner.x,
            y: inner.y,
            width: inner.width,
            height: 1,
        },
        app,
    );
    let filter_w = draw_filter_field(
        frame,
        Rect {
            x: inner.x,
            y: inner.y + 1,
            width: inner.width,
            height: 1,
        },
        app,
    );
    let meta_w = draw_header_meta(
        frame,
        Rect {
            x: inner.x,
            y: inner.y + 1,
            width: inner.width,
            height: 1,
        },
        filter_w,
        total_size,
        total_files,
        app,
    );
    draw_breadcrumbs(frame, inner, app, filter_w + meta_w + 3);
}

/// Scanned totals, depth, and the hidden-entry warning, right-aligned before the filter field.
fn draw_header_meta(
    frame: &mut Frame,
    row: Rect,
    filter_w: u16,
    total_size: u64,
    total_files: u64,
    app: &App,
) -> u16 {
    let theme = app.theme;
    if row.width < 90 {
        return 0;
    }
    let meta = format!(
        " {} · {} files · depth {} ",
        format_bytes(total_size),
        format_count(total_files),
        app.state.depth
    );
    let available = row.width.saturating_sub(filter_w).saturating_sub(18) as usize;
    if available < 12 {
        return 0;
    }
    let meta_text = truncate(&meta, available.min(meta.width()));
    let meta_w = meta_text.width();
    // Only carry the warning when it fits next to the totals.
    let warn = "· hidden off ";
    let warn_text = if app.state.hidden || available < meta_w + warn.width() + 1 {
        String::new()
    } else {
        warn.to_string()
    };
    let warn_w = warn_text.width();
    let width = (meta_w + warn_w) as u16;
    let x = row
        .right()
        .saturating_sub(filter_w)
        .saturating_sub(width)
        .saturating_sub(2);
    let buf = frame.buffer_mut();
    buf.set_stringn(
        x,
        row.y,
        &meta_text,
        meta_w,
        Style::default().fg(theme.muted),
    );
    if !warn_text.is_empty() {
        buf.set_stringn(
            x + meta_w as u16,
            row.y,
            &warn_text,
            warn_w,
            Style::default().fg(theme.amber),
        );
    }
    width
}

/// Right-aligned metric tabs. The active metric is a filled chip; the rest are clickable.
fn draw_metric_tabs(frame: &mut Frame, row: Rect, app: &mut App) -> u16 {
    let theme = app.theme;
    let labels = ["Disk", "Apparent", "Files"];
    let mut chips: Vec<(u8, String, u16)> = Vec::new();
    let mut total = 0u16;
    for (index, _metric) in crate::model::Metric::ALL.iter().enumerate() {
        let width = labels[index].width() as u16 + 2;
        chips.push((index as u8, format!(" {} ", labels[index]), width));
        total += width;
    }
    if total + 1 > row.width {
        return 0;
    }
    let mut x = row.right().saturating_sub(total + 1);
    let buf = frame.buffer_mut();
    for (index, text, width) in &chips {
        let active = crate::model::Metric::ALL[*index as usize] == app.state.metric;
        let style = if active {
            Style::default()
                .fg(theme.bg)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.muted).bg(theme.panel)
        };
        buf.set_stringn(x, row.y, text, *width as usize, style);
        app.hit_regions.push((
            Rect {
                x,
                y: row.y,
                width: *width,
                height: 1,
            },
            HitAction::MetricTab(*index),
        ));
        x += *width;
    }
    total
}

/// Right-aligned filter field: a placeholder when idle, the typed query with a block cursor while
/// editing, and the applied query with a clear button otherwise.
fn draw_filter_field(frame: &mut Frame, row: Rect, app: &mut App) -> u16 {
    let theme = app.theme;
    let focused = app.filter_input.is_some();
    let applied = app.filter.is_some();
    let text = app
        .filter_input
        .as_ref()
        .map(|input| input.text.clone())
        .or_else(|| app.filter.clone())
        .unwrap_or_default();
    let placeholder = " / filter…";

    let max_width = (row.width / 2).clamp(14, 40);
    let tail_marker = if focused {
        1
    } else if applied {
        3
    } else {
        0
    };
    let desired = if focused || applied {
        3 + text.width() as u16 + tail_marker
    } else {
        2 + placeholder.width() as u16
    };
    let width = desired.min(max_width).max(18).min(row.width);
    let rect = Rect {
        x: row.right().saturating_sub(width + 1),
        y: row.y,
        width,
        height: 1,
    };
    let buf = frame.buffer_mut();
    buf.set_style(rect, Style::default().bg(theme.panel_alt));
    let base = Style::default().fg(theme.text).bg(theme.panel_alt);
    let accent = Style::default().fg(theme.accent).bg(theme.panel_alt);
    let muted = Style::default().fg(theme.muted).bg(theme.panel_alt);
    app.hit_regions.push((rect, HitAction::FilterOpen));
    if !focused && !applied {
        buf.set_stringn(
            rect.x + 1,
            rect.y,
            placeholder,
            width.saturating_sub(1) as usize,
            muted,
        );
        return width;
    }

    let text_area = width.saturating_sub(3 + tail_marker) as usize;
    let (shown, skipped) = tail_fit(&text, text_area);
    let mut x = rect.x + 1;
    buf.set_stringn(x, rect.y, "/", 1, accent);
    x += 1;
    buf.set_stringn(x, rect.y, &shown, shown.width(), base);
    x += shown.width() as u16;
    if focused {
        let cursor = app
            .filter_input
            .as_ref()
            .map(|input| input.cursor)
            .unwrap_or(0);
        let column = cursor.saturating_sub(skipped).min(shown.chars().count());
        let cursor_x = (rect.x + 2 + column as u16).min(rect.right().saturating_sub(1));
        buf[(cursor_x, rect.y)]
            .set_char(' ')
            .set_style(Style::default().fg(theme.bg).bg(theme.accent));
    } else if applied {
        buf.set_stringn(x, rect.y, " ✕ ", 3, accent);
        // Registered last: the clear button sits on top of the field's own region.
        app.hit_regions.push((
            Rect {
                x,
                y: rect.y,
                width: 3,
                height: 1,
            },
            HitAction::FilterClear,
        ));
    }
    width
}

/// Keep the end of `text` that fits in `width` cells. Returns the visible text and how many chars
/// were dropped from the front (so the cursor can be mapped into the visible slice).
fn tail_fit(text: &str, width: usize) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let mut used = 0usize;
    let mut start = chars.len();
    for index in (0..chars.len()).rev() {
        let w = UnicodeWidthChar::width(chars[index]).unwrap_or(0);
        if used + w > width {
            break;
        }
        used += w;
        start = index;
    }
    (chars[start..].iter().collect(), start)
}

/// Render the breadcrumb row and record clickable segments.
fn draw_breadcrumbs(frame: &mut Frame, inner: Rect, app: &mut App, reserved: u16) {
    let theme = app.theme;
    if inner.height < 2 {
        return;
    }
    let y = inner.y + 1;
    let chain = app.ancestors();
    if chain.is_empty() {
        return;
    }
    let end = inner.right().saturating_sub(reserved);
    let available = end.saturating_sub(inner.x).saturating_sub(2) as usize;
    // Decide which segments fit; keep the root and the last two, collapse the middle.
    let labels: Vec<String> = if chain
        .iter()
        .map(|(label, _)| label.width() + 3)
        .sum::<usize>()
        <= available
    {
        chain.iter().map(|(label, _)| label.clone()).collect()
    } else if chain.len() <= 3 {
        chain.iter().map(|(label, _)| label.clone()).collect()
    } else {
        let mut labels = vec![chain[0].0.clone(), "…".to_string()];
        labels.extend(
            chain
                .iter()
                .skip(chain.len() - 2)
                .map(|(label, _)| label.clone()),
        );
        labels
    };
    // Map display labels back to ids where possible; the collapsed "…" maps to no id.
    let collapsed = labels.len() < chain.len();
    let mut x = inner.x + 2;
    let buf = frame.buffer_mut();
    for (position, label) in labels.iter().enumerate() {
        if x >= end {
            break;
        }
        let is_last = position + 1 == labels.len();
        let width = (label.width() + if is_last { 0 } else { 3 }) as u16;
        let truncated = truncate(
            label,
            width.saturating_sub(if is_last { 0 } else { 3 }) as usize,
        );
        let shown_width = truncated.width() as u16;
        let target_id = if collapsed {
            if position == 0 {
                chain.first().map(|(_, id)| *id)
            } else if position >= 2 {
                chain
                    .get(chain.len() - (labels.len() - position))
                    .map(|(_, id)| *id)
            } else {
                None
            }
        } else {
            chain.get(position).map(|(_, id)| *id)
        };
        let style = if is_last {
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.muted)
        };
        buf.set_stringn(x, y, &truncated, truncated.width(), style);
        if let Some(id) = target_id {
            app.hit_regions.push((
                Rect {
                    x,
                    y,
                    width: shown_width.min(end.saturating_sub(x)),
                    height: 1,
                },
                HitAction::Breadcrumb(id),
            ));
        }
        x += shown_width;
        if !is_last {
            let sep = " › ";
            if x + 3 <= end {
                buf.set_stringn(x, y, sep, 3, Style::default().fg(theme.accent_dim));
            }
            x += 3;
        }
    }

    // Separator space before the buttons.
    if x < end {
        buf.set_stringn(x, y, " ", 1, Style::default().fg(theme.accent_dim));
        x += 1;
    }

    // Copy button: shows tick briefly after click, then restores icon.
    let copy_show_tick = app
        .copy_icon_reset_at
        .map(|shown_at| shown_at.elapsed() < Duration::from_secs(2))
        .unwrap_or(false);
    let copy_label = if copy_show_tick { " ✓ " } else { " ⧉ " };
    let copy_width = copy_label.width() as u16;
    if x + copy_width <= end {
        let copy_style = Style::default()
            .fg(theme.accent)
            .bg(theme.panel)
            .add_modifier(Modifier::BOLD);
        buf.set_stringn(x, y, copy_label, copy_width as usize, copy_style);
        app.hit_regions.push((
            Rect {
                x,
                y,
                width: copy_width,
                height: 1,
            },
            HitAction::CopyPath,
        ));
        x += copy_width + 1;
    }

    // Go-parent button after the copy button.
    if x + 2 < end {
        let parent_label = " ↑ ";
        let parent_width = parent_label.width() as u16;
        if x + parent_width <= end {
            buf.set_stringn(
                x,
                y,
                parent_label,
                parent_width as usize,
                Style::default()
                    .fg(theme.accent)
                    .bg(theme.panel)
                    .add_modifier(Modifier::BOLD),
            );
            app.hit_regions.push((
                Rect {
                    x,
                    y,
                    width: parent_width,
                    height: 1,
                },
                HitAction::GoParent,
            ));
        }
    }
}

fn draw_map(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme;
    let show_legend = app.state.depth > 0 && area.height >= 12;
    let detail = format!(
        "{}{}",
        current_label(app),
        app.filter
            .as_ref()
            .map(|filter| format!(" · /{filter}/"))
            .unwrap_or_default()
    );
    let block = panel_block(&theme, panel_title(&theme, "MAP", &detail));
    let block_inner = block.inner(area);
    frame.render_widget(block, area);
    // The map is a canvas: cards, gutters, and the legend sit on this surface instead of the raw
    // terminal background.
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.panel)),
        block_inner,
    );
    app.map_rect = area;

    // The legend lives on its own row at the bottom of the panel so it never fights the tiles.
    let (inner, legend_rect) = if show_legend {
        (
            Rect {
                x: block_inner.x,
                y: block_inner.y,
                width: block_inner.width,
                height: block_inner.height.saturating_sub(1),
            },
            Some(Rect {
                x: block_inner.x,
                y: block_inner.bottom().saturating_sub(1),
                width: block_inner.width,
                height: 1,
            }),
        )
    } else {
        (block_inner, None)
    };
    app.last_map_rect = inner;
    app.tile_hits.clear();
    if inner.width < 4 || inner.height < 2 {
        return;
    }
    if app.map_nodes.is_empty() {
        let text = match &app.filter {
            Some(filter) => format!("No matches for /{filter}/."),
            None => "This folder is empty.".to_string(),
        };
        frame.render_widget(
            Paragraph::new(Span::styled(text, Style::default().fg(theme.muted))),
            inner,
        );
        return;
    }

    let tiles = app.map_projection(inner).tiles.clone();
    for tile in &tiles {
        let clip = clip_rect(tile.rect, inner);
        if clip.width > 0 && clip.height > 0 {
            app.hit_regions.push((clip, HitAction::MapTile(tile.id)));
        }
    }
    if !tiles.is_empty() {
        let has_children = |tile: &treemap::Tile| {
            tiles.iter().any(|other| {
                other.depth > tile.depth
                    && other.rect.x >= tile.rect.x
                    && other.rect.x < tile.rect.right()
                    && other.rect.y >= tile.rect.y
                    && other.rect.y < tile.rect.bottom()
            })
        };

        // Every cell is owned by the last (deepest) tile that covers it, so children paint over
        // the container that holds them. One flat `w * h` map, `NO_OWNER` where nothing is drawn.
        const NO_OWNER: usize = usize::MAX;
        let cols = inner.width as usize;
        let mut owners = vec![NO_OWNER; cols * inner.height as usize];
        let cell_index = |x: u16, y: u16| {
            ((y - inner.y) as usize)
                .checked_mul(cols)
                .map(|row| row + (x - inner.x) as usize)
        };
        for (index, tile) in tiles.iter().enumerate() {
            let clip = clip_rect(tile.rect, inner);
            for y in clip.y..clip.bottom() {
                for x in clip.x..clip.right() {
                    if let Some(cell) = cell_index(x, y).and_then(|cell| owners.get_mut(cell)) {
                        *cell = index;
                    }
                }
            }
        }
        let owner_at = |owners: &[usize], x: u16, y: u16| {
            cell_index(x, y)
                .and_then(|cell| owners.get(cell))
                .copied()
                .filter(|owner| *owner != NO_OWNER)
        };

        // Side-by-side neighbours keep one cell of breathing room; stacked cards are already
        // separated by their own trim row, which floats on the surface behind them.
        let sibling_right = |tile: &treemap::Tile| {
            tiles.iter().any(|other| {
                other.depth == tile.depth
                    && other.rect.x == tile.rect.right()
                    && other.rect.y < tile.rect.bottom()
                    && other.rect.bottom() > tile.rect.y
            })
        };
        let cards: Vec<Rect> = tiles
            .iter()
            .map(|tile| {
                let mut card = clip_rect(tile.rect, inner);
                if card.width > 3 && sibling_right(tile) {
                    card.width -= 1;
                }
                card
            })
            .collect();

        // Card fills. Containers recede so the cards they hold read as the foreground.
        let fills: Vec<Color> = tiles
            .iter()
            .map(|tile| {
                let Some(node) = app.map_nodes.get(tile.index) else {
                    return theme.bg;
                };
                let base = tile_color(&theme, app, node);
                if has_children(tile) {
                    blend(base, theme.bg, 0.45)
                } else {
                    base
                }
            })
            .collect();
        // A card's trim line is drawn on the surface behind it: the parent container's fill, or
        // the map background for top-level tiles. That is what makes a stack of cards read as
        // separate objects rather than one panel split by lines.
        let surface = |node: &crate::treemap::TileNode| -> Option<Color> {
            let parent = node.parent.filter(|parent| *parent != app.current)?;
            let index = tiles.iter().position(|tile| tile.id == parent)?;
            Some(fills[index])
        };

        // Fills and top trim first. The trim is a thin, brighter line under the card's top edge,
        // the way a flat button catches the light.
        let trim_glyph = if app.options.ascii { '_' } else { '▁' };
        let buf = frame.buffer_mut();
        for (index, tile) in tiles.iter().enumerate() {
            let Some(node) = app.map_nodes.get(tile.index) else {
                continue;
            };
            let card = cards[index];
            if card.width == 0 || card.height == 0 {
                continue;
            }
            let bg = fills[index];
            let trim = if app.selection == tile.id && tile.id >= 0 {
                theme.accent
            } else if node.id >= 0 && app.marks.contains_node(node.id) {
                theme.amber
            } else {
                trim_on(bg)
            };
            let behind = surface(node).unwrap_or(theme.panel);
            let clip = clip_rect(tile.rect, inner);
            for y in clip.y..clip.bottom() {
                for x in clip.x..clip.right() {
                    if owner_at(&owners, x, y) != Some(index) {
                        continue;
                    }
                    // The whole tile sits on `behind`; the card is painted over it. Without this
                    // the gutter column (and the trim row) would show the terminal background
                    // instead of the container the tile lives in.
                    if x < card.x || x >= card.right() || y < card.y || y >= card.bottom() {
                        buf[(x, y)].set_style(Style::default().bg(behind));
                        continue;
                    }
                    let cell = &mut buf[(x, y)];
                    if y == card.y {
                        cell.set_char(trim_glyph)
                            .set_style(Style::default().fg(trim).bg(behind));
                    } else {
                        cell.set_style(Style::default().fg(Theme::text_on(bg)).bg(bg));
                    }
                }
            }
        }

        // Labels last, parents first so children can draw over their container's header.
        let mut ordered: Vec<(usize, &treemap::Tile)> = tiles.iter().enumerate().collect();
        ordered.sort_by_key(|(_, tile)| tile.depth);
        for (index, tile) in ordered {
            let Some(node) = app.map_nodes.get(tile.index) else {
                continue;
            };
            let card = cards[index];
            // Row 0 carries the trim, so the name starts on the row below it.
            let label_y = card.y + 1;
            if card.width < 3 || label_y >= card.bottom() {
                continue;
            }
            if owner_at(&owners, card.x, label_y) != Some(index) {
                continue;
            }
            let bg = fills[index];
            let fg = Theme::text_on(bg);
            let dim = blend(fg, bg, 0.38);
            let marked = node.id >= 0 && app.marks.contains_node(node.id);
            let name = if node.aggregate {
                format!("▒ {} more", node.name)
            } else if marked {
                format!("✓ {}", node.name)
            } else {
                node.name.clone()
            };
            let value = if app.state.metric == Metric::Files {
                format!("{} files", format_count(node.files))
            } else {
                format_bytes(node.metric_value(app.state.metric))
            };
            let width = card.width as usize;
            // One cell of padding keeps text off the card edge wherever there is room for it.
            let pad = usize::from(width >= 8);
            let text_w = width.saturating_sub(pad * 2);
            let value_w = value.width();
            // The metric rides the name row when it does not crowd the name out.
            let show_value = !node.aggregate && text_w >= value_w + 5;
            let name_w = if show_value {
                text_w - value_w - 1
            } else {
                text_w
            };
            let name_style = Style::default().fg(fg).bg(bg).add_modifier(Modifier::BOLD);
            buf.set_stringn(
                card.x + pad as u16,
                label_y,
                truncate(&name, name_w),
                name_w,
                name_style,
            );
            if show_value {
                buf.set_stringn(
                    card.x + (pad + text_w - value_w) as u16,
                    label_y,
                    &value,
                    value_w,
                    Style::default().fg(fg).bg(bg),
                );
            }
            // Containers only reserve their header; children fill the body.
            if has_children(tile) {
                continue;
            }
            let body_y = label_y + 1;
            if card.height < 3 || body_y >= card.bottom() || text_w < 10 {
                continue;
            }
            if owner_at(&owners, card.x, body_y) != Some(index) {
                continue;
            }
            let extra = if node.aggregate {
                "not markable".to_string()
            } else if marked {
                format!(
                    "MARKED · {} · {} files",
                    node.category.label(),
                    format_count(node.files)
                )
            } else {
                format!(
                    "{} · {} files",
                    node.category.label(),
                    format_count(node.files)
                )
            };
            buf.set_stringn(
                card.x + pad as u16,
                body_y,
                truncate(&extra, text_w),
                text_w,
                Style::default().fg(dim).bg(bg),
            );
        }
    }

    if let Some(legend_rect) = legend_rect {
        let buf = frame.buffer_mut();
        let mut x = legend_rect.x;
        if app.state.color_mode == ColorMode::Kind {
            for category in Category::ALL {
                let text = format!(" {} ", category.label());
                if x + text.width() as u16 > legend_rect.right() {
                    break;
                }
                buf.set_stringn(
                    x,
                    legend_rect.y,
                    &text,
                    text.width(),
                    Style::default()
                        .fg(Theme::text_on(Theme::category_color(category)))
                        .bg(Theme::category_color(category)),
                );
                x += text.width() as u16 + 1;
            }
            return;
        }
        for (bytes, label) in [
            (1024u64 * 1024, "1M"),
            (10 * 1024 * 1024, "10M"),
            (100 * 1024 * 1024, "100M"),
            (1024 * 1024 * 1024, "1G"),
            (4 * 1024 * 1024 * 1024, "4G"),
            (10 * 1024 * 1024 * 1024, "10G+"),
        ] {
            let text = format!(" {label} ");
            if x + text.width() as u16 > legend_rect.right() {
                break;
            }
            buf.set_stringn(
                x,
                legend_rect.y,
                &text,
                text.width(),
                Style::default()
                    .fg(Theme::text_on(Theme::size_color(bytes)))
                    .bg(Theme::size_color(bytes)),
            );
            x += text.width() as u16 + 1;
        }
    }
}

/// A tile's solid color: flat fill, no per-cell decoration.
fn tile_color(theme: &Theme, app: &App, node: &crate::treemap::TileNode) -> Color {
    if node.aggregate {
        return theme.panel_alt;
    }
    let base = Theme::tile_color(app.state.color_mode, node, app.state.metric);
    if app.selection == node.id && node.id >= 0 {
        blend(base, theme.accent, 0.34)
    } else {
        base
    }
}

/// The thin highlight along a card's top edge: the fill lifted toward white.
fn trim_on(bg: Color) -> Color {
    blend(bg, Color::Rgb(255, 255, 255), 0.28)
}

fn clip_rect(rect: Rect, area: Rect) -> Rect {
    let x0 = rect.x.max(area.x);
    let y0 = rect.y.max(area.y);
    let x1 = rect.right().min(area.right());
    let y1 = rect.bottom().min(area.bottom());
    Rect {
        x: x0,
        y: y0,
        width: x1.saturating_sub(x0),
        height: y1.saturating_sub(y0),
    }
}

fn draw_list(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme;
    let detail = format!(
        "{}{}",
        current_label(app),
        app.filter
            .as_ref()
            .map(|filter| format!(" · /{filter}/"))
            .unwrap_or_default()
    );
    let block = panel_block(&theme, panel_title(&theme, "LIST", &detail));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.list_rect = inner;
    if inner.width < 8 || inner.height < 1 {
        return;
    }

    let files_w = 11u16.min(inner.width / 5).max(1);
    let size_w = 10u16.min(inner.width / 5).max(1);
    let pct_w = 5u16;
    // Share bars only appear when there is room for a readable one.
    let bar_w = if inner.width >= 72 {
        inner
            .width
            .saturating_sub(2 + 12 + size_w + 1 + pct_w + 1 + files_w + 10)
            .min(18)
    } else {
        0
    };
    let bar_w = if bar_w >= 6 { bar_w } else { 0 };
    let bar_gap = if bar_w > 0 { bar_w + 1 } else { 0 };
    let fixed = 2 + size_w + 1 + bar_gap + pct_w + 1 + files_w;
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
    if bar_w > 0 {
        buf.set_stringn(
            x + 1,
            inner.y,
            pad("", bar_w as usize),
            bar_w as usize,
            header_style,
        );
        x += bar_w + 1;
    } else {
        buf.set_stringn(x, inner.y, " ", 1, header_style);
        x += 1;
    }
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
        if y >= inner.bottom() {
            break;
        }
        app.hit_regions.push((
            Rect {
                x: inner.x,
                y,
                width: inner.width,
                height: 1,
            },
            HitAction::ListRow(app.items_offset + i),
        ));
        let selected = node.id == app.selection;
        let node_path = app.node_path(node.id);
        let marked = app.marks.contains_path(&node_path);
        let row_bg = if selected {
            theme.selection_bg
        } else if marked {
            blend(theme.bg, theme.amber, 0.16)
        } else {
            theme.bg
        };
        let row_style = if selected {
            Style::default()
                .bg(row_bg)
                .fg(theme.text)
                .add_modifier(Modifier::BOLD)
        } else if marked {
            Style::default().bg(row_bg).fg(theme.amber)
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
        let marker = if marked {
            "✓ "
        } else {
            match node.kind {
                NodeKind::Directory => "▸ ",
                NodeKind::File => "· ",
                NodeKind::Symlink => "↳ ",
                NodeKind::Other => "? ",
            }
        };
        let mut x = inner.x;
        buf.set_stringn(
            x,
            y,
            marker,
            2,
            Style::default()
                .fg(if marked {
                    theme.amber
                } else {
                    Theme::category_color(node.category)
                })
                .bg(row_bg),
        );
        x += 2;
        let name_style = if node.kind.is_dir() {
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.muted)
        };
        let name_style = if selected || marked {
            name_style.bg(row_bg)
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
            Style::default()
                .fg(if marked {
                    theme.amber
                } else if selected {
                    theme.accent
                } else {
                    theme.text
                })
                .bg(row_bg),
        );
        x += size_w;
        if bar_w > 0 {
            buf.set_stringn(x, y, " ", 1, row_style);
            x += 1;
            let fraction = if root_size == 0 {
                0.0
            } else {
                (node.size as f64 / root_size as f64).clamp(0.0, 1.0)
            };
            let filled = (fraction * bar_w as f64).round() as u16;
            let bar: String =
                "█".repeat(filled as usize) + &"░".repeat(bar_w.saturating_sub(filled) as usize);
            buf.set_stringn(
                x,
                y,
                &bar,
                bar_w as usize,
                Style::default()
                    .fg(if marked {
                        theme.amber
                    } else {
                        Theme::size_color(node.size)
                    })
                    .bg(row_bg),
            );
            x += bar_w + 1;
        } else {
            x += 1;
        }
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
            Style::default().fg(theme.muted).bg(row_bg),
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

const SIDEBAR_PAGES: [&str; 3] = ["Contents", "Details", "Disk"];

/// The sidebar tabs are the container's label: they sit in the top border, active one in accent.
fn sidebar_title(theme: &Theme, page: u8, max_width: u16) -> Line<'static> {
    let style = |active: bool| {
        if active {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.muted)
        }
    };
    let mut spans = vec![Span::raw(" ")];
    let mut used = 1u16;
    for (index, label) in SIDEBAR_PAGES.iter().enumerate() {
        let separator = if index > 0 { 3 } else { 0 };
        let width = label.width() as u16;
        if used + separator + width + 1 > max_width {
            break;
        }
        if separator > 0 {
            spans.push(Span::styled(" · ", Style::default().fg(theme.muted)));
            used += separator;
        }
        spans.push(Span::styled(*label, style(index as u8 == page)));
        used += width;
    }
    spans.push(Span::raw(" "));
    Line::from(spans)
}

fn draw_sidebar(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme;
    let page = app.sidebar_page % 3;
    let block = panel_block(
        &theme,
        sidebar_title(&theme, page, area.width.saturating_sub(2)),
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);

    // The tabs live in the border, so their click regions are computed from the same geometry the
    // title renderer uses (one cell in from the rounded corner, two cells between tabs).
    let mut x = area.x + 2;
    for (index, label) in SIDEBAR_PAGES.iter().enumerate() {
        if index > 0 {
            x += 3;
        }
        let width = label.width() as u16;
        if x + width > area.right().saturating_sub(1) {
            break;
        }
        app.hit_regions.push((
            Rect {
                x,
                y: area.y,
                width,
                height: 1,
            },
            HitAction::SidebarTab(index as u8),
        ));
        x += width;
    }

    if inner.width < 4 || inner.height < 2 {
        return;
    }

    let body = Rect {
        x: inner.x,
        y: inner.y,
        width: inner.width,
        height: inner.height,
    };
    let width = body.width.max(1) as usize;
    let lines = match page {
        0 => contents_lines(app, width),
        1 => details_lines(app, width),
        _ => disk_lines(app, width),
    };
    // Contents rows map to list rows: two header lines, then one row per item.
    if page == 0 {
        let row_y = body.y + 2;
        for index in 0..app.items.len().min(16) {
            let y = row_y + index as u16;
            if y >= body.bottom() {
                break;
            }
            app.hit_regions.push((
                Rect {
                    x: body.x,
                    y,
                    width: body.width,
                    height: 1,
                },
                HitAction::SidebarRow(app.items_offset + index),
            ));
        }
    }
    let text_area = Rect {
        x: body.x + 1,
        y: body.y,
        width: body.width.saturating_sub(2),
        height: body.height,
    };
    frame.render_widget(Paragraph::new(lines), text_area);
}

fn contents_lines(app: &App, width: usize) -> Vec<Line<'static>> {
    let theme = app.theme;
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        format!(
            "{} · {} {}",
            current_label(app),
            format_count(app.total_items),
            if app.total_items == 1 {
                "item"
            } else {
                "items"
            }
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

fn draw_status(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme;
    if let Some(input) = &app.path_input {
        let text = input.text.clone();
        draw_input_line(frame, area, app, "PATH", &text, input.cursor);
        return;
    }

    let mode = if app.filter_input.is_some() {
        "FILTER"
    } else if app.removal.is_some() {
        "REMOVING"
    } else if app.review.is_some() {
        "REVIEW"
    } else if app.scan.is_some() {
        "SCANNING"
    } else if app.show_help {
        "HELP"
    } else {
        "READY"
    };
    let narrow = area.width < 90;
    let status_buttons: Vec<(&str, HitAction)> = match mode {
        "FILTER" => {
            vec![
                (" Enter apply ", HitAction::StatusEnter),
                (" Esc clear ", HitAction::FilterClear),
            ]
        }
        "REVIEW" => {
            if narrow {
                vec![
                    (" Enter confirm ", HitAction::StatusEnter),
                    (" D permanent ", HitAction::ReviewPermanent),
                    (" Esc back ", HitAction::ReviewBack),
                ]
            } else {
                vec![
                    (" Enter confirm ", HitAction::StatusEnter),
                    (" D permanent ", HitAction::ReviewPermanent),
                    (" x exclude ", HitAction::ReviewExclude),
                    (" Esc back ", HitAction::ReviewBack),
                ]
            }
        }
        "SCANNING" => vec![(" Esc cancel scan ", HitAction::StatusCancelScan)],
        _ if narrow => {
            vec![
                (" Enter open ", HitAction::StatusEnter),
                (" Space mark ", HitAction::StatusSpace),
                (" R review ", HitAction::StatusR),
                (" T Trash ", HitAction::StatusTrash),
                (" / Filter ", HitAction::StatusFilter),
                (" ? Help ", HitAction::StatusHelp),
                (" Q Quit ", HitAction::StatusQuit),
            ]
        }
        _ => {
            vec![
                (" Enter open ", HitAction::StatusEnter),
                (" Space mark ", HitAction::StatusSpace),
                (" R review ", HitAction::StatusR),
                (" T Trash ", HitAction::StatusTrash),
                (" / Filter ", HitAction::StatusFilter),
                (" ? Help ", HitAction::StatusHelp),
                (" Q Quit ", HitAction::StatusQuit),
            ]
        }
    };
    let mut left = format!(" {mode}");
    if !app.marks.is_empty() {
        left.push_str(&format!(
            " · {} marked · {}",
            app.marks.len(),
            format_bytes(app.marks.total_size())
        ));
    }
    if app.scan_errors > 0 {
        left.push_str(&format!(" · {} unreadable", app.scan_errors));
    }
    if app.map_zoom() > 1.0 && app.state.view == "map" {
        left.push_str(&format!(" · {}%", (app.map_zoom() * 100.0).round()));
    }
    let message = if app.message.is_empty() {
        app.error_log.last().cloned().unwrap_or_default()
    } else {
        app.message.clone()
    };

    // Render left text (mode + marks + message).
    let left_style = Style::default()
        .fg(if app.marks.is_empty() {
            theme.muted
        } else {
            theme.amber
        })
        .bg(theme.panel);
    let left_text = if message.is_empty() {
        left
    } else {
        let available_msg = area.width.saturating_sub(left.width() as u16 + 4);
        format!("{}  {}", left, truncate(&message, available_msg as usize))
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate(&left_text, area.width.saturating_sub(1) as usize),
            left_style,
        ))),
        area,
    );

    // Render clickable hint chips on the right side.
    let mut x = area.right().saturating_sub(1);
    let buf = frame.buffer_mut();
    for (label, action) in status_buttons.iter().rev() {
        let width = label.width() as u16;
        if x < width {
            break;
        }
        let chip_x = x.saturating_sub(width - 1);
        let hovered = app.status_hover == Some(*action);
        let mut style = Style::default()
            .fg(theme.text)
            .bg(theme.panel_alt)
            .add_modifier(Modifier::BOLD);
        if hovered {
            style = style.add_modifier(Modifier::UNDERLINED);
        }
        buf.set_stringn(chip_x, area.y, label, width as usize, style);
        app.hit_regions.push((
            Rect {
                x: chip_x,
                y: area.y,
                width,
                height: 1,
            },
            *action,
        ));
        x = x.saturating_sub(width + 1);
    }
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

fn draw_review(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    review: &crate::app::ReviewState,
    hits: &mut Vec<HitRegion>,
) {
    let width = area.width.saturating_sub(4).clamp(40, 96);
    let height = area.height.saturating_sub(4).clamp(12, 28);
    let popup = centered(area, width, height);
    opaque(frame, popup, theme);
    hits.push((popup, HitAction::Swallow));
    let title = if review.mode == RemovalMode::Permanent {
        "Permanently delete"
    } else {
        "Review removal"
    };
    let border = if review.mode == RemovalMode::Permanent {
        theme.danger
    } else {
        theme.accent
    };
    let block = dialog_block(theme, border, title_line(title, border));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    if inner.height < 4 {
        return;
    }
    let mut lines: Vec<Line<'static>> = Vec::new();
    let headline = match review.mode {
        RemovalMode::Trash => format!(
            "Move {} item(s) ({} on disk) to Trash?",
            review.items.len(),
            format_bytes(review.total_size())
        ),
        RemovalMode::Permanent => format!(
            "Permanently delete {} item(s) ({} on disk)?",
            review.items.len(),
            format_bytes(review.total_size())
        ),
    };
    lines.push(Line::from(Span::styled(
        headline,
        Style::default()
            .fg(if review.mode == RemovalMode::Permanent {
                theme.danger
            } else {
                theme.text
            })
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        format!("{} files", format_count(review.total_files())),
        Style::default().fg(theme.muted),
    )));
    lines.push(Line::from(""));

    // Items occupy the middle; reservations: headline(3) + note(2) + actions(2).
    let list_height = inner.height.saturating_sub(8) as usize;
    let visible = list_height.max(1);
    let scroll = review
        .focus
        .saturating_sub(visible.saturating_sub(1))
        .max(review.scroll.min(review.items.len().saturating_sub(1)));
    for (offset, mark) in review.items.iter().enumerate().skip(scroll).take(visible) {
        // Rows are clickable from the top of the scrollable area; the vector grows as lines are
        // pushed, so derive the row from the current line count.
        let row_y = inner.y + lines.len() as u16;
        if row_y < inner.bottom() {
            hits.push((
                Rect {
                    x: inner.x,
                    y: row_y,
                    width: inner.width,
                    height: 1,
                },
                HitAction::ReviewRow(offset),
            ));
        }
        let focused = offset == review.focus;
        let style = if focused {
            Style::default()
                .fg(theme.text)
                .bg(theme.selection_bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        let size = format_bytes(mark.size);
        let size_col = 10;
        let path_width = (inner.width as usize).saturating_sub(size_col + 4);
        lines.push(Line::from(vec![
            Span::styled(
                if focused { "▶ " } else { "  " }.to_string(),
                Style::default().fg(theme.accent),
            ),
            Span::styled(
                pad_trunc(&mark.path.display().to_string(), path_width),
                style,
            ),
            Span::styled(
                format!(" {:>width$}", size, width = size_col),
                Style::default().fg(theme.amber).bg(if focused {
                    theme.selection_bg
                } else {
                    theme.bg
                }),
            ),
        ]));
    }
    if review.items.is_empty() {
        lines.push(Line::from(Span::styled(
            "Nothing to remove.",
            Style::default().fg(theme.muted),
        )));
    }
    while lines.len() < inner.height as usize - 3 {
        lines.push(Line::from(""));
    }
    let note = match review.mode {
        RemovalMode::Trash => crate::remove::trash_note(),
        RemovalMode::Permanent => "This cannot be undone.",
    };
    lines.push(Line::from(Span::styled(
        note,
        Style::default().fg(if review.mode == RemovalMode::Permanent {
            theme.danger
        } else {
            theme.muted
        }),
    )));
    if review.confirm_input.is_some() {
        lines.push(Line::from(Span::styled(
            "Press Enter to confirm, or Esc to cancel.",
            Style::default()
                .fg(theme.danger)
                .add_modifier(Modifier::BOLD),
        )));
    } else if let Some(error) = &review.error {
        lines.push(Line::from(Span::styled(
            truncate(error, inner.width as usize),
            Style::default().fg(theme.danger),
        )));
    } else {
        lines.push(Line::from(""));
    }

    let actions_y = inner.bottom().saturating_sub(1);
    frame.render_widget(Paragraph::new(lines), inner);

    if review.error.is_none() && inner.height >= 4 {
        let confirming = review.confirm_input.is_some();
        let chips: Vec<(&str, HitAction)> = if confirming {
            vec![
                (" Enter delete ", HitAction::ReviewDeleteConfirm),
                (" Esc cancel ", HitAction::ReviewDeleteCancel),
            ]
        } else {
            match review.mode {
                RemovalMode::Trash => vec![
                    (" x exclude ", HitAction::ReviewExclude),
                    (" Enter Move to Trash ", HitAction::ReviewTrash),
                    (" D Permanent ", HitAction::ReviewPermanent),
                    (" Esc back ", HitAction::ReviewBack),
                ],
                RemovalMode::Permanent => vec![
                    (" x exclude ", HitAction::ReviewExclude),
                    (" D Permanent ", HitAction::ReviewPermanent),
                    (" Esc back ", HitAction::ReviewBack),
                ],
            }
        };
        let buf = frame.buffer_mut();
        let mut x = inner.x;
        for (index, (label, action)) in chips.into_iter().enumerate() {
            let width = label.width() as u16;
            if x + width > inner.right() {
                break;
            }
            let primary = index == 1 && !confirming;
            let style = if primary {
                Style::default()
                    .fg(theme.bg)
                    .bg(if review.mode == RemovalMode::Permanent {
                        theme.danger
                    } else {
                        theme.accent
                    })
                    .add_modifier(Modifier::BOLD)
            } else if confirming && index == 0 {
                Style::default()
                    .fg(theme.bg)
                    .bg(theme.danger)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.muted)
            };
            buf.set_stringn(x, actions_y, label, width as usize, style);
            hits.push((
                Rect {
                    x,
                    y: actions_y,
                    width,
                    height: 1,
                },
                action,
            ));
            x += width + 1;
        }
    }
}

fn draw_confirm(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    confirm: &crate::app::ConfirmState,
    hits: &mut Vec<HitRegion>,
) {
    let width = area.width.saturating_sub(6).clamp(36, 76);
    let height = 10;
    let popup = centered(area, width, height);
    opaque(frame, popup, theme);
    hits.push((popup, HitAction::Swallow));
    let block = dialog_block(
        theme,
        theme.danger,
        title_line(confirm.kind.title(), theme.danger),
    );
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let typed = confirm.kind.requires_word();
    let mut lines = vec![
        Line::from(Span::styled(
            truncate(&confirm.message, inner.width as usize),
            Style::default().fg(theme.text),
        )),
        Line::from(""),
    ];
    if typed {
        lines.push(Line::from(vec![
            Span::styled(
                format!("Type {} to confirm: ", confirm.kind.word()),
                Style::default().fg(theme.text),
            ),
            Span::styled(
                format!("{}▏", confirm.input.text),
                Style::default()
                    .fg(theme.danger)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
    } else {
        lines.push(Line::from(Span::styled(
            "Press Enter to confirm, or Esc to cancel.",
            Style::default().fg(theme.muted),
        )));
    }
    frame.render_widget(Paragraph::new(lines), inner);

    let y = inner.bottom().saturating_sub(1);
    let buf = frame.buffer_mut();
    let mut x = inner.x;
    let confirm_label = if typed {
        " Enter confirm "
    } else {
        " Enter empty "
    };
    for (label, action, primary) in [
        (confirm_label, HitAction::ConfirmSubmit, true),
        (" Esc cancel ", HitAction::ConfirmCancel, false),
    ] {
        let width = label.width() as u16;
        if x + width > inner.right() {
            break;
        }
        let style = if primary {
            Style::default()
                .fg(theme.bg)
                .bg(theme.danger)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.muted)
        };
        buf.set_stringn(x, y, label, width as usize, style);
        hits.push((
            Rect {
                x,
                y,
                width,
                height: 1,
            },
            action,
        ));
        x += width + 1;
    }
}

fn draw_trash(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    trash: &crate::app::TrashView,
    hits: &mut Vec<HitRegion>,
) {
    let width = area.width.saturating_sub(6).clamp(46, 88);
    let max_h = area.height.saturating_sub(2).max(10);
    let want = (trash.summary.entries.len() as u16).saturating_add(7);
    let height = want.min(max_h).max(10);
    let popup = centered(area, width, height);
    opaque(frame, popup, theme);
    // Swallow clicks anywhere while the dialog is open, then let the popup's own buttons win
    // (they are pushed later, so reverse hit-testing finds them first).
    hits.push((area, HitAction::Swallow));
    hits.push((popup, HitAction::Swallow));

    let border = theme.info;
    let title = format!(
        " Trash · {} item(s) · {} ",
        trash.summary.items,
        format_bytes(trash.summary.total_size)
    );
    let block = dialog_block(theme, border, title_line(&title, border));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    if inner.height < 4 {
        return;
    }

    let mut lines: Vec<Line<'static>> = Vec::new();
    if trash.summary.entries.is_empty() {
        lines.push(Line::from(Span::styled(
            "The Trash is empty.",
            Style::default()
                .fg(theme.muted)
                .add_modifier(Modifier::BOLD),
        )));
        frame.render_widget(Paragraph::new(lines), inner);
    } else {
        lines.push(Line::from(Span::styled(
            "What is in the Trash:",
            Style::default()
                .fg(theme.muted)
                .add_modifier(Modifier::BOLD),
        )));
        // Reserve one row for the actions at the bottom.
        let visible = inner.height.saturating_sub(2) as usize;
        let last = trash.summary.entries.len().saturating_sub(1);
        let max_scroll = last.saturating_sub(visible.saturating_sub(1));
        let scroll = trash.scroll.min(max_scroll);
        let size_col = 10usize;
        for entry in trash.summary.entries.iter().skip(scroll).take(visible) {
            let size = if entry.size > 0 {
                format_bytes(entry.size)
            } else if entry.is_dir {
                "folder".to_string()
            } else {
                "0 B".to_string()
            };
            let name_w = (inner.width as usize).saturating_sub(size_col + 3);
            lines.push(Line::from(vec![
                Span::styled(
                    if entry.is_dir { "▸ " } else { "· " }.to_string(),
                    Style::default().fg(if entry.is_dir {
                        theme.accent
                    } else {
                        theme.muted
                    }),
                ),
                Span::styled(
                    pad_trunc(&entry.name, name_w),
                    Style::default().fg(theme.text),
                ),
                Span::styled(
                    format!("{:>width$}", size, width = size_col),
                    Style::default().fg(theme.muted),
                ),
            ]));
        }
        frame.render_widget(Paragraph::new(lines), inner);
    }

    let y = inner.bottom().saturating_sub(1);
    let buf = frame.buffer_mut();
    let mut x = inner.x;
    for (label, action, primary) in [
        (" Enter Empty Trash ", HitAction::TrashEmpty, true),
        (" Esc close ", HitAction::TrashClose, false),
    ] {
        let w = label.width() as u16;
        if x + w > inner.right() {
            break;
        }
        let style = if primary {
            Style::default()
                .fg(theme.bg)
                .bg(theme.danger)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.muted)
        };
        buf.set_stringn(x, y, label, w as usize, style);
        hits.push((
            Rect {
                x,
                y,
                width: w,
                height: 1,
            },
            action,
        ));
        x += w + 1;
    }
    if inner.width > 44 {
        let hint = " j/k scroll ";
        let hw = hint.width() as u16;
        if inner.right() > hw {
            buf.set_stringn(
                inner.right().saturating_sub(hw),
                y,
                hint,
                hw as usize,
                Style::default().fg(theme.muted),
            );
        }
    }
}

fn draw_removal(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    progress: &crate::remove::RemovalSnapshot,
) {
    let width = area.width.saturating_sub(8).clamp(30, 64);
    let popup = centered(area, width, 6);
    opaque(frame, popup, theme);
    let block = dialog_block(theme, theme.amber, title_line("REMOVING", theme.amber));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let lines = vec![
        Line::from(Span::styled(
            format!(
                "{} item(s) · {} files · {}",
                format_count(progress.items),
                format_count(progress.files),
                format_bytes(progress.bytes)
            ),
            Style::default().fg(theme.text),
        )),
        Line::from(Span::styled(
            truncate(&progress.current, inner.width as usize),
            Style::default().fg(theme.muted),
        )),
        Line::from(Span::styled(
            format!("{:.1}s", progress.elapsed.as_secs_f64()),
            Style::default().fg(theme.muted),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

fn draw_removal_report(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    report: &crate::remove::RemovalReport,
    hits: &mut Vec<HitRegion>,
) {
    let width = area.width.saturating_sub(6).clamp(36, 80);
    let height = (report.errors.len() as u16 + 8)
        .min(area.height.saturating_sub(2))
        .max(10);
    let popup = centered(area, width, height);
    opaque(frame, popup, theme);
    hits.push((popup, HitAction::Dismiss));
    let ok = report.errors.is_empty();
    let border = if ok { theme.accent } else { theme.danger };
    let heading = if ok {
        "Removal complete"
    } else {
        "Removal finished with errors"
    };
    let block = dialog_block(theme, border, title_line(heading, border));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let mut lines = vec![
        Line::from(Span::styled(
            format!(
                "{} item(s) removed · {} files · {}",
                report.removed_count(),
                format_count(report.removed_files),
                format_bytes(report.removed_bytes)
            ),
            Style::default().fg(theme.text),
        )),
        Line::from(Span::styled(
            format!("{:.1}s elapsed", report.elapsed.as_secs_f64()),
            Style::default().fg(theme.muted),
        )),
        Line::from(""),
    ];
    for error in report.errors.iter().take(height as usize - 6) {
        lines.push(Line::from(Span::styled(
            truncate(
                &format!("{}: {}", error.path.display(), error.message),
                inner.width as usize,
            ),
            Style::default().fg(theme.danger),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Any key closes",
        Style::default().fg(theme.muted),
    )));
    frame.render_widget(Paragraph::new(lines), inner);
}

/// A structural panel: rounded corners and the section label set into the top border.
fn panel_block(theme: &Theme, title: Line<'static>) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.accent_dim))
        .title(title)
}

/// A floating dialog: the same rounded frame, filled and picked out in a role color.
fn dialog_block(theme: &Theme, border: Color, title: Line<'static>) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .style(Style::default().bg(theme.panel))
        .border_style(Style::default().fg(border))
        .title(title)
}

/// ` SECTION ` in the accent color followed by the muted detail, both set into the border.
fn panel_title(theme: &Theme, section: &str, detail: &str) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            format!(" {section} "),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("· {detail} "), Style::default().fg(theme.muted)),
    ])
}

/// A dialog title in its role color, padded so the border reads as a gap around the label.
fn title_line(text: &str, color: Color) -> Line<'static> {
    Line::from(Span::styled(
        format!(" {text} "),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    ))
}

/// Clear an area and paint it with the panel background so modals are opaque.
fn opaque(frame: &mut Frame, area: Rect, theme: &Theme) {
    frame.render_widget(Clear, area);
    frame.render_widget(
        ratatui::widgets::Block::default().style(Style::default().bg(theme.panel)),
        area,
    );
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    }
}

fn draw_progress(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme;
    let Some(progress) = &app.progress else {
        return;
    };
    let width = area.width.min(64);
    let height = 9u16;
    let popup = Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    };
    opaque(frame, popup, &theme);
    let block = dialog_block(
        &theme,
        theme.accent,
        title_line(progress.phase.label(), theme.accent),
    );
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    if inner.width < 8 || inner.height < 7 {
        return;
    }

    // The bar is a treemap card laid on its side: a trim row over a solid fill, sitting on the
    // dialog's surface. The track keeps the same shape so the two read as one object.
    let bar_area = Rect {
        x: inner.x + 1,
        y: inner.y,
        width: inner.width.saturating_sub(2),
        height: 2,
    };
    let glyph = if app.options.ascii { '_' } else { '▁' };
    let track = theme.line;
    let buf = frame.buffer_mut();
    paint_bar_segment(buf, bar_area, track, theme.panel, glyph);
    match progress.percent {
        Some(percent) => {
            let filled = (percent as u32 * bar_area.width as u32 / 100) as u16;
            paint_bar_segment(
                buf,
                Rect {
                    width: filled.min(bar_area.width),
                    ..bar_area
                },
                theme.accent,
                theme.panel,
                glyph,
            );
        }
        None => {
            // No total yet (still walking the tree): slide a segment so the dialog shows motion.
            let seg = (bar_area.width / 4).max(3).min(bar_area.width);
            let span = bar_area.width as u64 + seg as u64;
            let pos = (progress.elapsed.as_millis() as u64 / 45) % span;
            let start = (pos as i64 - seg as i64).clamp(0, (bar_area.width - seg) as i64) as u16;
            paint_bar_segment(
                buf,
                Rect {
                    x: bar_area.x + start,
                    width: seg,
                    ..bar_area
                },
                theme.accent,
                theme.panel,
                glyph,
            );
        }
    }
    let fill_y = bar_area.y + 1;

    let percent = progress
        .percent
        .map(|percent| format!(" {percent}%"))
        .unwrap_or_else(|| " scanning".to_string());
    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled(
                percent,
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(
                    " · {} folders · {} files",
                    format_count(progress.dirs_done),
                    format_count(progress.files)
                ),
                Style::default().fg(theme.text),
            ),
        ]),
        Line::from(Span::styled(
            format!(
                " {} scanned · {} errors · {:.1}s",
                format_bytes(progress.bytes),
                format_count(progress.errors),
                progress.elapsed.as_secs_f64()
            ),
            Style::default().fg(theme.muted),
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
    let text_area = Rect {
        x: inner.x,
        y: fill_y + 1,
        width: inner.width,
        height: inner.height.saturating_sub(2),
    };
    frame.render_widget(Paragraph::new(lines), text_area);
}

/// Paint one bar segment: a trim row over a solid fill row, the same card idiom as the map.
fn paint_bar_segment(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    fill: Color,
    surface: Color,
    glyph: char,
) {
    let trim = trim_on(fill);
    for dx in 0..area.width {
        buf[(area.x + dx, area.y)]
            .set_char(glyph)
            .set_style(Style::default().fg(trim).bg(surface));
        buf[(area.x + dx, area.y + 1)]
            .set_style(Style::default().fg(Theme::text_on(fill)).bg(fill));
    }
}

fn draw_help(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    scroll: usize,
    hits: &mut Vec<HitRegion>,
) {
    let width = area.width.min(78);
    let height = area.height.min(36);
    let popup = centered(area, width, height);
    opaque(frame, popup, theme);
    hits.push((popup, HitAction::Dismiss));
    let block = dialog_block(theme, theme.accent, title_line("Help", theme.accent));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let section =
        |title: &'static str| Line::from(Span::styled(title, Style::default().fg(theme.accent)));
    let lines = vec![
        section("Navigation"),
        Line::from("  arrows/hjkl     move selection (spatial in the map)"),
        Line::from("  PgUp / PgDn     page           g / G  first / last"),
        Line::from("  Enter           open folder"),
        Line::from("  Backspace       parent folder"),
        Line::from("  Alt+← / Alt+→   history back / forward"),
        Line::from(""),
        section("View"),
        Line::from("  v               toggle map / list"),
        Line::from("  m               metric: disk / apparent / files"),
        Line::from("  H               toggle hidden files"),
        Line::from("  1 / 2 / 3       map depth"),
        Line::from("  s / S           sort / reverse"),
        Line::from("  /               filter direct children"),
        Line::from("  Tab             cycle sidebar page     t toggle sidebar"),
        Line::from("  c               color mode: size / kind"),
        Line::from("  + - 0           zoom in / out / fit"),
        Line::from("  Shift+arrows    pan the map when zoomed"),
        Line::from("  Ctrl+wheel      zoom the map at the cursor"),
        Line::from(""),
        section("Marks and removal"),
        Line::from("  Space           mark / unmark the selection"),
        Line::from("  u / U           unmark selection / clear all marks"),
        Line::from("  R               review marked items"),
        Line::from("  Enter           move reviewed items to Trash"),
        Line::from("  D               permanent deletion (confirm with Enter)"),
        Line::from("  T / E           view the Trash and empty it"),
        Line::from(""),
        section("Scan and clipboard"),
        Line::from("  p / Ctrl+L      scan another path"),
        Line::from("  Ctrl+R          rescan the current root"),
        Line::from("  y               copy the selected path (OSC 52)"),
        Line::from("  e               list unreadable paths (when the scan had errors)"),
        Line::from(""),
        section("Mouse"),
        Line::from("  click           select; double-click opens a folder"),
        Line::from("  right click     context menu"),
        Line::from("  drag            pan the map when zoomed"),
        Line::from("  wheel           scroll the list; Ctrl+wheel zooms the map"),
        Line::from("  breadcrumb      click a segment to jump there"),
        Line::from("  sidebar tabs    click Contents / Details / Disk"),
        Line::from("  modals          click rows, buttons and hints"),
        Line::from("  Esc             cancel scan / clear filter / fit"),
        Line::from(""),
        Line::from(Span::styled(
            "Symbolic links and other filesystems are not traversed; hard-linked bytes count once.",
            Style::default().fg(theme.muted),
        )),
        Line::from(Span::styled(
            "? / Esc close · q quit",
            Style::default().fg(theme.muted),
        )),
    ];
    let scroll = scroll.min(lines.len().saturating_sub(inner.height as usize));
    let visible: Vec<Line> = lines.into_iter().skip(scroll).collect();
    frame.render_widget(Paragraph::new(visible), inner);
}

fn draw_too_small(frame: &mut Frame, area: Rect, theme: &Theme) {
    let text = format!(
        "disktree-tui needs at least 60×18. Current: {}×{}. Resize the terminal or press q to quit.",
        area.width, area.height
    );
    let width = area.width.saturating_sub(2).min(56);
    let height = 7.min(area.height);
    if width < 20 || height < 5 {
        frame.render_widget(
            Paragraph::new(text)
                .style(Style::default().fg(theme.text).bg(theme.bg))
                .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }
    let popup = centered(area, width, height);
    opaque(frame, popup, theme);
    let block = dialog_block(
        theme,
        theme.accent,
        title_line("disktree-tui", theme.accent),
    );
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled(
                "Window too small",
                Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(Span::styled(text, Style::default().fg(theme.muted))),
        ])
        .style(Style::default().bg(theme.panel))
        .wrap(Wrap { trim: true }),
        inner,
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
