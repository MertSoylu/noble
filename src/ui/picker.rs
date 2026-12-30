//! The project picker (`app/picker.rs`): drawn in the tile the new pane of a split will get when that is large
//! enough, so it is clear what is being chosen, and as a centered box otherwise (and for a new tab).

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use super::hud;
use super::overlay::{boxed, centered, list_row, panel, search_line, title_runs};
use crate::app::{App, Hit, PickKind, PickRow, PickTarget, PickerState};
use crate::term::layout::{Dir, PaneId, frame_rect};
use crate::term::pane::is_network_path;
use crate::util;

/// The smallest tile the list is drawn in; a smaller one gets the centered box.
const IN_PLACE_W: u16 = 36;
const IN_PLACE_H: u16 = 10;
/// The column that says where a row comes from, as the palette's group column.
const GROUP_W: u16 = 6;
const BRANCH_MAX: u16 = 16;

/// The frame the new pane of a split will have, when its tab is shown and the list fits in it.
fn new_pane_rect(area: Rect, app: &App, st: &PickerState) -> Option<Rect> {
    let PickTarget::Split { pane, dir } = st.target else { return None };
    let tab = app.current_tab().filter(|t| t.root.contains(pane))?;
    let body = app.body();
    let mut after = tab.root.clone();
    after.split(pane, PaneId::MAX, dir);
    let tile = after.layout(body).0.into_iter().find(|(id, _)| *id == PaneId::MAX)?.1;
    let rect = frame_rect(tile, body).intersection(area);
    (rect.width >= IN_PLACE_W && rect.height >= IN_PLACE_H).then_some(rect)
}

fn group(kind: PickKind) -> &'static str {
    match kind {
        PickKind::Here => "HERE",
        PickKind::Home => "HOME",
        PickKind::Project => "PROJ",
        PickKind::Recent => "DIR",
        PickKind::Path => "PATH",
    }
}

