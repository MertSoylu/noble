//! Drawing layer: top strip, views, status bar, notifications, overlays.

mod boot;
mod bridge;
mod duel;
pub mod hud;
mod inbox;
pub(crate) mod overlay;
mod picker;
mod settings;
mod system;
pub(crate) mod terminal;

pub use settings::settings_width;
pub use terminal::{PaneButton, pane_outline};

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::app::{AgentState, App, Hit, ToastLevel, View};
use crate::keys::Action;
use crate::term::TabAlert;
use crate::util;

/// Replaces every 24-bit color in the frame with the nearest of the 256-color palette, for a terminal
/// without truecolor (`util::lacks_truecolor`). Runs after `draw`, so themes and pane colors stay RGB.
pub fn to_256_colors(buf: &mut Buffer) {
    use ratatui::style::Color;
    let map = |c: Color| match c {
        Color::Rgb(r, g, b) => Color::Indexed(crate::theme::rgb_to_256(r, g, b)),
        other => other,
    };
    for cell in buf.content.iter_mut() {
        let (fg, bg) = (map(cell.fg), map(cell.bg));
        cell.set_fg(fg).set_bg(bg);
    }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    app.size = (area.width, area.height);
    app.sync_layout();
    app.fx.set_enabled(app.anim_on());
    let mut hits = std::mem::take(&mut app.hits);
    hits.clear();
    let buf = f.buffer_mut();
    hud::clear(buf, area, &app.theme);

    let boot_ms = boot::elapsed(app);
    if let Some(ms) = boot_ms
        && boot::covers(ms)
    {
        boot::draw(buf, area, app, ms);
        app.hits = hits;
        return;
    }

    app.fx.observe_home(app.view == View::Bridge);
    // Focus mode on a terminal tab hides both bars; they are drawn over the content when revealed
    // (`App::focus_reveal`), after the panes, so the panes keep their size.
    let focus = app.focus_mode_active();
    let (reveal_top, reveal_bottom) = app.focus_reveal();
    if !focus {
        top_bar(buf, Rect::new(0, 0, area.width, 1.min(area.height)), app, &mut hits);
    }
    let body = app.body();
    let cursor = match app.view {
        View::Bridge => {
            bridge::draw(buf, body, app, &mut hits);
            None
        }
        View::System => {
            system::draw(buf, body, app, &mut hits);
            None
        }
        View::Settings => {
            settings::draw(buf, body, app, &mut hits);
            None
        }
        View::Term(i) => terminal::draw(buf, body, app, i, &mut hits),
    };
    let cursor = slide(buf, body, app).then_some(cursor).flatten();
    // A dragged pane shows where a release puts it, over the panes and the tab strip.
    terminal::drop_preview(buf, app, &hits);
    // A revealed bar in focus mode is a blocker first: its empty cells must not reach the pane hits under it.
    if focus && reveal_top && area.height >= 1 {
        hits.push((Rect::new(0, 0, area.width, 1), Hit::Bar));
        top_bar(buf, Rect::new(0, 0, area.width, 1), app, &mut hits);
    }
    if reveal_bottom && area.height >= 2 {
        if focus {
            hits.push((Rect::new(0, area.height - 1, area.width, 1), Hit::Bar));
        }
        status_bar(buf, Rect::new(0, area.height - 1, area.width, 1), app, &mut hits);
    }
    // The chip sits on the top row, which a revealed top bar covers (the bottom bar comes with the top one).
    if focus && !reveal_top {
        focus_alert(buf, area, app, &mut hits);
    }
    update_notice(buf, area, app, &mut hits, reveal_bottom);
    toasts(buf, area, app, &mut hits);
    app.fx.observe_overlay(app.overlay.is_some());
    overlay::draw(buf, area, app, &mut hits);
    hover(buf, app, &hits);
    // The boot's closing iris opens over the finished frame.
    if let Some(ms) = boot_ms {
        boot::draw(buf, area, app, ms);
    }
    app.hits = hits;
    app.relink_after_layout();
    if app.overlay.is_none()
        && boot_ms.is_none()
        && let Some((x, y)) = cursor
    {
        f.set_cursor_position((x, y));
    }
}

/// The page's order in the tab strip: determines the transition direction.
fn view_order(v: View) -> usize {
    match v {
        View::Bridge => 0,
        View::System => 1,
        View::Term(i) => 2 + i,
        View::Settings => usize::MAX,
    }
}

/// Starts the transition and applies the scroll when the page changed. `true` when there is none.
fn slide(buf: &mut Buffer, body: Rect, app: &mut App) -> bool {
    let body = body.intersection(buf.area);
    let previous = app.drawn_view.replace(app.view).filter(|&prev| prev != app.view);
    if previous.is_some() {
        app.tip_turn += 1;
    }
    if !app.anim_on() {
        app.last_body = None;
        app.slide = None;
        return true;
    }
    if let Some(prev) = previous {
        let dir = if view_order(app.view) > view_order(prev) { 1 } else { -1 };
        app.slide = app.last_body.take().filter(|b| b.area == body).map(|from| crate::app::Slide {
            from,
            dir,
            started: std::time::Instant::now(),
        });
    }
    // Keep one unshifted frame for the next transition. Reuse its storage during PTY output.
    let current = app.last_body.get_or_insert_with(|| Buffer::empty(body));
    current.resize(body);
    // App::body spans the full width, including in focus mode.
    let start = usize::from(body.y.saturating_sub(buf.area.y)) * usize::from(buf.area.width);
    for (dst, src) in current.content.iter_mut().zip(buf.content.iter().skip(start)) {
        dst.clone_from(src);
    }
    let Some(sl) = &app.slide else { return true };
    if sl.from.area != body {
        app.slide = None;
        return true;
    }
    let t = crate::app::ease(sl.started, crate::app::SLIDE_DURATION);
    let w = body.width as i32;
    // The new page comes from direction `dir`; the old one leaves the same way at the same speed.
    let shift = (sl.dir as f64 * (1.0 - t) * w as f64).round() as i32;
    for y in body.top()..body.bottom() {
        for x in body.left()..body.right() {
            let col = (x - body.x) as i32;
            let new_col = col - shift;
            let (src, sc) =
                if (0..w).contains(&new_col) { (&*current, new_col) } else { (&sl.from, new_col + sl.dir * w) };
            if (0..w).contains(&sc)
                && let (Some(from), Some(to)) = (src.cell((body.x + sc as u16, y)), buf.cell_mut((x, y)))
            {
                *to = from.clone();
            }
        }
    }
    false
}

