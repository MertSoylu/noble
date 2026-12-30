//! The keyboard reference (`?`): its rows, the filter typed into it, the column layout and the
//! scroll geometry. Drawing is in `ui/overlay.rs`; keys and clicks are in `app/input.rs`. Both read
//! the same rows, so a click or ⏎ runs the row that is drawn.

use std::ops::Range;

use ratatui::layout::Rect;

use super::App;
use crate::keys::Action;
use crate::ui::hud;
use crate::util;

/// Longest key text that sets the width of the key column (longer keys are cut with "…").
pub const KEY_MAX: usize = 20;
/// Blank columns between the key column and the description.
pub const KEY_GAP: usize = 2;
/// Narrowest description the key column leaves room for; a tiny box gives the key column less.
const DESC_MIN: usize = 12;
/// Blank columns between two columns of the list.
pub const GAP: u16 = 3;

/// Typed state of the overlay.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HelpState {
    pub query: String,
    /// Index into the selectable rows (the rows with an action, in reading order).
    pub selected: usize,
    /// First visible line of every column.
    pub scroll: usize,
}

/// One key and what it does. `action` is `None` for rows that only explain something (mouse tips).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: String,
    pub desc: String,
    pub action: Option<Action>,
}

/// A titled group of rows; an empty title is a group without a header.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: String,
    pub rows: Vec<Row>,
}

/// One drawn line of a column.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Header(String),
    /// `sel` is the row's index among the selectable rows, `None` when it has no action.
    Row {
        key: String,
        desc: String,
        key_w: u16,
        sel: Option<usize>,
    },
    /// Continuation of a wrapped description from the `Row` above it.
    Wrap {
        desc: String,
        key_w: u16,
        sel: Option<usize>,
    },
    Gap,
}

/// Where the overlay box is and what is inside it at the current size.
#[derive(Debug)]
pub struct Geometry {
    pub rect: Rect,
    /// Text width of one column.
    pub col_w: u16,
    /// Width of the key column, gap included: keys are cut to `key_w - KEY_GAP`, and the description
    /// starts after the key column.
    pub key_w: u16,
    /// Lines shown per column (the footer takes the last row of the box).
    pub rows: usize,
    pub columns: Vec<Vec<Line>>,
}

impl Geometry {
    /// The most the list can scroll: the tallest column minus the rows shown.
    pub fn max_scroll(&self) -> usize {
        self.columns.iter().map(Vec::len).max().unwrap_or(0).saturating_sub(self.rows)
    }

    /// The column and the first line of the selectable row `sel`.
    pub fn line_of(&self, sel: usize) -> Option<(usize, usize)> {
        self.line_span_of(sel).map(|(c, first, _)| (c, first))
    }

    /// The column and inclusive line range `(first, last)` of the selectable row `sel` (including
    /// any wrapped continuation lines).
    pub fn line_span_of(&self, sel: usize) -> Option<(usize, usize, usize)> {
        self.columns.iter().enumerate().find_map(|(c, col)| {
            let first = col.iter().position(|l| matches!(l, Line::Row { sel: Some(s), .. } if *s == sel))?;
            let mut last = first;
            while matches!(col.get(last + 1), Some(Line::Wrap { sel: Some(s), .. }) if *s == sel) {
                last += 1;
            }
            Some((c, first, last))
        })
    }
}

