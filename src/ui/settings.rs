//! Settings tab: on/off toggles, cycling choices and rows that open a selector (theme,
//! terminal colors, quick launch). Every row is clickable.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use super::hud;
use super::overlay::wrap_text;
use crate::app::{App, Hit, SettingItem, SettingKey};
use crate::util;

/// From this terminal width the page is wide enough for a description panel beside the list.
const WIDE_FROM: u16 = 140;
/// Columns of the list on a wide page (labels and values stay close); the panel takes the rest.
const LIST_W: u16 = 80;

/// Outer width of the settings frame: 80 columns (labels and values stay close), or up to 130 on a wide terminal.
pub fn settings_width(term_w: u16) -> u16 {
    let max = if term_w >= WIDE_FROM { 130 } else { 80 };
    term_w.saturating_sub(2).min(max)
}

enum Line {
    Header(&'static str),
    Item(usize),
    /// The description of the setting whose row (`Item`) is just above it; only on a narrow page.
    Note(usize),
    Buttons(Vec<usize>),
    Blank,
}

type Section = (&'static str, Vec<SettingItem>);

/// The page's lines: each section's header and its rows (items are indices into `settings_items`).
/// `note` is the item whose description follows its row.
fn build_lines(sections: &[Section], note: Option<usize>) -> Vec<Line> {
    let mut v = Vec::new();
    let mut idx = 0;
    for (n, (title, items)) in sections.iter().enumerate() {
        if n > 0 {
            v.push(Line::Blank);
        }
        v.push(Line::Header(title));
        let mut buttons = Vec::new();
        for (k, item) in items.iter().enumerate() {
            match item {
                SettingItem::Setting(_) => {
                    v.push(Line::Item(idx + k));
                    if note == Some(idx + k) {
                        v.push(Line::Note(idx + k));
                    }
                }
                _ => buttons.push(idx + k),
            }
        }
        if !buttons.is_empty() {
            v.push(Line::Buttons(buttons));
        }
        idx += items.len();
    }
    v
}

fn line_has(line: &Line, idx: usize) -> bool {
    match line {
        Line::Item(i) => *i == idx,
        Line::Buttons(v) => v.contains(&idx),
        _ => false,
    }
}

/// The selectable rows (settings and buttons) on `lines`. Section headers, blank lines and the
/// descriptions under a row are not rows.
fn selectable_rows(lines: &[Line]) -> usize {
    lines
        .iter()
        .map(|line| match line {
            Line::Item(_) => 1,
            Line::Buttons(group) => group.len(),
            _ => 0,
        })
        .sum()
}

/// The text of a "more" marker: "↑ 3 more" or "↓ 3 more" (`arrow` is the glyph). The bare arrow stands in when
/// no selectable row is hidden on that side (only headers or blank lines) or the words do not fit in `room` columns.
fn more_text(arrow: &str, hidden: usize, room: usize) -> String {
    let words = format!("{arrow} {hidden} more");
    if hidden > 0 && util::width(&words) <= room { words } else { arrow.to_string() }
}

/// The frame of the page inside the body, and how many lines of the page fit in it (the
/// first and last inner rows hold the "more" markers).
fn page_frame(area: Rect) -> (Rect, usize) {
    let w = settings_width(area.width).min(area.width);
    let frame = Rect::new(area.x + (area.width - w) / 2, area.y, w, area.height);
    (frame, area.height.saturating_sub(4) as usize)
}

/// Keeps the scroll position valid and, after a key press, the selected row (with its section
/// header) on screen. Runs before drawing, which only reads the state.
fn sync_scroll(app: &mut App, lines: &[Line], rows: usize, sel: usize, note: Option<usize>) {
    if app.settings_follow {
        let sel_line = lines.iter().position(|l| line_has(l, sel)).unwrap_or(0);
        // The description under the selected row (narrow page) scrolls with it: the row's last line.
        let last_line = sel_line + usize::from(note.is_some());
        let top = if sel_line > 0 && matches!(lines[sel_line - 1], Line::Header(_)) { sel_line - 1 } else { sel_line };
        app.settings_scroll = hud::scroll_range(app.settings_scroll, top, last_line, rows, lines.len());
        app.settings_follow = false;
    } else {
        app.settings_scroll = app.settings_scroll.min(lines.len().saturating_sub(rows));
    }
}

pub fn draw(buf: &mut Buffer, area: Rect, app: &mut App, hits: &mut Vec<(Rect, Hit)>) {
    if area.width < 30 || area.height < 6 {
        hud::too_small(buf, area, &app.theme);
        return;
    }
    let (frame, rows) = page_frame(area);
    // The scroll position, page and section links share a single filtered layout.
    let wide = area.width >= WIDE_FROM;
    let sections = app.settings_sections();
    let items: Vec<_> = sections.iter().flat_map(|(_, items)| items.iter().copied()).collect();
    let sel = app.settings_sel.min(items.len().saturating_sub(1));
    let note = (!wide && rows >= 3 && matches!(items.get(sel), Some(SettingItem::Setting(_)))).then_some(sel);
    let lines = build_lines(&sections, note);
    sync_scroll(app, &lines, rows, sel, note);
    let th = &app.theme;
    // While filtering (or with a kept filter) the query sits in the frame's title, with a cursor when typing.
    let title = if app.settings_filtering || !app.settings_filter.is_empty() {
        let cursor = if app.settings_filtering { "▏" } else { "" };
        format!("Settings / {}{cursor}", app.settings_filter)
    } else {
        "Settings".to_string()
    };
    let tag = if util::width(&title) + 28 <= frame.width as usize { "saved automatically" } else { "" };
    let inner = hud::frame(buf, frame, &title, tag, true, th);
    // A wide page keeps the list in its first columns; the description panel takes the rest.
    let list = if wide { Rect::new(inner.x, inner.y, LIST_W.min(inner.width), inner.height) } else { inner };
    let x = list.x + 2;
    let iw = list.width.saturating_sub(4);
    if items.is_empty() {
        hud::put(buf, x, inner.y + 1, "no settings match", th.dim(), iw);
    }
    let offset = app.settings_scroll.min(lines.len().saturating_sub(rows));
    let visible = &lines[offset..(offset + rows).min(lines.len())];
    let glide = app.fx.glide("settings", sel);

    for (n, (y, line)) in (inner.y + 1..).zip(visible).enumerate() {
        match line {
            Line::Blank => {}
            // A header cut off from its first row stays hidden.
            Line::Header(_) if n + 1 == visible.len() => {}
            Line::Header(h) => {
                hud::set_bg_row(buf, list.x, y, list.width, th.raised);
                let tx = hud::put(buf, x, y, h, th.accent_bold(), iw);
                hud::hline(buf, tx + 1, y, (x + iw).saturating_sub(tx + 1), "─", th.line());
            }
            Line::Item(i) => {
                let SettingItem::Setting(key) = items[*i] else { continue };
                let bg = glide.bg(*i, th.bg, th.sel_bg);
                let row = Rect::new(list.x, y, list.width, 1);
                setting_row(buf, row, app, key, *i == sel, bg);
                hits.push((row, Hit::Setting(*i)));
            }
            // The description of a narrow page's selected setting: dimmed and indented under its row,
            // on the row's background so the two read as one block.
            Line::Note(i) => {
                let bg = glide.bg(*i, th.bg, th.sel_bg);
                if bg != th.bg {
                    hud::set_bg_row(buf, list.x, y, list.width, bg);
                }
                if let Some(SettingItem::Setting(key)) = items.get(*i) {
                    let room = iw.saturating_sub(2);
                    hud::put(buf, x + 2, y, &util::truncate(key.description(), room as usize), th.dim_on(bg), room);
                }
            }
            Line::Buttons(group) => {
                let mut cx = x;
                let needed: usize = group.iter().map(|&i| util::width(items[i].label()) + 6).sum();
                let compact = needed.saturating_sub(2) > iw as usize;
                for i in group {
                    let label = items[*i].label();
                    let start = cx;
                    let key = if *i == sel { "▶" } else { "·" };
                    let label = if compact {
                        if matches!(items[*i], SettingItem::OpenConfig) { "Edit" } else { "Reload" }
                    } else {
                        label
                    };
                    cx = hud::button(buf, cx, y, key, label, th, true);
                    hits.push((Rect::new(start, y, cx - start, 1), Hit::Setting(*i)));
                    cx += 2;
                }
                let path = util::tilde(&app.paths.config);
                let room = (x + iw).saturating_sub(cx + 1);
                if room > 10 {
                    hud::put_right(buf, x + iw, y, &util::truncate_left(&path, room as usize), th.dim());
                }
            }
        }
    }
    // More of the page above / below (the wheel scrolls it), with the selectable rows hidden there.
    if offset > 0 {
        let above = selectable_rows(&lines[..offset]);
        hud::put_right(buf, x + iw, inner.y, &more_text("↑", above, iw as usize), th.dim());
    }
    let below_from = offset + visible.len();
    if below_from < lines.len() {
        let below = selectable_rows(&lines[below_from..]);
        hud::put_right(buf, x + iw, inner.bottom() - 1, &more_text("↓", below, iw as usize), th.dim());
    }
    // A narrow page has no description panel: its section links sit on the first row, left of the "more" marker,
    // when they all fit there.
    if !wide && sections.len() >= 2 {
        let marker =
            if offset > 0 { more_text("↑", selectable_rows(&lines[..offset]), iw as usize) } else { String::new() };
        let need: usize = sections.iter().map(|(label, _)| util::width(label) + 2).sum();
        if need + util::width(&marker) + 2 <= iw as usize {
            let (mut cx, mut first) = (x.saturating_sub(1), 0);
            for (label, group) in &sections {
                let active = (first..first + group.len()).contains(&sel);
                let style = if active { th.accent_bold().bg(th.sel_bg) } else { th.dim() };
                let start = cx;
                cx = hud::put(buf, cx, inner.y, &format!(" {label} "), style, (x + iw).saturating_sub(cx));
                hits.push((Rect::new(start, inner.y, cx - start, 1), Hit::SettingsSection(first)));
                first += group.len();
            }
        }
    }
    if wide {
        let side = Rect::new(list.right(), inner.y, inner.right() - list.right(), inner.height);
        description_panel(buf, side, app, items.get(sel).copied(), &sections, hits);
    }
}

/// Keep details readable on short screens. Only show navigation when every section fits.
fn description_panel(
    buf: &mut Buffer,
    side: Rect,
    app: &App,
    item: Option<SettingItem>,
    sections: &[Section],
    hits: &mut Vec<(Rect, Hit)>,
) {
    let th = &app.theme;
    hud::fill(buf, side, th.text().bg(th.raised));
    for y in side.y..side.bottom() {
        hud::put(buf, side.x, y, "│", th.line(), 1);
    }
    let Some(item) = item else { return };
    let (x, w) = (side.x + 3, side.width - 5);
    let mut y = side.y + 1;
    hud::put(buf, x, y, item.label(), th.text().add_modifier(Modifier::BOLD), w);
    y += 2;
    let description = match item {
        SettingItem::Setting(key) => key.description(),
        SettingItem::OpenConfig => "Edit config.toml in your editor.",
        SettingItem::ReloadConfig => "Apply changes from config.toml.",
    };
    for line in wrap_text(description, w as usize) {
        if y >= side.bottom() {
            return;
        }
        hud::put(buf, x, y, &line, th.dim_on(th.raised), w);
        y += 1;
    }
    if let SettingItem::Setting(key) = item
        && y + 1 < side.bottom()
    {
        let value = util::truncate(&app.setting_value(key), (w - 10) as usize);
        hud::put(buf, x, y + 1, "Current", th.dim_on(th.raised), w);
        hud::put_right(buf, x + w, y + 1, &value, th.accent2().add_modifier(Modifier::BOLD));
        y += 2;
    }
    // Fixed position so changing the selection never moves a link under the pointer.
    let links = side.y + 10;
    if sections.len() < 2 || y >= links || links + 2 + sections.len() as u16 > side.bottom() {
        return;
    }
    y = links;
    hud::put(buf, x, y, "Jump to section", th.accent_bold(), w);
    y += 1;
    let mut first = 0;
    for (label, group) in sections {
        let active = (first..first + group.len()).contains(&app.settings_sel);
        let row = Rect::new(x - 1, y, w + 2, 1);
        let row_bg = if active { th.sel_bg } else { th.raised };
        if active {
            hud::set_bg_row(buf, row.x, y, row.width, th.sel_bg);
            hud::put(buf, x, y, "›", th.accent_bold(), 1);
        }
        hud::put(buf, x + 2, y, label, if active { th.accent_bold() } else { th.text() }, w - 6);
        hud::put_right(buf, x + w, y, &group.len().to_string(), th.dim_on(row_bg));
        hits.push((row, Hit::SettingsSection(first)));
        first += group.len();
        y += 1;
    }
}

/// A setting's row: its label and value (on/off, a choice, or what a popup sets). A setting
/// that only matters under another one is indented, and dimmed while that one is off. `bg` is the
/// row's background (the selection's, or on its way to or from it).
fn setting_row(buf: &mut Buffer, row: Rect, app: &App, key: SettingKey, selected: bool, bg: ratatui::style::Color) {
    let th = &app.theme;
    let (x, y, iw) = (row.x + 2, row.y, row.width.saturating_sub(4));
    if bg != th.bg {
        hud::set_bg_row(buf, row.x, y, row.width, bg);
    }
    if selected {
        hud::put(buf, row.x, y, "▌", Style::default().fg(th.accent).bg(bg), 1);
    }
    let parent = key.parent();
    let active = parent.is_none_or(|p| app.setting_on(p));
    let indent = if parent.is_some() { "  " } else { "" };
    let label = format!("{indent}{}", key.label());
    let dim = th.dim_on(bg);
    let text = if !active {
        dim
    } else if selected {
        th.text().add_modifier(Modifier::BOLD).bg(bg)
    } else {
        th.text().bg(bg)
    };
    let draw_label =
        |buf: &mut Buffer, room: u16| hud::put(buf, x, y, &util::truncate(&label, room as usize), text, room);
    // Rows that open a selector show a chip in the chosen colors.
    let look = match key {
        SettingKey::Theme => Some(theme_look(&app.theme)),
        SettingKey::TermColors => Some(scheme_look(app, &app.cfg.terminal.colors)),
        _ => None,
    };
    if let Some(look) = look {
        let label_end = draw_label(buf, iw.saturating_sub(11)) + 2;
        let span = Rect::new(label_end, y, (x + iw).saturating_sub(label_end), 1);
        chip(buf, span, app, bg, selected, look);
        return;
    }
    if key.opens_popup() {
        // Changed in a popup: no ‹ › (←→ do nothing here). Only the selected row says how to open it.
        let value = util::truncate(&app.setting_value(key), iw.saturating_sub(10) as usize);
        let vx = hud::put_right(buf, x + iw, y, &value, Style::default().fg(th.accent2).bg(bg));
        let end = draw_label(buf, vx.saturating_sub(x + 2));
        // The hint is on the selected row's tint, where dim text would lose contrast.
        if selected && vx >= end + 12 {
            hud::put_right(buf, vx, y, "⏎ choose  ", Style::default().fg(th.fg).bg(bg));
        }
        return;
    }
    let (value, style) = match key.is_toggle().then(|| app.setting_on(key)) {
        Some(true) if active => {
            ("● On".to_string(), Style::default().fg(th.accent).bg(bg).add_modifier(Modifier::BOLD))
        }
        Some(true) => ("● On".to_string(), dim),
        Some(false) => ("○ Off".to_string(), dim),
        None => (app.setting_choice(key, row.width), if active { th.accent2().bg(bg) } else { dim }),
    };
    let start = hud::put_right(buf, x + iw, y, &value, style);
    draw_label(buf, start.saturating_sub(x + 2));
}

/// The chosen theme or terminal scheme: a chip in its own background/text colors with three color swatches,
/// at the right end of `span`. The selected row also gets a hint to open the selector on the chip's left.
fn chip(
    buf: &mut Buffer,
    span: Rect,
    app: &App,
    row_bg: Color,
    selected: bool,
    (label, bg, fg, dots): (String, Color, Color, Vec<Color>),
) {
    let th = &app.theme;
    let y = span.y;
    let w = (util::width(&label) as u16 + 7).min(span.width);
    if w < 6 {
        return;
    }
    let x = span.right() - w;
    let hint = "⏎ choose  ";
    if selected && x >= span.x + util::width(hint) as u16 {
        hud::put_right(buf, x, y, hint, Style::default().fg(th.fg).bg(row_bg));
    }
    let rect = Rect::new(x, y, w, 1);
    hud::fill(buf, rect, Style::default().bg(bg).fg(fg));
    let mut px = hud::put(buf, x, y, "▌", Style::default().fg(th.accent).bg(bg), 1);
    for d in dots.iter().take(3) {
        px = hud::put(buf, px, y, "●", Style::default().fg(*d).bg(bg), 1);
    }
    px = hud::put(buf, px, y, " ", Style::default().bg(bg), 1);
    let room = rect.right().saturating_sub(px + 1);
    hud::put(
        buf,
        px,
        y,
        &util::truncate(&label, room as usize),
        Style::default().fg(fg).bg(bg).add_modifier(Modifier::BOLD),
        room,
    );
}

/// How a theme looks: name, background, text and its accent colors.
pub(super) fn theme_look(t: &crate::theme::Theme) -> (String, Color, Color, Vec<Color>) {
    (t.label.to_string(), t.bg, t.fg, vec![t.accent, t.accent2, t.ok])
}

/// How a scheme looks: name, background, text and color swatches (red, green, blue, …).
pub(super) fn scheme_look(app: &App, name: &str) -> (String, Color, Color, Vec<Color>) {
    let th = &app.theme;
    match crate::theme::find_scheme(&app.term_schemes, name) {
        Some(s) => (s.label.clone(), s.bg, s.fg, s.ansi.to_vec()),
        None => ("Follow theme".into(), th.bg, th.fg, vec![th.accent, th.accent2, th.ok]),
    }
}

#[cfg(test)]
mod tests {
    use super::more_text;

    #[test]
    fn more_markers_count_or_fall_back_to_the_arrow() {
        assert_eq!(more_text("↑", 3, 10), "↑ 3 more");
        assert_eq!(more_text("↓", 12, 9), "↓ 12 more");
        // Only headers or blank lines hidden on that side: the bare arrow.
        assert_eq!(more_text("↑", 0, 10), "↑");
        // The words do not fit in the room: the bare arrow.
        assert_eq!(more_text("↓", 12, 8), "↓");
        assert_eq!(more_text("↓", 12, 0), "↓");
    }
}