pub(super) fn draw(buf: &mut Buffer, area: Rect, app: &App, st: &mut PickerState, hits: &mut Vec<(Rect, Hit)>) {
    let th = &app.theme;
    let (title, verb) = match st.target {
        PickTarget::Tab => ("NEW TAB", "open"),
        PickTarget::Split { dir: Dir::Row, .. } => ("SPLIT RIGHT", "split"),
        PickTarget::Split { dir: Dir::Col, .. } => ("SPLIT DOWN", "split"),
    };
    let (rect, inner) = match new_pane_rect(area, app, st) {
        Some(rect) => (rect, panel(buf, rect, title, th, th.accent)),
        None => {
            let w = 72.min(area.width.saturating_sub(2));
            // As tall as the whole list wants, so the box keeps its size while a query narrows it.
            let h = u16::try_from(st.rows.len()).unwrap_or(u16::MAX).saturating_add(6).clamp(7, 18);
            let h = h.min(area.height.saturating_sub(1));
            if w < 20 || h < 5 {
                return;
            }
            let rect = centered(area, w, h);
            (rect, boxed(buf, rect, title, th, th.accent))
        }
    };
    hits.push((rect, Hit::Inert));
    let x = inner.x + 1;
    let iw = inner.width.saturating_sub(2);
    let count = format!("{}/{}", st.matches.len(), st.rows.len());
    search_line(buf, inner, app, &st.query, "filter, or type a folder path", &count);
    let list_y = inner.y + 2;
    let footer_rule = inner.height >= 8;
    let rows = inner.bottom().saturating_sub(list_y + 1 + u16::from(footer_rule)) as usize;

    // The columns: where the row comes from, the name, the path (its end) and the branch. A narrow list drops the
    // first, then the branch, then the path.
    let avail = iw.saturating_sub(2);
    let group_w = if avail >= 30 { GROUP_W } else { 0 };
    let rest = avail.saturating_sub(group_w);
    let pin_w = |r: &PickRow| if r.pinned { 2 } else { 0 };
    let longest = st.rows.iter().map(|r| util::width(&r.name) as u16 + pin_w(r)).max().unwrap_or(0);
    let mut name_w = longest.clamp(8, 28).min(rest);
    let branch_w = app.projects.iter().filter_map(|p| p.branch.as_deref()).map(util::width).max().unwrap_or(0);
    let branch_w = u16::try_from(branch_w).unwrap_or(BRANCH_MAX).min(BRANCH_MAX);
    let branch_w = if branch_w > 0 && rest >= name_w + branch_w + 20 { branch_w } else { 0 };
    let path_w = rest.saturating_sub(name_w + 2 + if branch_w > 0 { branch_w + 2 } else { 0 });
    let path_w = if path_w >= 12 { path_w } else { 0 };
    if path_w == 0 {
        name_w = rest;
    }

    let offset = st.scroll.sync(st.selected, rows, st.matches.len());
    let glide = app.fx.glide("picker", st.selected);
    for (i, m) in st.matches.iter().enumerate().skip(offset).take(rows) {
        let Some(row) = st.rows.get(m.row) else { continue };
        let y = list_y + (i - offset) as u16;
        let selected = i == st.selected;
        let bg = glide.bg(i, th.raised, th.sel_bg);
        list_row(buf, inner, y, selected, bg, th);
        let mut cx = x + 2;
        if group_w > 0 {
            let style = Style::default().fg(th.accent2).bg(bg);
            cx = hud::put(buf, cx, y, &util::pad_right(group(row.kind), group_w as usize), style, group_w);
        }
        let name_x = cx;
        if row.pinned {
            cx = hud::put(buf, cx, y, "★ ", th.accent().bg(bg), name_w.min(2));
        }
        let room = name_w.saturating_sub(pin_w(row));
        let shown = util::truncate(&row.name, room as usize);
        let base = if selected { th.text().add_modifier(Modifier::BOLD).bg(bg) } else { th.text().bg(bg) };
        let runs = title_runs(&row.name, &shown, &m.marks);
        let spans: Vec<(&str, Style)> =
            runs.iter().map(|(text, hit)| (text.as_str(), if *hit { th.accent_bold().bg(bg) } else { base })).collect();
        hud::put_spans(buf, cx, y, &spans, room);
        let quiet = th.dim_on(bg);
        if path_w > 0 {
            let path = util::truncate_left(&util::tilde(&row.path), path_w as usize);
            hud::put(buf, name_x + name_w + 2, y, &path, quiet, path_w);
        }
        if branch_w > 0
            // Only what the last scan already knows: nothing is asked for here.
            && let Some(branch) =
                crate::projects::repository_containing(&app.projects, &row.path).and_then(|p| p.branch.as_deref())
        {
            let branch = util::truncate(branch, branch_w as usize);
            let style = if selected { th.accent_bold().bg(bg) } else { th.accent2().bg(bg) };
            hud::put_right(buf, x + iw, y, &branch, style);
        }
        hits.push((Rect::new(inner.x, y, inner.width, 1), Hit::PickerRow(i)));
    }
    // A line under the rows, or in their place, about what is missing.
    let note = if st.matches.is_empty() && is_network_path(st.query.trim().trim_matches('"')) {
        Some("network paths are not opened from here")
    } else if st.matches.is_empty() {
        Some("no matches · a full folder path opens it")
    } else if !app.projects_loaded {
        Some("scanning projects…")
    } else if app.projects.is_empty() {
        Some("no projects yet · add one from Home")
    } else {
        None
    };
    if let Some(note) = note
        && st.matches.len() < rows
    {
        hud::put(
            buf,
            x,
            list_y + st.matches.len() as u16,
            &util::truncate(note, iw as usize),
            th.dim_on(th.raised),
            iw,
        );
    }
    let fy = inner.bottom().saturating_sub(1);
    if footer_rule {
        hud::hline(buf, inner.x, fy - 1, inner.width, "─", th.line());
    }
    if let Some((why, path)) = &st.error {
        // In the box, not in a toast: the box can cover the corner the toasts are in.
        let room = (iw as usize).saturating_sub(util::width(why) + 2);
        let text = format!("{why}: {}", util::truncate_left(&util::tilde(path), room));
        hud::put(buf, x, fy, &util::truncate(&text, iw as usize), th.text().fg(th.warn), iw);
        return;
    }
    // A narrow box drops "select" first; the last hint, the way out, stays.
    hud::key_hints(buf, x, fy, iw, &[("⏎", verb), ("↑↓", "select"), ("esc", "cancel")], th);
}