/// The rows of the reference, as the keymap has them now.
pub fn sections(app: &App) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    let row = |key: String, desc: String, action: Option<Action>| Row { key, desc, action };
    let prefix = app.keymap.prefix.to_string();

    let mut prefix_rows = Vec::new();
    let mut by_action: Vec<(Action, Vec<String>)> = Vec::new();
    for a in Action::ALL {
        let mut keys: Vec<String> =
            app.keymap.prefix_map.iter().filter(|(_, x)| **x == a).map(|(k, _)| k.to_string()).collect();
        if keys.is_empty() {
            continue;
        }
        keys.sort_by_key(|k| (k.len(), k.clone()));
        by_action.push((a, keys));
    }
    // The tab numbers share one row (rebound ones keep their own rows).
    let tab_range = app.keymap.tab_range(true);
    let mut tabs_done = false;
    for (a, keys) in &by_action {
        if matches!(a, Action::GoTab(_))
            && let Some(range) = &tab_range
        {
            if !tabs_done {
                prefix_rows.push(row(range.clone(), "Go to Tab".into(), None));
                tabs_done = true;
            }
            continue;
        }
        prefix_rows.push(row(keys.join("  "), a.title(), Some(*a)));
    }
    prefix_rows.push(row(prefix.clone(), "Send Prefix to the Shell".into(), None));
    out.push(Section { title: format!("PREFIX · press {prefix}, then"), rows: prefix_rows });

    let mut direct: Vec<(String, Action)> = app.keymap.direct_map.iter().map(|(k, a)| (k.to_string(), *a)).collect();
    direct.sort_by_key(|(k, _)| k.clone());
    let mut global_rows = Vec::new();
    let tab_range = app.keymap.tab_range(false);
    let mut tabs_done = false;
    for (k, a) in direct {
        if matches!(a, Action::GoTab(_))
            && let Some(range) = &tab_range
        {
            if !tabs_done {
                global_rows.push(row(range.clone(), "Go to Tab".into(), None));
                tabs_done = true;
            }
            continue;
        }
        // Shell keys reach the shell in a terminal (`keys.shell_first`).
        let title = if app.keymap.shell_first.iter().any(|c| c.to_string() == k) {
            format!("{} (not in terminals)", a.title())
        } else {
            a.title()
        };
        global_rows.push(row(k, title, Some(a)));
    }
    out.push(Section { title: "GLOBAL".into(), rows: global_rows });

    let plain = |pairs: &[(&str, &str)]| -> Vec<Row> {
        pairs.iter().map(|(k, d)| row((*k).into(), (*d).into(), None)).collect()
    };
    out.push(Section {
        title: "HOME".into(),
        rows: {
            let mut rows = plain(&[
                ("↑ ↓  j k", "select project"),
                ("⏎  double-click", "open a terminal in the project"),
                ("→  ⏎", "pin to top ★ · more actions ⋯ (← → choose)"),
                ("/", "search projects"),
                ("● 3  ✓  ↑ ↓  …", "uncommitted changes · clean · commits to push / pull · checking"),
                (
                    "t",
                    if app.cfg.terminal.project_picker {
                        "new terminal: pick a folder (home first)"
                    } else {
                        "terminal in home folder"
                    },
                ),
                ("o", "open folder in file manager"),
                ("T", "run a task of the project (npm scripts, cargo, make, just)"),
                ("w", "save open tabs as a workspace"),
                ("a", "add a project or a folder to scan (tab picks the mode)"),
                ("⋯  remove", "Remove from list: hide a project for good (a adds it back)"),
                ("r  R", "rescan projects · refresh AI usage"),
                ("m  s", "system · settings"),
                ("p  ?  q", "commands · help · quit"),
            ]);
            for (_, l) in app.quick_launchers() {
                rows.push(row(l.key.clone(), format!("run {} in the project", l.command), None));
            }
            rows
        },
    });

    // The question a new tab or split asks (`terminal.project_picker`).
    if app.cfg.terminal.project_picker {
        out.push(Section {
            title: "PROJECT PICKER · new tab, split".into(),
            rows: plain(&[
                ("⏎", "the first row: the current folder"),
                ("type", "filter, or a full folder path"),
                ("↑ ↓  wheel", "select"),
                ("esc", "cancel, nothing is started"),
            ]),
        });
    }

    out.push(Section {
        title: "SYSTEM".into(),
        rows: plain(&[
            ("↑ ↓  pgup pgdn", "select process"),
            ("c m p n", "sort by cpu · mem · pid · name"),
            ("/", "filter"),
            ("K  del", "terminate (asks first)"),
            ("esc", "back"),
        ]),
    });

    out.push(Section {
        title: "MOUSE".into(),
        rows: plain(&[
            ("click", "everything: tabs, rows, buttons, settings"),
            ("◫ ⊟ ⤢ ✕", "pane buttons: split right · split down · zoom · close (focused or hovered pane)"),
            ("double-click title", "zoom / restore the pane"),
            ("middle-click tab", "close the tab"),
            ("drag border", "resize panes"),
            ("drag pane title", "move the pane: swap, beside another, along an edge, into another tab"),
            ("drag text", "select (copied on release)"),
            ("right-click", "paste into terminal"),
            ("ctrl+click", "open a link or file:line (underlined while ctrl is held)"),
            ("wheel", "scroll history / lists"),
            ("shift+drag", "select even when the app captures the mouse"),
        ]),
    });
    // The config file's location and where the keys are changed: rows of their own, below the groups.
    let config = util::tilde(&app.paths.config);
    let mut rows = plain(&[("config", &config), ("change keys", "Settings → Key bindings")]);
    // It has no default key, and it is the keyboard way to clear an error notification, which stays until then. A
    // bound one has its row above.
    if !by_action.iter().any(|(a, _)| *a == Action::Notifications)
        && !app.keymap.direct_map.values().any(|a| *a == Action::Notifications)
    {
        let desc = format!("{}: read, copy and clear them", Action::Notifications.title());
        rows.insert(0, row("palette".into(), desc, Some(Action::Notifications)));
    }
    out.push(Section { title: String::new(), rows });
    out
}