/// Highlights the clickable item under the mouse: background on rows and buttons,
/// frame color on panels, line color on dividers.
fn hover(buf: &mut Buffer, app: &App, hits: &[(Rect, Hit)]) {
    let Some((x, y)) = app.hover else { return };
    if app.drag.is_some() && !matches!(app.drag_kind(), Some("divider")) {
        return;
    }
    let pos = ratatui::layout::Position { x, y };
    let found = hits.iter().rev().find(|(r, _)| r.contains(pos));
    // A new item under the mouse fades its highlight in.
    let fade = app.fx.observe_hover(found.map(|(r, _)| *r));
    let Some((rect, hit)) = found else { return };
    let th = &app.theme;
    let mix = crate::theme::Theme::mix;
    match hit {
        Hit::Backdrop | Hit::Inert | Hit::Bar | Hit::Pane { .. } | Hit::PaneTitle(_) | Hit::ScrollTrack { .. } => {}
        Hit::Divider { .. } => {
            // Draggable edge: highlight the shared frame line (not the title text on it).
            hud::tint_frame(buf, hud::Outline::closed(*rect), th.accent);
        }
        Hit::PaneSplit { .. } | Hit::PaneZoom(_) | Hit::PaneClose(_) => {
            // A pane button (" ◫", " ✕ "): the glyph turns into a small chip, close in the error color.
            // Inverted, so the glyph stays readable in every theme (the error or accent color as text
            // on the hover background is too faint in some of them). Many fonts draw these symbols wider
            // than one cell, spilling into the cell on their right, so the chip covers the glyph and the
            // space after it (every button is followed by a space cell).
            let style = match hit {
                Hit::PaneClose(_) => Style::default().fg(th.bg).bg(th.crit),
                _ => Style::default().fg(th.on_accent).bg(th.accent),
            };
            for dx in 1..3u16 {
                if let Some(c) = buf.cell_mut((rect.x.saturating_add(dx), rect.y)) {
                    c.set_style(style);
                    if dx == 1 {
                        c.set_style(Style::default().add_modifier(Modifier::BOLD));
                    }
                }
            }
        }
        Hit::ScrollLive(_) => {
            // The "↓ live" chip keeps its colors (its text is chosen for its own background) and
            // underlines its label.
            for xx in rect.left() + 1..rect.right().saturating_sub(1) {
                if let Some(c) = buf.cell_mut((xx, rect.y)) {
                    c.modifier.insert(Modifier::UNDERLINED);
                }
            }
        }
        Hit::TermScheme(_) | Hit::ThemeOption(_) => {
            // A selector row keeps its own colors; a marker is placed on the left edge.
            if let Some(c) = buf.cell_mut((rect.x, rect.y)) {
                c.set_symbol("▌");
                c.set_fg(th.accent);
            }
        }
        _ if rect.height == 1 => {
            for xx in rect.left()..rect.right() {
                if let Some(c) = buf.cell_mut((xx, rect.y)) {
                    let bg = if fade < 1.0 { mix(c.bg, th.hover(), fade) } else { th.hover() };
                    c.set_bg(bg);
                }
            }
        }
        _ => {
            // Large clickable panels: the frame turns to the accent color.
            let edge = |xx: u16, yy: u16| {
                xx == rect.left() || xx == rect.right() - 1 || yy == rect.top() || yy == rect.bottom() - 1
            };
            for yy in rect.top()..rect.bottom() {
                for xx in rect.left()..rect.right() {
                    if edge(xx, yy)
                        && let Some(c) = buf.cell_mut((xx, yy))
                        && c.fg == th.line
                    {
                        c.set_fg(mix(th.line, th.accent, fade));
                    }
                }
            }
        }
    }
}

/// Height of the battery line: one row when there is room; 0 without a battery.
pub(crate) fn battery_rows(app: &App, avail: u16) -> u16 {
    match app.sensors.battery() {
        Some(_) if avail >= 6 => 1,
        _ => 0,
    }
}

/// Battery line, drawn like the RAM and disk gauges: "BAT  ━━━━━╸───  76%  3h 12m left". While charging ↯ follows
/// the percentage. The bar is left out when it would be shorter than 6 cells; the status is cut last.
pub(crate) fn battery_block(buf: &mut Buffer, area: Rect, app: &App) {
    use crate::battery::PowerState;
    let Some((b, eta)) = app.sensors.battery() else { return };
    if area.width < 16 || area.height == 0 {
        return;
    }
    let th = &app.theme;
    let color = battery_color(b, th);
    let pct = format!("{:.0}%", b.percent);
    let bolt = if b.state == PowerState::Charging { " ↯" } else { "" };
    let status = format!("  {}", crate::battery::short(b, eta));
    let (x, y, w) = (area.x, area.y, area.width);
    hud::put(buf, x, y, "BAT", th.dim().add_modifier(Modifier::BOLD), 5);
    let text_w = (util::width(&pct) + util::width(bolt) + util::width(&status)) as u16;
    let bar_w = w.saturating_sub(5 + text_w + 1);
    let tx = if bar_w >= 6 {
        hud::bar(buf, x + 5, y, bar_w, b.percent as f64, color, th);
        x + 5 + bar_w + 1
    } else {
        x + 5
    };
    let pct_style = Style::default().fg(color).add_modifier(Modifier::BOLD);
    let bolt_style = Style::default().fg(th.accent2).add_modifier(Modifier::BOLD);
    let room = area.right().saturating_sub(tx);
    hud::put_spans(buf, tx, y, &[(&pct, pct_style), (bolt, bolt_style), (&status, th.dim())], room);
}

/// Battery color: accent2 while charging, warning → critical as it drains on battery.
pub(crate) fn battery_color(b: &crate::battery::Battery, th: &crate::theme::Theme) -> ratatui::style::Color {
    use crate::battery::PowerState;
    match b.state {
        PowerState::Charging => th.accent2,
        PowerState::Full | PowerState::PluggedIn => th.ok,
        PowerState::Discharging if b.percent <= 15.0 => th.crit,
        PowerState::Discharging if b.percent <= 30.0 => th.warn,
        PowerState::Discharging => th.ok,
    }
}

fn clock_text(app: &App, seconds: bool) -> String {
    let now = app.now();
    let fmt = match (app.cfg.general.clock_24h, seconds) {
        (true, true) => "%H:%M:%S",
        (true, false) => "%H:%M",
        (false, true) => "%I:%M:%S %p",
        (false, false) => "%I:%M %p",
    };
    now.strftime(fmt).to_string()
}