/// The sections that keep rows matching `query` (key or description, case-insensitive). A section
/// without a matching row is dropped, so its header goes with it.
pub fn filter(sections: Vec<Section>, query: &str) -> Vec<Section> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return sections;
    }
    sections
        .into_iter()
        .filter_map(|s| {
            let rows: Vec<Row> = s
                .rows
                .into_iter()
                .filter(|r| r.key.to_lowercase().contains(&q) || r.desc.to_lowercase().contains(&q))
                .collect();
            (!rows.is_empty()).then_some(Section { title: s.title, rows })
        })
        .collect()
}

/// Columns the box is laid out in at this screen width.
fn column_count(screen_w: u16) -> usize {
    if screen_w >= 170 {
        3
    } else if screen_w >= 120 {
        2
    } else {
        1
    }
}

/// Splits the sections (in order, each whole) into `k` columns so that the tallest one is as short
/// as it can be. `heights[i]` is the height of section `i` without the gaps between sections.
fn split(heights: &[usize], k: usize) -> Vec<Range<usize>> {
    let n = heights.len();
    if n == 0 {
        return Vec::new();
    }
    let k = k.clamp(1, n);
    // A column holding sections `a..b` is their heights plus one gap between each two of them.
    let cost = |a: usize, b: usize| heights[a..b].iter().sum::<usize>() + (b - a - 1);
    // best[j][i]: the shortest tallest column when the first `i` sections fill `j` columns.
    const NONE: usize = usize::MAX;
    let mut best = vec![vec![NONE; n + 1]; k + 1];
    let mut from = vec![vec![0usize; n + 1]; k + 1];
    best[0][0] = 0;
    for j in 1..=k {
        for i in j..=n {
            for p in (j - 1)..i {
                if best[j - 1][p] == NONE {
                    continue;
                }
                let c = best[j - 1][p].max(cost(p, i));
                if c < best[j][i] {
                    best[j][i] = c;
                    from[j][i] = p;
                }
            }
        }
    }
    let mut out = Vec::with_capacity(k);
    let mut end = n;
    for j in (1..=k).rev() {
        let start = from[j][end];
        out.push(start..end);
        end = start;
    }
    out.reverse();
    out
}

/// The box and its columns for `sections` inside `area`; `None` when the area is too small for
/// the key list (the overlay then says so). Long descriptions wrap onto continuation lines so no
/// explanation is cut off at any window size.
pub fn geometry(area: Rect, sections: &[Section]) -> Option<Geometry> {
    let k = column_count(area.width).min(sections.len()).max(1);

    // The key column fits the longest key (cut at KEY_MAX) and keeps KEY_GAP blank columns after it.
    let longest_key = sections.iter().flat_map(|s| &s.rows).map(|r| util::width(&r.key)).max().unwrap_or(0);
    let mut key_text = longest_key.min(KEY_MAX);
    // Size the box to the longest description (up to the screen) so descriptions fit on one line where
    // there is room and wrap only when a column is narrower.
    let desc_w_want = sections.iter().flat_map(|s| &s.rows).map(|r| util::width(&r.desc)).max().unwrap_or(0);
    let w = if k == 1 {
        let natural = (4 + 1 + key_text + KEY_GAP + desc_w_want).clamp(78, 92);
        u16::try_from(natural).unwrap_or(u16::MAX).min(area.width.saturating_sub(2))
    } else {
        let natural = 4 + k * (1 + key_text + KEY_GAP + desc_w_want) + (k - 1) * usize::from(GAP);
        u16::try_from(natural).unwrap_or(u16::MAX).min(area.width.saturating_sub(4))
    };
    // One column scrolls, so it keeps a compact box; several columns use the whole height.
    let h = if k == 1 { area.height.saturating_sub(2).min(40) } else { area.height.saturating_sub(2) };
    if w < 30 || h < 6 {
        return None;
    }
    let rect = {
        let w = w.min(area.width);
        let h = h.min(area.height);
        Rect::new(area.x + (area.width - w) / 2, hud::box_top(area, h), w, h)
    };
    // Inside the border: a one-column padding on each side; the footer takes the last row.
    let inner_w = w.saturating_sub(4);
    let rows = usize::from(h.saturating_sub(3));
    let col_w = inner_w.saturating_sub((k as u16 - 1) * GAP) / k as u16;
    // A narrow column keeps room for a description: each section sizes its own key column so short-key
    // sections (PREFIX, GLOBAL) give the description more room, while `geo.key_w` records the widest one.
    let max_key_text = usize::from(col_w).saturating_sub(1 + KEY_GAP + DESC_MIN);
    key_text = key_text.min(max_key_text);
    let key_w = u16::try_from(key_text + KEY_GAP).unwrap_or(u16::MAX);
    let sec_key_ws: Vec<u16> = sections
        .iter()
        .map(|s| {
            let longest = s.rows.iter().map(|r| util::width(&r.key)).max().unwrap_or(0).min(KEY_MAX).min(max_key_text);
            u16::try_from(longest + KEY_GAP).unwrap_or(u16::MAX)
        })
        .collect();

    // Wrap every row's description to its section's description width before balancing the columns.
    let wrapped: Vec<Vec<Vec<String>>> = sections
        .iter()
        .zip(&sec_key_ws)
        .map(|(s, &kw)| {
            let desc_w = usize::from(col_w.saturating_sub(1 + kw)).max(1);
            s.rows
                .iter()
                .map(|r| {
                    let lines = crate::ui::overlay::wrap_text(&r.desc, desc_w);
                    if lines.is_empty() { vec![String::new()] } else { lines }
                })
                .collect()
        })
        .collect();
    let heights: Vec<usize> = sections
        .iter()
        .zip(&wrapped)
        .map(|(s, rows)| usize::from(!s.title.is_empty()) + rows.iter().map(Vec::len).sum::<usize>())
        .collect();
    let ranges = split(&heights, k);

    // Selectable rows are numbered in reading order: the columns hold the sections in order.
    let mut sel = 0;
    let mut columns: Vec<Vec<Line>> = Vec::with_capacity(ranges.len().max(1));
    for range in &ranges {
        let mut lines = Vec::new();
        for (idx, si) in range.clone().enumerate() {
            let section = &sections[si];
            let kw = sec_key_ws[si];
            if idx > 0 {
                lines.push(Line::Gap);
            }
            if !section.title.is_empty() {
                lines.push(Line::Header(section.title.clone()));
            }
            for (r, parts) in section.rows.iter().zip(&wrapped[si]) {
                let s = r.action.map(|_| {
                    sel += 1;
                    sel - 1
                });
                lines.push(Line::Row { key: r.key.clone(), desc: parts[0].clone(), key_w: kw, sel: s });
                for cont in &parts[1..] {
                    lines.push(Line::Wrap { desc: cont.clone(), key_w: kw, sel: s });
                }
            }
        }
        columns.push(lines);
    }
    if columns.is_empty() {
        columns.push(Vec::new());
    }
    Some(Geometry { rect, col_w, key_w, rows, columns })
}

impl App {
    /// The reference rows that match `query`.
    pub fn help_sections(&self, query: &str) -> Vec<Section> {
        filter(sections(self), query)
    }

    /// The actions of the selectable rows, in the order they are drawn.
    pub fn help_actions(&self, query: &str) -> Vec<Action> {
        self.help_sections(query).iter().flat_map(|s| s.rows.iter().filter_map(|r| r.action)).collect()
    }

    /// The layout at the size of the last frame (`App::size`).
    pub fn help_geometry(&self, query: &str) -> Option<Geometry> {
        geometry(Rect::new(0, 0, self.size.0, self.size.1), &self.help_sections(query))
    }