/// One terminal tab of the top bar, measured before it is drawn.
struct TabCell {
    title: String,
    /// 1-based tab number for the first nine tabs (`alt+1`..`alt+9`), shown when `show_num`.
    num: Option<u8>,
    show_num: bool,
    /// The most urgent agent state among the panes (a dot before the title).
    dot: Option<(&'static str, Style)>,
    /// "⊞2": the pane count of a split tab, drawn only when `show_split` (there is room).
    split: Option<String>,
    show_split: bool,
    /// What happened in the background (after the title, in its own cell).
    mark: Option<(&'static str, Style)>,
    active: bool,
}

impl TabCell {
    /// Cells before the title: the edge bar, optional tab digit and its space, plus the agent dot and its space.
    fn lead(&self) -> u16 {
        1 + if self.show_num && self.num.is_some() { 2 } else { 0 } + if self.dot.is_some() { 2 } else { 0 }
    }

    /// Width of the tab including its close button and the cell after it.
    fn width(&self) -> u16 {
        let split = self.split.as_ref().filter(|_| self.show_split).map_or(0, |s| 1 + util::width(s) as u16);
        // Title, a space before the close button, "×" and the closing cell.
        self.lead() + util::width(&self.title) as u16 + split + if self.mark.is_some() { 2 } else { 0 } + 3
    }
}

fn tab_cell(app: &App, i: usize, compact: bool, show_num: bool, working: &'static str) -> TabCell {
    let th = &app.theme;
    let tab = &app.tabs[i];
    let active = app.view == View::Term(i);
    // The most urgent agent state among the tab's panes leads the title as a one-cell dot
    // (two cells with its space; the title gives them up so the tab keeps its width).
    let state = match app.tab_agent_state(i) {
        // A program that reports busy work (OSC 9;4) marks its tab with the working glyph, also when the tab's only
        // agent just runs (`Running`) or when it has no agent at all.
        Some(AgentState::Running) | None if app.tab_busy(i) => Some(AgentState::Working),
        state => state,
    };
    let dot = state.map(|s| terminal::agent_glyph(s, working, th));
    let max = if compact { 12 } else { 24 } - if dot.is_some() { 2 } else { 0 };
    let panes = tab.panes().len();
    TabCell {
        title: util::truncate(&app.tab_title(i), max),
        num: (i < 9).then_some((i + 1) as u8),
        show_num,
        dot,
        split: (panes > 1).then(|| format!("⊞{panes}")),
        show_split: false,
        // The tab being viewed has seen everything.
        // A ◆ or ✗ marker is not repeated after the title when the dot already says the same of the agent.
        mark: tab_marker(tab, th)
            .filter(|_| {
                !active
                    && !matches!(
                        (tab.alert, state),
                        (Some(TabAlert::Notice), Some(AgentState::NeedsYou))
                            | (Some(TabAlert::Failed), Some(AgentState::Error))
                    )
            })
            .map(|(_, glyph, style)| (glyph, style)),
        active,
    }
}

/// A count chip of the tab strip ("‹N" before the window, "N›" after it): leading space, label and the
/// most urgent marker of the tabs it hides (inside the strip: after `‹N`, before `N›`), and a trailing space.
/// Returns the x after it.
#[allow(clippy::too_many_arguments)]
fn tab_chip(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    label: &str,
    mark: Option<(u8, &'static str, Style)>,
    mark_before: bool,
    limit: u16,
    th: &crate::theme::Theme,
) -> u16 {
    let dim = th.dim_on(th.raised);
    let mut spans = vec![(" ", dim)];
    if mark_before && let Some((_, glyph, style)) = mark {
        spans.push((glyph, style.bg(th.raised)));
        spans.push((" ", dim));
    }
    spans.push((label, dim));
    if !mark_before && let Some((_, glyph, style)) = mark {
        spans.push((" ", dim));
        spans.push((glyph, style.bg(th.raised)));
    }
    spans.push((" ", dim));
    hud::put_spans(buf, x, y, &spans, limit.saturating_sub(x))
}

/// The marker of a tab that had something happen in the background, with its rank: a notice or a
/// bell (◆), a failed command (✗), a long command that finished (✓), plain output (•).
fn tab_marker(tab: &crate::term::Tab, th: &crate::theme::Theme) -> Option<(u8, &'static str, Style)> {
    let bold = |c| Style::default().fg(c).add_modifier(Modifier::BOLD);
    match tab.alert {
        Some(TabAlert::Notice) => Some((3, "◆", bold(th.warn))),
        Some(TabAlert::Failed) => Some((2, "✗", bold(th.crit))),
        Some(TabAlert::Done) => Some((1, "✓", Style::default().fg(th.ok))),
        None if tab.activity => Some((0, "•", Style::default().fg(th.accent2))),
        None => None,
    }
}

/// The marker of a tab for the hidden-tabs chips and focus mode's alert chip: the more urgent of its
/// unseen background alert (`tab_marker`) and an agent that still needs the user or ended in an error,
/// so a waiting agent stays visible even after its tab was glanced at.
fn tab_chip_marker(app: &App, i: usize) -> Option<(u8, &'static str, Style)> {
    let th = &app.theme;
    let alert = tab_marker(&app.tabs[i], th);
    let bold = |c| Style::default().fg(c).add_modifier(Modifier::BOLD);
    let agent = match app.tab_agent_state(i) {
        Some(AgentState::NeedsYou) => Some((3, "◆", bold(th.warn))),
        Some(AgentState::Error) => Some((2, "✗", bold(th.crit))),
        _ => None,
    };
    match (alert, agent) {
        (Some(a), Some(b)) => Some(if b.0 > a.0 { b } else { a }),
        (a, b) => a.or(b),
    }
}

fn top_bar(buf: &mut Buffer, area: Rect, app: &App, hits: &mut Vec<(Rect, Hit)>) {
    if area.height == 0 {
        return;
    }
    let th = &app.theme;
    hud::fill(buf, area, Style::default().bg(th.raised));
    let y = area.y;
    // Home has its own clock. On very narrow screens give the active tab priority.
    let clock = if app.view == View::Bridge || (area.width < 40 && !app.tabs.is_empty()) {
        String::new()
    } else {
        format!(" {} ", clock_text(app, false))
    };
    let compact = area.width < 80;
    let brand = if app.dev { " NOBLE dev " } else { " NOBLE " };
    // The new-tab button and a space after the strip.
    let tail = 4u16;
    // Terminal tabs: measured first without digits (except while the prefix is armed, which always shows
    // digits on the first nine tabs). If they do not all fit beside the full fixed tab words, those fixed
    // tabs switch to their glyphs so the user's tabs get the room.
    let mut cells: Vec<TabCell> = (0..app.tabs.len())
        .map(|i| tab_cell(app, i, compact, app.prefix_armed, terminal::working_glyph(app, &app.tabs[i].panes())))
        .collect();
    let tabs_total: u16 = cells.iter().map(TabCell::width).sum();
    let glyph_fixed = compact || {
        let start_words = area.x
            + util::width(brand) as u16
            + 1
            + util::width(" Home ") as u16
            + util::width(" System ") as u16
            + util::width(" │") as u16;
        let right_words = util::width(&clock) as u16 + util::width(" ⚙ Settings ") as u16 + 1;
        let limit_words = area.right().saturating_sub(right_words);
        !cells.is_empty() && start_words + tabs_total + tail > limit_words
    };
    let settings_label = if glyph_fixed { " ⚙ " } else { " ⚙ Settings " };
    let right_w = util::width(&clock) as u16 + util::width(settings_label) as u16 + 1;
    let limit = area.right().saturating_sub(right_w);

    let tab_style = |active: bool| {
        if active { th.accent_bold().bg(th.sel_bg) } else { th.dim_on(th.raised) }
    };
    let mut x = hud::put(buf, area.x, y, brand, th.chip(), limit);
    x += 1;
    // Glyph fixed tabs when narrow or when the user's tabs need the room.
    let fixed = [
        (View::Bridge, if glyph_fixed { "⌂" } else { "Home" }, Hit::TabBridge),
        (View::System, if glyph_fixed { "▤" } else { "System" }, Hit::TabSystem),
    ];
    for (view, label, hit) in fixed {
        let start = x;
        x = hud::put(buf, x, y, &format!(" {label} "), tab_style(app.view == view), limit.saturating_sub(x));
        hits.push((Rect::new(start, y, x - start, 1), hit));
    }
    x = hud::put(buf, x, y, " │", th.line().bg(th.raised), limit.saturating_sub(x));
    // Terminal tabs: a window of tabs that always includes the active one. Tabs before the window
    // are summarized as "‹N", tabs after it as "N›".
    let widths: Vec<u16> = cells.iter().map(TabCell::width).collect();
    let n = cells.len();
    // A chip's marker is the most urgent one among the tabs it hides, which may not be the active tab.
    let hidden_mark = |range: std::ops::Range<usize>| {
        range.filter(|i| app.view != View::Term(*i)).filter_map(|i| tab_chip_marker(app, i)).max_by_key(|m| m.0)
    };
    // Chip width: leading space, label, optional marker (space + glyph), and trailing space.
    let chip_width = |label: &str, mark: bool| 1 + util::width(label) as u16 + if mark { 2 } else { 0 } + 1;
    let chips = |lo: usize, hi: usize| {
        let left = if lo > 0 { chip_width(&format!("‹{lo}"), hidden_mark(0..lo).is_some()) } else { 0 };
        let right = if hi < n { chip_width(&format!("{}›", n - hi), hidden_mark(hi..n).is_some()) } else { 0 };
        left + right
    };
    let fits = |lo: usize, hi: usize| x + widths[lo..hi].iter().sum::<u16>() + chips(lo, hi) + tail <= limit;
    // Start with the active tab (it must show even when it is alone), then grow the window one tab at a
    // time, right and left in turn, while the tabs and their chips still fit.
    let (mut lo, mut hi) = cells.iter().position(|c| c.active).map_or((0, 0), |a| (a, a + 1));
    loop {
        let mut grew = false;
        if hi < n && fits(lo, hi + 1) {
            hi += 1;
            grew = true;
        }
        if lo > 0 && fits(lo - 1, hi) {
            lo -= 1;
            grew = true;
        }
        if !grew {
            break;
        }
    }
    let mut used = x + widths[lo..hi].iter().sum::<u16>();
    if lo == 0 && hi == n {
        // Tab numbers (1..9) appear when all tabs still fit with them (dropped before hiding a tab).
        if !app.prefix_armed {
            let digits_w = 2 * n.min(9) as u16;
            if used + digits_w + tail <= limit {
                for c in cells.iter_mut().take(9) {
                    c.show_num = true;
                }
                used += digits_w;
            }
        }
        // Split counts are the first thing to go: they only appear in what the tabs leave free,
        // the active tab's first (and only that one in compact mode).
        let mut slack = limit.saturating_sub(used + tail);
        let mut order: Vec<usize> = (0..cells.len()).collect();
        order.sort_by_key(|i| !cells[*i].active);
        for i in order {
            let c = &mut cells[i];
            let Some(split) = &c.split else { continue };
            let w = 1 + util::width(split) as u16;
            if (!compact || c.active) && w <= slack {
                c.show_split = true;
                slack -= w;
            }
        }
    }
    app.fx.observe_tabs(
        &cells
            .iter()
            .enumerate()
            .map(|(i, c)| (app.tabs[i].id, app.tabs[i].alert, c.width(), c.active))
            .collect::<Vec<_>>(),
    );
    // A closed tab's place closes up: a shrinking gap where it was.
    let gap = app.fx.tab_gap();
    let put_gap = |buf: &mut Buffer, x: u16, at: usize| match gap {
        Some((i, w)) if i == at => {
            hud::put(buf, x, y, &" ".repeat(w as usize), Style::default().bg(th.raised), limit.saturating_sub(x))
        }
        _ => x,
    };
    if lo > 0 {
        let start = x;
        x = tab_chip(buf, x, y, &format!("‹{lo}"), hidden_mark(0..lo), false, limit, th);
        // The chip lists the hidden tabs in the command palette, like the "N›" chip.
        if x > start {
            hits.push((Rect::new(start, y, x - start, 1), Hit::HiddenTabs));
        }
    }
    for (i, c) in cells.iter().enumerate().take(hi).skip(lo) {
        x = put_gap(buf, x, i);
        let id = app.tabs[i].id;
        // A new tab grows open: everything past its current width is cut off.
        let end = (x + app.fx.tab_width(id, c.width())).min(limit);
        let room = |x: u16| end.saturating_sub(x);
        // A background tab that just got a marker flashes in the marker's color.
        let flash = app
            .fx
            .raw(crate::app::fx::Fx::TabFlash(id))
            .map_or(0.0, |t| (1.0 - t) * (0.5 + 0.5 * (std::f64::consts::TAU * 2.0 * t).cos()));
        let mark_color = c.mark.and_then(|(_, s)| s.fg).unwrap_or(th.accent2);
        let bg = if c.active { th.sel_bg } else { crate::theme::Theme::mix(th.raised, mark_color, 0.4 * flash) };
        let base = tab_style(c.active).bg(bg);
        let start = x;
        x = hud::put(buf, x, y, &" ".repeat(c.lead() as usize), base, c.lead().min(room(x)));
        if c.active {
            // Edge bars: the active tab is more than a color.
            hud::put(buf, start, y, "▌", Style::default().fg(th.accent).bg(th.bg), room(start).min(1));
        }
        let mut lx = start + 1;
        if c.show_num
            && let Some(num) = c.num
        {
            hud::put(buf, lx, y, &num.to_string(), th.dim_on(bg), room(lx).min(1));
            lx += 2;
        }
        if let Some((glyph, style)) = c.dot {
            hud::put(buf, lx, y, glyph, style.bg(bg), room(lx).min(1));
        }
        x = hud::put(buf, x, y, &c.title, base, room(x));
        if let Some(split) = c.split.as_ref().filter(|_| c.show_split) {
            x = hud::put(buf, x, y, " ", base, room(x).min(1));
            x = hud::put(buf, x, y, split, th.dim_on(bg), room(x));
        }
        if let Some((glyph, style)) = c.mark {
            // The marker has its own cell after the title.
            x = hud::put(buf, x, y, " ", base, room(x).min(1));
            x = hud::put(buf, x, y, glyph, style.bg(bg), room(x).min(1));
        }
        x = hud::put(buf, x, y, " ", base, room(x).min(1));
        // The pointer on the tab's cells, its close cell included (on the top row), shows its close button, as on
        // the active tab. The next tab starts two or more cells past the close cell, so no neighbour is affected.
        let over = app.hover.is_some_and(|(hx, hy)| hy == y && (start..=x).contains(&hx));
        hits.push((Rect::new(start, y, x - start, 1), Hit::Tab(id)));
        let cx = x;
        // Other tabs leave the close cell blank, so their widths do not change with the pointer. The click
        // target stays on every tab: a click there is over the tab, so its "×" shows.
        let (close, close_style) = if c.active || over { ("×", th.dim_on(bg)) } else { (" ", base) };
        x = hud::put(buf, x, y, close, close_style, room(x).min(1));
        if x > cx {
            hits.push((Rect::new(cx, y, 1, 1), Hit::TabClose(id)));
        }
        if c.active {
            x = hud::put(buf, x, y, "▐", Style::default().fg(th.accent).bg(th.bg), room(x).min(1));
        } else {
            x = hud::put(buf, x, y, " ", Style::default().bg(th.raised), room(x).min(1));
        }
    }
    if gap.is_some_and(|(i, _)| i >= hi) {
        x = put_gap(buf, x, gap.map_or(0, |g| g.0));
    }
    if hi < n {
        let start = x;
        x = tab_chip(buf, x, y, &format!("{}›", n - hi), hidden_mark(hi..n), true, limit, th);
        // The chip lists the hidden tabs in the command palette.
        if x > start {
            hits.push((Rect::new(start, y, x - start, 1), Hit::HiddenTabs));
        }
    }
    let start = x;
    x = hud::put(buf, x, y, " + ", th.accent2().bg(th.sel_bg).add_modifier(Modifier::BOLD), limit.saturating_sub(x));
    if x > start {
        hits.push((Rect::new(start, y, x - start, 1), Hit::NewTab));
    }

    let rx = hud::put_right(buf, area.right(), y, &clock, Style::default().fg(th.fg).bg(th.raised));
    let sx = rx.saturating_sub(util::width(settings_label) as u16 + 1);
    hud::put(buf, sx, y, settings_label, tab_style(app.view == View::Settings), util::width(settings_label) as u16);
    hits.push((Rect::new(sx, y, util::width(settings_label) as u16, 1), Hit::TabSettings));
}

/// The pane button under the mouse, as a status bar hint: its glyph, what it does and the shortcut
/// that does the same in a pane ("◫ split right · ctrl+a v").
fn pane_button_hint(app: &App, hits: &[(Rect, Hit)]) -> Option<(String, String)> {
    let (x, y) = app.hover.filter(|_| app.overlay.is_none() && app.drag_kind().is_none())?;
    let pos = ratatui::layout::Position { x, y };
    let (_, hit) = hits.iter().rev().find(|(r, _)| r.contains(pos))?;
    let (button, pane) = terminal::PaneButton::of_hit(hit)?;
    let zoomed = app.tabs.iter().any(|t| t.zoomed && t.root.contains(pane));
    let what = button.what(zoomed);
    let text = match app.keymap.term_hint(button.action(), app.focused_locked()) {
        Some(key) => format!("{what} · {key}"),
        None => what.to_string(),
    };
    Some((button.glyph(zoomed).to_string(), text))
}

/// The keys that follow the prefix, from the keymap (the user's `prefix_bindings` included): an action
/// without a binding is not listed. Pane commands (split, close, zoom, focus) only in a terminal.
fn prefix_hints(app: &App) -> Vec<(String, String)> {
    let km = &app.keymap;
    let mut v: Vec<(String, String)> = Vec::new();
    let add = |v: &mut Vec<(String, String)>, action: Action, what: &str| {
        if let Some(k) = km.prefix_key(action) {
            v.push((k, what.to_string()));
        }
    };
    add(&mut v, Action::NewTab, "new tab");
    if matches!(app.view, View::Term(_)) {
        add(&mut v, Action::SplitRight, "split right");
        add(&mut v, Action::SplitDown, "split down");
        add(&mut v, Action::ClosePane, "close");
        add(&mut v, Action::Zoom, "zoom");
        add(&mut v, Action::FocusMode, "focus mode");
        // The four focus keys share one chip when they are the arrows.
        let arrows = [Action::FocusLeft, Action::FocusRight, Action::FocusUp, Action::FocusDown]
            .iter()
            .all(|a| km.prefix_key(*a).is_some_and(|k| matches!(k.as_str(), "←" | "→" | "↑" | "↓")));
        if arrows {
            v.push(("←↑↓→".into(), "move focus".into()));
        } else {
            add(&mut v, Action::FocusNext, "next pane");
        }
    } else if !app.tabs.is_empty() {
        match (km.prefix_key(Action::GoTab(1)), km.prefix_key(Action::GoTab(9))) {
            (Some(a), Some(b)) => v.push((format!("{a}…{b}"), "go to tab".into())),
            (Some(a), None) | (None, Some(a)) => v.push((a, "go to tab".into())),
            _ => {}
        }
    }
    if app.view != View::Bridge {
        add(&mut v, Action::Bridge, "home");
    }
    if app.view != View::Settings {
        add(&mut v, Action::Settings, "settings");
    }
    add(&mut v, Action::Palette, "commands");
    add(&mut v, Action::Help, "all keys");
    v
}

/// A few short hints for the context.
/// `shortcuts`: Home shows its shortcut rows beside the clock (new terminal, keyboard reference), so the bar leaves
/// those keys out.
fn hints(app: &App, shortcuts: bool) -> Vec<(String, String)> {
    let h = |k: &str, v: &str| (k.to_string(), v.to_string());
    if app.prefix_armed {
        return prefix_hints(app);
    }
    match app.view {
        View::Bridge => {
            // ⏎, the launchers (c, x) and "/ search" are already on the Projects
            // panel's buttons; only shortcuts not in the panel appear here.
            if app.bridge.filtering {
                return vec![h("type", "search"), h("↑↓", "select"), h("tab", "actions"), h("esc", "clear")];
            }
            if app.bridge.proj_act.is_some() {
                return vec![h("←→", "choose"), h("⏎", "apply"), h("esc", "back")];
            }
            // Hints are dropped from the end when the bar is narrow: "? keys" comes first so it survives longest.
            let mut v = vec![
                h("?", "keys"),
                h("a", "add"),
                h("t", "terminal"),
                h("r", "rescan"),
                h("s", "settings"),
                h("→", "pin / more"),
            ];
            if app.selected_project().is_some_and(|p| !p.tasks.is_empty()) && app.tasks_key_free() {
                v.insert(2, h("T", "run task"));
            }
            // A kept filter (after Enter, with no match) has no other way out: "esc clear" comes first.
            if shortcuts {
                v.retain(|(k, _)| k != "?" && k != "t");
            }
            if !app.bridge.filter.is_empty() {
                v.insert(0, h("esc", "clear"));
            }
            v
        }
        View::System => {
            if app.system.filtering {
                return vec![h("type", "filter"), h("⏎", "done"), h("esc", "clear")];
            }
            // "/ Filter" and "K Terminate" are buttons on the Processes panel. Esc clears a kept filter
            // first (see `system_key`), then returns to where System was opened from.
            let back = if !app.system.filter.is_empty() {
                "clear"
            } else if matches!(app.system_back, Some((View::Term(_) | View::Settings, _))) {
                "back"
            } else {
                "home"
            };
            vec![h("↑↓", "select"), h("c m p n", "sort"), h("esc", back)]
        }
        View::Settings => {
            if app.settings_filtering {
                return vec![h("type", "filter"), h("↑↓", "move"), h("⏎", "done"), h("esc", "clear")];
            }
            // A kept filter is cleared by esc first (see `settings_key`), then the page is left.
            let back = if app.settings_filter.is_empty() { "back" } else { "clear" };
            vec![h("↑↓", "move"), h("⏎", "change"), h("←→", "adjust"), h("/", "search"), h("esc", back)]
        }
        View::Term(_) if matches!(app.drag, Some(crate::app::Drag::Pane { moved: true, .. })) => {
            let what = match &app.drag {
                Some(crate::app::Drag::Pane { drop: Some(d), .. }) => app.drop_label(*d),
                Some(crate::app::Drag::Pane { pane, .. })
                    if app.hover.is_some_and(|(x, y)| app.drop_too_small(*pane, x, y)) =>
                {
                    "no room there".to_string()
                }
                _ => "nothing changes here".to_string(),
            };
            vec![("release".into(), what), h("esc", "cancel")]
        }
        View::Term(_) if app.search.is_some() => {
            vec![h("type", "search"), h("⏎ ↑", "older"), h("↓", "newer"), h("esc", "close")]
        }
        View::Term(_) if app.focused_pane().and_then(|id| app.panes.get(&id)).is_some_and(|p| p.is_exited()) => {
            vec![h("⏎", "restart"), h("x", "close"), (app.keymap.prefix.to_string(), "menu".into())]
        }
        View::Term(_) if app.pass_next.is_some() && app.pass_next == app.focused_pane() => {
            vec![h("any key", "goes to the app")]
        }
        View::Term(_) if app.focused_locked() => {
            let key = app.keymap.hint(Action::Passthrough).unwrap_or_default();
            vec![(key, "unlock keys".into()), (app.keymap.prefix.to_string(), "menu".into())]
        }
        // Scrolled back: a key typed into the pane returns to the newest output (and goes to the app).
        View::Term(_)
            if app.focused_pane().and_then(|id| app.panes.get(&id)).is_some_and(|p| p.scroll_offset() > 0) =>
        {
            let mut v = Vec::new();
            if let Some(key) = app.keymap.term_hint(Action::ScrollDown, app.focused_locked()) {
                v.push((key, "newer".into()));
            }
            v.extend([h("any key", "back to live"), (app.keymap.prefix.to_string(), "menu".into())]);
            v
        }
        View::Term(i) => {
            let mut v = vec![(app.keymap.prefix.to_string(), "menu".into())];
            if let Some(key) = app.keymap.term_hint(Action::Bridge, app.focused_locked()) {
                v.push((key, "home".into()));
            }
            // Borders only exist between panes: the hint is for tabs with a split.
            if app.tabs.get(i).is_some_and(|t| t.root.leaves().len() > 1) {
                v.push(h("drag border", "resize"));
            }
            v
        }
    }
}

/// Hints shown in turn on the status bar (lesser-known features), chosen for the screen: terminal
/// tips in a terminal, Home's on Home, the process list's on System, none on Settings. Shortcuts come
/// from the keymap, so a rebound key shows as bound and a tip whose action has no key is left out.
fn tips(app: &App) -> Vec<String> {
    let km = &app.keymap;
    let mut v = Vec::new();
    match app.view {
        View::Settings => return v,
        View::Term(_) => {
            v.push(match km.term_hint(Action::OpenLink, false) {
                Some(k) => format!("ctrl+click a URL or file:line to open it · {k} lists them"),
                None => "ctrl+click a URL or file:line in a terminal to open it".to_string(),
            });
            if let Some(k) = km.term_hint(Action::Search, false) {
                v.push(format!("{k} searches a terminal's scrollback"));
            }
            if let Some(k) = km.term_hint(Action::FocusMode, false) {
                v.push(format!("{k} toggles focus mode (bars hide; rest the pointer on the top row for tabs)"));
            }
            v.push(match km.term_hint(Action::Zoom, false) {
                Some(k) => format!("{k} or a double-click on its title zooms a pane"),
                None => "a double-click on its title zooms a pane".to_string(),
            });
            v.push("right-click a tab or a pane title for more".to_string());
        }
        View::Bridge => {
            v.extend([
                "press a to add a project or a folder of projects".to_string(),
                "right-click a tab or a project for more".to_string(),
                "w saves your open tabs as a workspace".to_string(),
            ]);
            // Windows also offers the schemes from Windows Terminal's settings; Linux/macOS the built-in ones.
            v.push(if cfg!(windows) {
                "Settings → Terminal colors: pick any Windows Terminal scheme".to_string()
            } else {
                "Settings → Terminal colors: pick a color scheme for the panes".to_string()
            });
        }
        View::System => {
            v.push("click a column title to sort by it · click it again to reverse".to_string());
        }
    }
    // The tab strip is on every screen with tabs to switch.
    v.push("drag a tab to reorder it · double-click to rename".to_string());
    v.push("background tab markers: ◆ needs you · ✗ failed · ✓ done".to_string());
    let mut switch = Vec::new();
    if let Some(range) = km.tab_range(false) {
        switch.push(range);
    }
    if let (Some(n), Some(p)) = (km.prefix_key(Action::NextTab), km.prefix_key(Action::PrevTab)) {
        switch.push(format!("{} {n} / {p}", km.prefix));
    }
    if !switch.is_empty() {
        v.push(format!("{} switch tabs", switch.join(" or ")));
    }
    v
}

/// The tip for the current screen (`None`: tips off, or none for this screen). It moves on with each
/// screen change, not with the clock. Until the prefix key has been used or the keyboard reference opened once, the
/// first tip is how to reach it, with the configured key; not beside Home's shortcut to the reference (`shortcuts`).
fn current_tip(app: &App, shortcuts: bool) -> Option<String> {
    if !app.cfg.general.show_tips || app.view == View::Settings {
        return None;
    }
    if !app.ui_state.data.prefix_used && !app.ui_state.data.help_seen && !shortcuts {
        return Some(format!("press {}, then ? for all keys", app.keymap.prefix));
    }
    let tips = tips(app);
    if tips.is_empty() {
        return None;
    }
    Some(tips[app.tip_turn % tips.len()].clone())
}

/// Where the update notice goes: its text, width and row. It always sits on the status bar's row (bottom
/// right), which no panel, button or shell line uses, so it never covers a frame or a button. The status
/// bar leaves room for it and drops its key hints whole rather than cut them.
struct NoticePlan {
    /// A new release (button: update) or the one-time hooks offer (button: enable).
    hooks: bool,
    button: &'static str,
    text: String,
    width: u16,
    y: u16,
}

const NOTICE_BUTTON: &str = " update ";
const OFFER_BUTTON: &str = " enable ";
const NOTICE_CLOSE: &str = " × ";

fn notice_plan(app: &App, area: Rect) -> Option<NoticePlan> {
    // A new release wins; the hooks offer waits until it is gone.
    let version = app.update_notice();
    if version.is_none() && !app.hooks_offer_notice() {
        return None;
    }
    if area.height < 6 || area.width < 30 || app.overlay.is_some() {
        return None;
    }
    let in_term = matches!(app.view, View::Term(_));
    let (hooks, button) = if version.is_some() { (false, NOTICE_BUTTON) } else { (true, OFFER_BUTTON) };
    let fixed = (1 + util::width(button) + util::width(NOTICE_CLOSE) + 1) as u16;
    let (long, short) = match version {
        Some(v) => (format!(" ↑ NOBLE {v} is available "), format!(" ↑ {v} ")),
        None => (" Show agent status in NOBLE? ".to_string(), " Agent status? ".to_string()),
    };
    // The long text only where it fits in half the row; a terminal tab always gets the short one, its shell and
    // status bar hints come first.
    let room = area.width.saturating_sub(fixed + 2) / 2;
    let text = if !in_term && util::width(&long) as u16 <= room { long } else { short };
    let width = fixed + util::width(&text) as u16;
    Some(NoticePlan { hooks, button, text, width, y: area.bottom().saturating_sub(1) })
}

/// Key chip and description: the key in the accent color, what it does dim.
fn hint_spans<'a>(
    k: &'a str,
    v: &'a str,
    th: &crate::theme::Theme,
    key_color: ratatui::style::Color,
) -> [(&'a str, Style); 3] {
    [
        (k, Style::default().fg(key_color).bg(th.raised).add_modifier(Modifier::BOLD)),
        (" ", Style::default().bg(th.raised)),
        (v, th.dim_on(th.raised)),
    ]
}

/// The one-row bottom bar: a mode badge (only while the prefix is armed), key hints, then the tip and the
/// palette shortcut on the right. Whatever does not fit is dropped from the end, never cut in half.
fn status_bar(buf: &mut Buffer, area: Rect, app: &App, hits: &mut Vec<(Rect, Hit)>) {
    let th = &app.theme;
    let base = Style::default().bg(th.raised);
    hud::fill(buf, area, base);
    let y = area.y;
    // The update notice takes the right end of this row on every view, so the hints stop short of it.
    let notice_w = notice_plan(app, Rect::new(area.x, 0, area.width, area.bottom())).map_or(0, |p| p.width + 1);
    let edge = area.right().saturating_sub(notice_w);
    // In a terminal a shell key or a locked pane's shortcut goes to the app: show one that works there.
    let palette = if matches!(app.view, View::Term(_)) {
        app.keymap.term_hint(Action::Palette, app.focused_locked())
    } else {
        app.keymap.hint(Action::Palette)
    };
    let key = palette.unwrap_or_else(|| format!("{} space", app.keymap.prefix));
    // Below 50 columns the chip is just the key (no "commands" word), and only when it fits.
    let wide = area.width >= 50;
    let right_w = (util::width(&key) + if wide { " commands ".len() } else { 0 }) as u16;
    let armed = app.prefix_armed;
    let avail = edge.saturating_sub(area.x);
    // Armed: the bar is all about the next key, so the palette shortcut steps aside.
    let show_right = !armed && if wide { avail >= right_w + 12 } else { avail >= right_w + 2 };
    let limit = if show_right { edge.saturating_sub(right_w + 2) } else { edge };
    if show_right {
        let start = edge.saturating_sub(right_w);
        let key_span = (key.as_str(), th.accent_bold().bg(th.sel_bg));
        let spans: &[(&str, Style)] =
            if wide { &[key_span, (" commands ", th.text().bg(th.sel_bg))] } else { &[key_span] };
        hud::put_spans(buf, start, y, spans, right_w);
        // The chip opens the palette, like its shortcut.
        hits.push((Rect::new(start, y, right_w, 1), Hit::Palette));
    }

    let dim = th.dim_on(th.raised);
    let mut x = area.x + 1;
    if armed {
        // A mode badge: reads as "the next key is a command", with the prefix key that started it.
        let badge = Style::default().fg(th.on_accent).bg(th.warn).add_modifier(Modifier::BOLD);
        x = hud::put(buf, x, y, " PREFIX ", badge, limit.saturating_sub(x));
        x = hud::put(buf, x, y, &format!(" {}  ", app.keymap.prefix), dim, limit.saturating_sub(x));
    }
    let hover = if armed { None } else { pane_button_hint(app, hits) };
    // Home's shortcut rows are drawn before this bar, so their hit targets tell whether they are on screen.
    let shortcuts = hits.iter().any(|(_, h)| *h == Hit::HomeAction(Action::Help));
    let pane_button = hover.is_some();
    let list = hover.map_or_else(|| hints(app, shortcuts), |h| vec![h]);
    let key_color = if armed { th.warn } else { th.accent };
    let sep = "  ·  ";
    let sep_w = util::width(sep) as u16;
    // "esc cancel" always keeps its place at the end while armed.
    let cancel_w = if armed { sep_w + 10 } else { 0 };
    let mut first = true;
    for (k, v) in &list {
        let need = (util::width(k) + 1 + util::width(v)) as u16 + if first { 0 } else { sep_w };
        if x + need + cancel_w > limit {
            break;
        }
        if !first {
            x = hud::put(buf, x, y, sep, dim, sep_w);
        }
        first = false;
        x = hud::put_spans(buf, x, y, &hint_spans(k, v, th, key_color), limit.saturating_sub(x));
    }
    if armed && x + cancel_w <= limit {
        x = hud::put(buf, x, y, sep, dim, sep_w);
        hud::put_spans(buf, x, y, &hint_spans("esc", "cancel", th, key_color), limit.saturating_sub(x));
    }
    // The tip shows only in the space left after the hints, with a gap on both sides.
    if !armed
        && !pane_button
        && let Some(tip) = current_tip(app, shortcuts)
    {
        let tip = format!("tip: {tip}");
        let tip_w = util::width(&tip) as u16;
        let right = limit.saturating_sub(1);
        if x + tip_w + 4 <= right {
            hud::put_right(buf, right, y, &tip, dim);
        }
    }
}

/// Focus mode's alert chip on the top row, the pane title row (" ◆ 2 "): the most urgent marker of the other
/// terminal tabs and how many of them have one. The top bar, where these show, is hidden in focus mode; a click
/// goes to the tab with that marker. The chip never covers a click target of that row (see `alert_slot`), and it
/// is not drawn when the window is too narrow.
fn focus_alert(buf: &mut Buffer, area: Rect, app: &App, hits: &mut Vec<(Rect, Hit)>) {
    const MIN_WIDTH: u16 = 20;
    let View::Term(current) = app.view else { return };
    let th = &app.theme;
    let mut count = 0usize;
    // The most urgent marker; the first tab wins a tie.
    let mut best: Option<(usize, u8, &'static str, Style)> = None;
    for i in (0..app.tabs.len()).filter(|i| *i != current) {
        let Some((rank, glyph, style)) = tab_chip_marker(app, i) else { continue };
        count += 1;
        if best.is_none_or(|(_, r, _, _)| rank > r) {
            best = Some((i, rank, glyph, style));
        }
    }
    let Some((tab, _, glyph, style)) = best else { return };
    if area.width < MIN_WIDTH || area.height == 0 {
        return;
    }
    let y = area.y;
    let base = th.dim_on(th.raised);
    let count = format!(" {count} ");
    let w = (1 + util::width(glyph) + util::width(&count)) as u16;
    let Some(x) = alert_slot(hits, area, y, w) else { return };
    let end = hud::put_spans(buf, x, y, &[(" ", base), (glyph, style.bg(th.raised)), (count.as_str(), base)], w);
    hits.push((Rect::new(x, y, end - x, 1), Hit::FocusAlert(app.tabs[tab].id)));
}

/// The rightmost place for a `w`-cell chip on row `y` of `area`, one cell short of the corner, where the chip covers
/// no click target of that row: a pane's buttons, a failed command's badge or a divider. A pane title is no target
/// for this (its text is chrome, and the chip may sit on it), and the cell beside a target stays free too, where a
/// button's bracket is. `None` when no such place is left on the row.
fn alert_slot(hits: &[(Rect, Hit)], area: Rect, y: u16, w: u16) -> Option<u16> {
    let blocked: Vec<(u16, u16)> = hits
        .iter()
        .filter(|(r, h)| r.y == y && r.width > 0 && !matches!(h, Hit::PaneTitle(_)))
        .map(|(r, _)| (r.x.saturating_sub(1), r.right().saturating_add(1)))
        .collect();
    let end = area.right().checked_sub(1)?;
    let mut x = end.checked_sub(w)?;
    while x >= area.x {
        let clear = blocked.iter().all(|&(from, to)| x + w <= from || x >= to);
        if clear {
            return Some(x);
        }
        x = x.checked_sub(1)?;
    }
    None
}

/// New version notice (or the hooks offer): bottom right, on the status bar's row on every view. `show` is
/// false while focus mode hides the status bar (the notice is drawn with it).
fn update_notice(buf: &mut Buffer, area: Rect, app: &App, hits: &mut Vec<(Rect, Hit)>, show: bool) {
    let plan = notice_plan(app, area);
    app.fx.observe_notice(plan.is_some());
    let Some(plan) = plan.filter(|_| show) else { return };
    let th = &app.theme;
    // When it appears the button pulses a few times to catch the eye.
    let button_bg = crate::theme::Theme::mix(th.accent2, th.fg, 0.45 * app.fx.notice_pulse());
    let (y, w) = (plan.y, plan.width);
    let x0 = area.right().saturating_sub(w);
    let bg = Style::default().bg(th.raised);
    let mut x = hud::put(buf, x0, y, "▌", Style::default().fg(th.accent2).bg(th.raised), 1);
    x = hud::put(buf, x, y, &plan.text, bg.fg(th.fg).add_modifier(Modifier::BOLD), w);
    x = hud::put(
        buf,
        x,
        y,
        plan.button,
        Style::default().fg(th.on_accent).bg(button_bg).add_modifier(Modifier::BOLD),
        w,
    );
    hits.push((Rect::new(x0, y, x - x0, 1), if plan.hooks { Hit::HooksOffer } else { Hit::Update }));
    let cx = x;
    x = hud::put(buf, x, y, NOTICE_CLOSE, th.dim_on(th.raised), w);
    hud::put(buf, x, y, " ", bg, 1);
    hits.push((Rect::new(cx, y, x - cx, 1), if plan.hooks { Hit::HooksOfferDismiss } else { Hit::UpdateDismiss }));
}

/// Most rows a notification takes; a longer text is cut at the end of the last one.
const TOAST_ROWS: usize = 3;

/// A notification's text as drawn on a screen `screen_w` wide: wrapped into at most `rows` rows (a longer one ends
/// in "…" on the last), each padded to the widest.
fn toast_lines(text: &str, screen_w: u16, rows: usize) -> Vec<String> {
    let width = (screen_w.saturating_sub(4).min(70) as usize).saturating_sub(3);
    let mut lines = overlay::wrap_text(text, width);
    if lines.len() > rows && rows > 0 {
        let rest = lines.split_off(rows - 1).join(" ");
        lines.push(util::truncate(&rest, width));
    }
    let widest = lines.iter().map(|l| util::width(l)).max().unwrap_or(0);
    lines.iter().map(|l| format!(" {} ", util::pad_right(l, widest))).collect()
}

/// Cells of a notification's countdown (each of its rows, which darken together as its time runs out).
pub(crate) fn toast_cells(text: &str, screen_w: u16) -> u16 {
    toast_lines(text, screen_w, TOAST_ROWS).first().map_or(0, |l| util::width(l) as u16)
}

/// The notifications, stacked upward from three rows above the bottom edge (the update notice is on the status
/// bar's row, below them).
fn toasts(buf: &mut Buffer, area: Rect, app: &App, hits: &mut Vec<(Rect, Hit)>) {
    let th = &app.theme;
    // The last row of the next notification up.
    let mut y = area.bottom().saturating_sub(3);
    for t in app.toasts.iter().rev() {
        // Rows left for it under the top bar and the pane titles.
        let room_rows = usize::from(y.saturating_sub(area.y + 1));
        if room_rows == 0 {
            break;
        }
        let color = match t.level {
            ToastLevel::Info => th.accent2,
            ToastLevel::Ok => th.ok,
            ToastLevel::Warn => th.warn,
            ToastLevel::Error => th.crit,
        };
        let lines = toast_lines(&t.text, area.width, TOAST_ROWS.min(room_rows));
        let Some(first) = lines.first() else { continue };
        let rows = lines.len() as u16;
        let top = y + 1 - rows;
        let w = util::width(first) as u16 + 1;
        // Slides in from the right edge, and out the same way once its time is up.
        let now = std::time::Instant::now();
        let shift = if app.fx.enabled() {
            let away = match t.expires_at() {
                Some(until) if now >= until => crate::app::fx::linear(until, crate::app::fx::TOAST_OUT).powi(2),
                _ => 1.0 - crate::app::fx::ease_out(crate::app::fx::linear(t.born, crate::app::fx::TOAST_IN)),
            };
            ((w + 1) as f64 * away).round() as u16
        } else {
            0
        };
        let x = area.right().saturating_sub(w + 1) + shift;
        let room = area.right().saturating_sub(x);
        for (row, line) in (top..).zip(&lines) {
            // The first row has the thick bar, so notifications stacked on each other stay apart.
            let bar = if row == top { "▌" } else { "▏" };
            hud::put(buf, x, row, bar, Style::default().fg(color).bg(th.raised), room.min(1));
            hud::put(buf, x + 1, row, line, Style::default().fg(th.fg).bg(th.raised), w.min(room.saturating_sub(1)));
        }
        if room > 0 {
            hits.push((Rect::new(x, top, w.min(room), rows), Hit::Toast(t.id)));
        }
        // Countdown: the time already spent darkens the toast from its right end (a sticky one has none).
        if let Some(life) = t.life.filter(|_| app.fx.enabled()) {
            let life = life.as_secs_f64().max(0.001);
            let spent = (t.active(now).as_secs_f64() / life).clamp(0.0, 1.0);
            let cells = ((w - 1) as f64 * spent).round() as u16;
            let dark = crate::theme::Theme::mix(th.raised, th.bg, 0.65);
            for row in top..=y {
                for cx in (x + w).saturating_sub(cells)..x + w {
                    if let Some(c) = buf.cell_mut((cx, row))
                        && cx < area.right()
                    {
                        c.set_bg(dark);
                    }
                }
            }
        }
        y = top.saturating_sub(1);
    }
}

#[cfg(test)]
mod tests {
    use super::alert_slot;
    use crate::app::Hit;
    use ratatui::layout::Rect;

    fn target(x: u16, y: u16, w: u16) -> (Rect, Hit) {
        (Rect::new(x, y, w, 1), Hit::FocusAlert(0))
    }

    /// With nothing in the way the chip sits one cell short of the right edge.
    #[test]
    fn alert_slot_is_the_rightmost_place_on_a_free_row() {
        assert_eq!(alert_slot(&[], Rect::new(0, 0, 20, 1), 0, 4), Some(15));
        assert_eq!(alert_slot(&[], Rect::new(5, 0, 10, 1), 0, 4), Some(10));
    }

    /// A target blocks its cells and the one beside it on each side; the chip moves left of it.
    #[test]
    fn alert_slot_moves_left_of_a_blocked_range() {
        let area = Rect::new(0, 0, 20, 1);
        // Blocked 9..14: the rightmost spot is free as is.
        assert_eq!(alert_slot(&[target(10, 0, 3)], area, 0, 4), Some(15));
        // Blocked 13..18: the chip ends at 13 (x 9).
        assert_eq!(alert_slot(&[target(14, 0, 3)], area, 0, 4), Some(9));
        // Blocked 11..19: the chip ends at 11 (x 7).
        assert_eq!(alert_slot(&[target(12, 0, 6)], area, 0, 4), Some(7));
    }

    /// Pane titles, other rows and empty rectangles block nothing.
    #[test]
    fn alert_slot_ignores_titles_other_rows_and_empty_hits() {
        let area = Rect::new(0, 0, 20, 1);
        let hits = [(Rect::new(10, 0, 9, 1), Hit::PaneTitle(1)), target(12, 1, 6), target(12, 0, 0)];
        assert_eq!(alert_slot(&hits, area, 0, 4), Some(15));
    }

    /// A target at column 0 blocks columns 0 and 1 and does not underflow.
    #[test]
    fn alert_slot_handles_a_target_at_column_zero() {
        assert_eq!(alert_slot(&[target(0, 0, 1)], Rect::new(0, 0, 20, 1), 0, 4), Some(15));
        // Only x 0 and 1 are possible in a 6-wide area, and both are blocked by 0..4.
        assert_eq!(alert_slot(&[target(0, 0, 3)], Rect::new(0, 0, 6, 1), 0, 4), None);
    }

    /// Touching and overlapping ranges leave no gap between them; the chip goes to the first free place.
    #[test]
    fn alert_slot_merges_touching_and_overlapping_ranges() {
        let area = Rect::new(0, 0, 20, 1);
        // 4..9 and 7..12 overlap, 13..17 follows: only x 0 is clear.
        let overlap = [target(5, 0, 3), target(8, 0, 3), target(14, 0, 2)];
        assert_eq!(alert_slot(&overlap, area, 0, 4), Some(0));
        // 1..6 and 6..10 touch, 13..18 blocks the right: no place at all.
        let touching = [target(2, 0, 3), target(7, 0, 2), target(14, 0, 3)];
        assert_eq!(alert_slot(&touching, area, 0, 4), None);
    }

    /// No place when the row is fully blocked or the area is too narrow for the chip.
    #[test]
    fn alert_slot_is_none_when_blocked_or_too_narrow() {
        assert_eq!(alert_slot(&[target(0, 0, 20)], Rect::new(0, 0, 20, 1), 0, 4), None);
        // The corner cell stays free, so a 4-wide chip needs 5 columns.
        assert_eq!(alert_slot(&[], Rect::new(0, 0, 4, 1), 0, 4), None);
        assert_eq!(alert_slot(&[], Rect::new(0, 0, 5, 1), 0, 4), Some(0));
        assert_eq!(alert_slot(&[], Rect::new(0, 0, 0, 1), 0, 4), None);
    }
}