    /// Scrolls the list so that the selected row (including any wrapped lines) is on screen.
    pub fn help_follow(&self, st: &mut HelpState) {
        let Some(g) = self.help_geometry(&st.query) else { return };
        let total = g.max_scroll() + g.rows;
        if let Some((_, first, last)) = g.line_span_of(st.selected) {
            st.scroll = hud::scroll_range(st.scroll, first, last, g.rows, total);
        } else {
            st.scroll = st.scroll.min(g.max_scroll());
        }
    }

    /// Runs the selectable row `sel` and closes the overlay; `false` when there is no such row.
    pub fn help_run(&mut self, query: &str, sel: usize) -> bool {
        let Some(action) = self.help_actions(query).get(sel).copied() else { return false };
        self.overlay = None;
        self.run(action);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_keeps_sections_in_order_and_balances_height() {
        // 5, 1, 4, 2, 3 lines (gaps between sections count): the cut after the second section leaves
        // columns of 7 and 11 lines, the tallest one is the least of the possible cuts.
        let heights = [5, 1, 4, 2, 3];
        let cols = split(&heights, 2);
        assert_eq!(cols, vec![0..2, 2..5]);
        // Heights 3, 3, 3 in three columns: one each; a single column keeps them all.
        assert_eq!(split(&[3, 3, 3], 3), vec![0..1, 1..2, 2..3]);
        assert_eq!(split(&[3, 3, 3], 1), vec![0..3]);
        assert!(split(&[], 2).is_empty());
    }

    #[test]
    fn key_column_fits_the_longest_key_with_a_gap() {
        let row = |k: &str, d: &str| Row { key: k.into(), desc: d.into(), action: None };
        let sections = vec![Section {
            title: "MOUSE".into(),
            rows: vec![row("double-click title", "zoom / restore the pane"), row("ctrl+click", "open")],
        }];
        // The longest key (18 columns) and its two blank columns.
        let g = geometry(Rect::new(0, 0, 160, 45), &sections).expect("fits");
        assert_eq!(usize::from(g.key_w), "double-click title".len() + KEY_GAP);
        // One column (110 wide) gives the same width.
        assert_eq!(usize::from(geometry(Rect::new(0, 0, 110, 30), &sections).expect("fits").key_w), 20);
        // A key longer than KEY_MAX takes the cap, and the column keeps its gap.
        let long = vec![Section { title: "X".into(), rows: vec![row(&"k".repeat(40), "d")] }];
        let g = geometry(Rect::new(0, 0, 160, 45), &long).expect("fits");
        assert_eq!(usize::from(g.key_w), KEY_MAX + KEY_GAP);
        // A narrow box gives the key column less, so a description keeps DESC_MIN columns.
        let g = geometry(Rect::new(0, 0, 34, 20), &long).expect("fits");
        assert!(g.col_w - g.key_w > DESC_MIN as u16, "{g:?}");
    }

    /// The box never covers the top bar (row 0) when a row is free above it, and keeps a row free below too.
    #[test]
    fn the_box_leaves_the_top_bar_and_a_row_below_free() {
        let row = |k: &str, d: &str| Row { key: k.into(), desc: d.into(), action: None };
        let sections = vec![Section { title: "A".into(), rows: vec![row("x", "one")] }];
        // 110x30: one column, 28 rows tall, the box starts on row 1 (row 0 is the top bar).
        let g = geometry(Rect::new(0, 0, 110, 30), &sections).expect("fits");
        assert_eq!((g.rect.y, g.rect.height), (1, 28));
        assert_eq!(g.rect.bottom(), 29, "row 29 stays free below");
    }

    #[test]
    fn filter_drops_sections_without_a_matching_row() {
        let row = |k: &str, d: &str| Row { key: k.into(), desc: d.into(), action: None };
        let sections = vec![
            Section { title: "A".into(), rows: vec![row("ctrl+s", "split right")] },
            Section { title: "B".into(), rows: vec![row("x", "close")] },
        ];
        let kept = filter(sections.clone(), "SPLIT");
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].title, "A");
        assert_eq!(kept[0].rows.len(), 1);
        // The key text matches too; a header never does.
        assert_eq!(filter(sections.clone(), "ctrl").len(), 1);
        assert!(filter(sections.clone(), "B").is_empty());
        assert_eq!(filter(sections, "  ").len(), 2);
    }
}
