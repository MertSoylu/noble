//! Home screen: clock + projects on the left, AI usage and system summary on the
//! right. Kept simple: every panel has a single job and everything is clickable.

use std::time::{Duration, SystemTime};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use super::hud;
use super::terminal::agent_glyph;
use crate::ai::{ProviderState, Status};
use crate::app::{AgentState, AgentsByProject, App, Hit, ProjectAct};
use crate::keys::Action;
use crate::pr::{Checks, PrInfo, PrState};
use crate::projects::Project;
use crate::theme::Theme;
use crate::util;

pub fn draw(buf: &mut Buffer, area: Rect, app: &mut App, hits: &mut Vec<(Rect, Hit)>) {
    let th = &app.theme;
    if area.width < 24 || area.height < 6 {
        hud::too_small(buf, area, th);
        return;
    }
    let area = if area.width >= 60 { Rect::new(area.x + 1, area.y, area.width - 2, area.height) } else { area };
    // Collected once per frame: the project rows, the AI panel and the quota strip all read it.
    let sessions = app.all_agent_sessions();
    let agents = app.agent_sessions_by_project(&sessions);
    app.fx.observe_agents(sessions.iter().map(|s| (s.pane, s.state)));
    draw_columns(buf, area, app, &sessions, &agents, hits);
    // Coming back to Home: the rows fade in from the top, one after another.
    if app.fx.raw(crate::app::fx::Fx::HomeIn).is_some() {
        let steps = 10u64;
        for (n, y) in (area.top()..area.bottom()).enumerate() {
            let step = n as u64 * steps / area.height.max(1) as u64;
            let shown = app.fx.home_step(step);
            hud::fade_rect(buf, Rect::new(area.x, y, area.width, 1), app.theme.bg, 1.0 - shown);
        }
    }
}

/// Home's panels: one column (clock, quota strip, projects) or two (projects | AI and system).
fn draw_columns(
    buf: &mut Buffer,
    area: Rect,
    app: &mut App,
    sessions: &[crate::app::AgentSession],
    agents: &AgentsByProject,
    hits: &mut Vec<(Rect, Hit)>,
) {
    let two_col = area.width >= 92 && area.height >= 16;
    if !two_col {
        let hero_h = if area.height >= 14 { 3 } else { 0 };
        if hero_h > 0 {
            hero_compact(buf, Rect::new(area.x, area.y, area.width, hero_h), app);
        }
        // One column has no AI panel: a one-line strip keeps quota and "needs you" in sight.
        let strip_h = u16::from(
            hero_h > 0
                && area.height >= 16
                && quota_strip(buf, area.x, area.y + hero_h, area.width, app, sessions, hits),
        );
        let top = hero_h + strip_h;
        projects(buf, Rect::new(area.x, area.y + top, area.width, area.height - top), app, agents, hits);
        return;
    }
    let right_w = ((area.width as f32 * 0.34) as u16).clamp(34, 46);
    let left = Rect::new(area.x, area.y, area.width - right_w - 2, area.height);
    let right = Rect::new(area.right() - right_w, area.y, right_w, area.height);

    let hero_h = if left.height >= 20 { 5 } else { 3 };
    if hero_h == 5 {
        hero(buf, Rect::new(left.x, left.y, left.width, hero_h), app);
        shortcuts(buf, Rect::new(right.x + 1, right.y + 1, right.width - 2, 3), app, hits);
    } else {
        hero_compact(buf, Rect::new(left.x, left.y, left.width, hero_h), app);
    }
    projects(buf, Rect::new(left.x, left.y + hero_h, left.width, left.height - hero_h), app, agents, hits);

    let signed_in = signed_in(app);
    // Claude Code's background sessions (`claude --bg`) are listed in the AI panel, under the agent sessions.
    let bg = app.shown_bg_sessions();
    let room = right.height.saturating_sub(hero_h + 10);
    let shown = !signed_in.is_empty() || !sessions.is_empty() || !bg.is_empty();
    let ai_h = if shown {
        ai_height(app, &signed_in, sessions.len(), bg.len(), right_w.saturating_sub(4), room + hero_h)
    } else {
        0
    };
    // The right column starts under the clock: in line with the project panel on the left.
    let top = right.y + hero_h;
    let avail = right.height.saturating_sub(hero_h);
    if ai_h >= 5 {
        ai_panel(buf, Rect::new(right.x, top, right.width, ai_h), app, &signed_in, sessions, &bg, hits);
        system_panel(buf, Rect::new(right.x, top + ai_h, right.width, avail - ai_h), app, hits);
    } else {
        system_panel(buf, Rect::new(right.x, top, right.width, avail), app, hits);
    }
}

/// Keep common actions within reach even before the first project or agent is available.
fn shortcuts(buf: &mut Buffer, area: Rect, app: &App, hits: &mut Vec<(Rect, Hit)>) {
    let th = &app.theme;
    // Home's own single key where it has one and no launcher holds it (as the bar used to show), else the shortcut.
    let actions = [
        ("+", "New terminal", Action::NewTab, Hit::NewTab, Some('t')),
        ("◇", "Agent inbox", Action::AgentInbox, Hit::HomeAction(Action::AgentInbox), None),
        ("?", "Keyboard reference", Action::Help, Hit::HomeAction(Action::Help), Some('?')),
    ];
    for (y, (icon, label, action, hit, home_key)) in (area.y..).zip(actions) {
        let row = Rect::new(area.x, y, area.width, 1);
        hud::set_bg_row(buf, area.x, y, area.width, th.raised);
        let icon_style = if action == Action::NewTab { th.accent_bold() } else { th.accent2() };
        hud::set_bg_row(buf, area.x, y, 3, th.sel_bg);
        hud::put(buf, area.x + 1, y, icon, icon_style, 1);
        let end = hud::put(buf, area.x + 4, y, label, th.text(), area.width - 5);
        if !app.prefix_armed
            && !app.bridge.filtering
            && let Some(key) =
                home_key.filter(|&c| app.home_key_free(c)).map(String::from).or_else(|| app.keymap.hint(action))
            && end + 2 + (util::width(&key) as u16) < area.right()
        {
            hud::put_right(buf, area.right() - 1, y, &key, th.accent());
        }
        hits.push((row, hit));
    }
}

fn greeting(hour: u32) -> &'static str {
    match hour {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        18..=22 => "Good evening",
        _ => "Working late",
    }
}

pub(super) fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn session_line(app: &App) -> String {
    let n = app.pane_count();
    match n {
        0 => "no terminals open".into(),
        1 => "1 terminal open".into(),
        n => format!("{n} terminals open"),
    }
}

/// Running version, e.g. "v1.7.0" or "v1.7.0 dev" for the dev build.
fn version_label() -> String {
    let dev = if util::is_dev_build() { " dev" } else { "" };
    format!("v{}{dev}", env!("CARGO_PKG_VERSION"))
}

/// Big clock + greeting (5 rows).
fn hero(buf: &mut Buffer, area: Rect, app: &App) {
    let th = &app.theme;
    let now = app.now();
    let time = now.strftime(if app.cfg.general.clock_24h { "%H:%M" } else { "%I:%M" }).to_string();
    let x = area.x + 1;
    let y = area.y + 1;
    let live = app.live_clock();
    let colon = if !live || (now.second() as u32).is_multiple_of(2) {
        th.accent_bold()
    } else {
        Style::default().fg(th.accent_dim)
    };
    hud::big_text(buf, x, y, &time, th.accent_bold(), colon);
    let mut tx = x + hud::big_width(&time) + 1;
    let seconds = app.cfg.general.show_seconds && live;
    if seconds || !app.cfg.general.clock_24h {
        let small = match (seconds, app.cfg.general.clock_24h) {
            (true, true) => now.strftime("%S").to_string(),
            (true, false) => now.strftime("%S %p").to_string(),
            _ => now.strftime("%p").to_string(),
        };
        hud::put(buf, tx, y + 2, &small, Style::default().fg(th.accent_dim), 6);
        tx += util::width(&small) as u16 + 1;
    }
    let tx = tx + 3;
    for row in y..y + 3 {
        hud::put(buf, tx - 2, row, "│", th.line(), 1);
    }
    let w = area.right().saturating_sub(tx);
    let greet = format!("{}, ", greeting(now.hour() as u32));
    hud::put_spans(buf, tx, y, &[(&greet, th.text()), (&capitalize(&app.operator), th.accent_bold())], w);
    hud::put(buf, tx, y + 1, &now.strftime("%A, %d %B").to_string(), th.dim(), w);
    let sep = Style::default().fg(th.line);
    hud::put_spans(
        buf,
        tx,
        y + 2,
        &[(&session_line(app), th.accent2()), ("  ·  ", sep), (&version_label(), th.dim())],
        w,
    );
}

/// One-line clock + greeting (narrow windows).
fn hero_compact(buf: &mut Buffer, area: Rect, app: &App) {
    let th = &app.theme;
    let now = app.now();
    let fmt = match (app.cfg.general.clock_24h, app.cfg.general.show_seconds && app.live_clock()) {
        (true, true) => "%H:%M:%S",
        (true, false) => "%H:%M",
        (false, true) => "%I:%M:%S %p",
        (false, false) => "%I:%M %p",
    };
    let y = area.y + area.height.saturating_sub(1) / 2;
    let x = area.x + 1;
    let x = hud::put(buf, x, y, &now.strftime(fmt).to_string(), th.accent_bold(), area.width);
    let sep = Style::default().fg(th.line);
    let hello = format!("   {}, ", greeting(now.hour() as u32));
    let date = now.strftime("%a %d %b").to_string();
    hud::put_spans(
        buf,
        x,
        y,
        &[
            (&hello, th.text()),
            (&capitalize(&app.operator), th.accent_bold()),
            ("  ·  ", sep),
            (&date, th.dim()),
            ("  ·  ", sep),
            (&version_label(), th.dim()),
        ],
        area.right().saturating_sub(x),
    );
}

/// The one-line quota summary of narrow Home: "◆ 2 need you · claude 71% · codex ~92%". When all providers
/// fit they stay in order; when not, the ones closest to their limit come first and the rest are counted as
/// "+N" so no provider is dropped silently. Returns `false` (drawing nothing) when there is nothing to say.
/// The "needs you" item opens the Agent Inbox (`Hit::Inbox`).
fn quota_strip(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    w: u16,
    app: &App,
    sessions: &[crate::app::AgentSession],
    hits: &mut Vec<(Rect, Hit)>,
) -> bool {
    let th = &app.theme;
    let needs = sessions.iter().filter(|s| s.state == AgentState::NeedsYou).count();
    let needs_tail =
        if needs > 0 { Some(format!(" {needs} {} you", if needs == 1 { "needs" } else { "need" })) } else { None };
    let mut provs: Vec<(Option<u8>, String, Style)> = signed_in(app)
        .into_iter()
        .map(|p| {
            let peak = p.peak();
            let (text, style) = match (&p.status, peak) {
                (Status::Expired, _) => (format!("{} expired", p.id), th.dim()),
                (Status::Ok, Some(pct)) => (format!("{} {pct}%", p.id), Style::default().fg(th.level(pct as f64))),
                (_, Some(pct)) => (format!("{} ~{pct}%", p.id), th.dim()),
                (_, None) => (format!("{} …", p.id), th.dim()),
            };
            (peak, text, style)
        })
        .collect();
    if needs_tail.is_none() && provs.is_empty() || w < 8 {
        return false;
    }
    let sep = "  ·  ";
    let sep_w = util::width(sep) as u16;
    let end = x + w;
    let mut cx = x + 1;
    let mut drawn = false;

    let needs_w = needs_tail.as_ref().map_or(0, |t| 1 + util::width(t) as u16);
    let all_provs_w: u16 =
        provs.iter().enumerate().map(|(i, (_, t, _))| util::width(t) as u16 + if i > 0 { sep_w } else { 0 }).sum();
    let total_w = needs_w + if needs_w > 0 && !provs.is_empty() { sep_w } else { 0 } + all_provs_w;
    let all_fit = cx + total_w <= end;
    if !all_fit {
        // Not every provider fits: sort by highest percentage so the one closest to its limit stays visible.
        provs.sort_by_key(|(peak, _, _)| std::cmp::Reverse(*peak));
    }

    if let Some(tail) = &needs_tail
        && cx + needs_w <= end
    {
        let from = cx;
        // Only the glyph takes the warning color; the words stay in the text color so light themes stay readable.
        cx = hud::put_spans(
            buf,
            cx,
            y,
            &[
                ("◆", Style::default().fg(th.warn).add_modifier(Modifier::BOLD)),
                (tail.as_str(), th.text().add_modifier(Modifier::BOLD)),
            ],
            end.saturating_sub(cx),
        );
        hits.push((Rect::new(from, y, cx - from, 1), Hit::Inbox));
        drawn = true;
    }

    let mut shown = 0usize;
    for (i, (_, text, style)) in provs.iter().enumerate() {
        let remaining = provs.len() - (i + 1);
        let more_w = if remaining > 0 { sep_w + util::width(&format!("+{remaining}")) as u16 } else { 0 };
        let need = if drawn { sep_w } else { 0 } + util::width(text) as u16;
        if cx + need + more_w > end {
            break;
        }
        if drawn {
            cx = hud::put(buf, cx, y, sep, Style::default().fg(th.line), end.saturating_sub(cx));
        }
        cx = hud::put(buf, cx, y, text, *style, end.saturating_sub(cx));
        drawn = true;
        shown += 1;
    }
    let hidden = provs.len() - shown;
    if hidden > 0 {
        let more = format!("+{hidden}");
        if drawn {
            let need = sep_w + util::width(&more) as u16;
            if cx + need <= end {
                cx = hud::put(buf, cx, y, sep, Style::default().fg(th.line), end.saturating_sub(cx));
                hud::put(buf, cx, y, &more, th.dim(), end.saturating_sub(cx));
            }
        } else {
            // Very narrow strip: still show the highest provider and count the rest.
            let text =
                if provs.len() > 1 { format!("{} +{}", provs[0].1, provs.len() - 1) } else { provs[0].1.clone() };
            let room = end.saturating_sub(cx);
            hud::put(buf, cx, y, &util::truncate(&text, room as usize), provs[0].2, room);
        }
    }
    true
}

fn ago(t: SystemTime) -> String {
    util::fmt_ago(SystemTime::now().duration_since(t).unwrap_or_default())
}

fn ago_ts(ts: i64) -> String {
    let now = crate::util::unix_now();
    util::fmt_ago(Duration::from_secs(now.saturating_sub(ts).max(0) as u64))
}

fn projects(buf: &mut Buffer, area: Rect, app: &mut App, agents: &AgentsByProject, hits: &mut Vec<(Rect, Hit)>) {
    let vis = app.visible_projects();
    let total = app.projects.len();
    let tag = if !app.projects_loaded {
        "scanning…".to_string()
    } else if !app.bridge.filter.is_empty() {
        format!("{} of {total}", vis.len())
    } else {
        total.to_string()
    };
    let inner = hud::frame(buf, area, "Projects", &tag, true, &app.theme);
    search_label(buf, area, &tag, &app.theme, hits);
    if inner.height == 0 || inner.width < 10 {
        return;
    }
    let x = inner.x + 1;
    let w = inner.width.saturating_sub(2);
    let footer_h: u16 = if inner.height >= 8 {
        3
    } else if inner.height >= 3 {
        1
    } else {
        0
    };
    let mut y = inner.y;
    if app.bridge.filtering || !app.bridge.filter.is_empty() {
        let cursor = if app.bridge.filtering { "▏" } else { "" };
        hud::put_spans(
            buf,
            x,
            y,
            &[
                ("search ", app.theme.dim()),
                (&app.bridge.filter, app.theme.accent_bold()),
                (cursor, app.theme.accent()),
            ],
            w,
        );
        y += 1;
    }
    let avail_h = inner.bottom().saturating_sub(y + footer_h);
    let ago_w = 4u16;
    let status_w = if w >= 76 {
        16u16
    } else if w >= 34 {
        8
    } else {
        0
    };
    let mut branch_w = if w >= 48 { (w / 5).clamp(6, 18) } else { 0 };
    let mut status_w = status_w;
    let gaps = 1 + u16::from(status_w > 0) + u16::from(branch_w > 0);
    let mut name_w = w.saturating_sub(2 + branch_w + status_w + ago_w + gaps);
    // The name column keeps only what the longest listed name needs (with room for the pin and the agent marker);
    // the cells it gives up go to the long git status, then to the longest branch, and the rest pads the status
    // column, so LAST stays at the right edge. From the whole filtered list: the columns do not move while scrolling.
    let mut status_pad = 0u16;
    if branch_w > 0 {
        let longest_name = vis.iter().map(|&i| util::width(&app.projects[i].name)).max().unwrap_or(0) as u16;
        let natural = (longest_name + 4).max(util::width("PROJECT") as u16 + 1);
        let mut spare = name_w.saturating_sub(natural);
        name_w -= spare;
        if status_w > 0 && status_w < 16 && spare >= 16 - status_w {
            spare -= 16 - status_w;
            status_w = 16;
        }
        let longest_branch =
            vis.iter().filter_map(|&i| app.projects[i].branch.as_deref()).map(util::width).max().unwrap_or(0) as u16;
        let grow = longest_branch.saturating_sub(branch_w).min(spare);
        branch_w += grow;
        spare -= grow;
        if status_w > 0 { status_pad = spare } else { branch_w += spare }
    }
    let header = avail_h >= 6 && branch_w > 0;
    let rule = header && avail_h >= 9;
    let chrome = u16::from(header) + u16::from(rule);
    // Short lists give the selected project's card all the space below. Long lists keep the card at least
    // `CARD_MIN` tall while the list scrolls (up to ~55% of the panel); on small screens the list wins.
    let needed = chrome + u16::try_from(vis.len()).unwrap_or(u16::MAX);
    let can_card = app.projects_loaded && !vis.is_empty() && footer_h == 3 && w >= 40;
    let (mut list_h, card_h) = if can_card && avail_h >= needed.saturating_add(CARD_MIN) {
        (needed, avail_h - needed)
    } else if can_card && avail_h >= chrome + LIST_MIN + 1 + CARD_MIN {
        let share = avail_h - chrome - 1;
        let list_rows = ((u32::from(share) * 55) / 100) as u16;
        let list_rows = list_rows.clamp(LIST_MIN, share - CARD_MIN);
        let list_h = chrome + list_rows + 1;
        (list_h, avail_h - list_h)
    } else {
        (avail_h, 0)
    };

    // Sync the persistent scroll offset before borrowing `&app.theme` for drawing.
    let list_body_h =
        if !app.projects_loaded || total == 0 || vis.is_empty() { 0 } else { list_h.saturating_sub(chrome) };
    let show_more = vis.len() > list_body_h as usize && list_body_h >= 2;
    let visible_rows = if show_more { list_body_h as usize - 1 } else { list_body_h as usize };
    let (sel, offset) = if app.projects_loaded && !vis.is_empty() {
        let sel = app.bridge.proj_sel.min(vis.len() - 1);
        let offset = app.bridge.scroll.sync(sel, visible_rows, vis.len());
        (sel, offset)
    } else {
        (0, 0)
    };
    let th = &app.theme;

    if !app.projects_loaded {
        hud::put(
            buf,
            x,
            y,
            &format!("{} looking for git repositories…", hud::spinner(app.started.elapsed().as_millis())),
            th.dim(),
            w,
        );
    } else if total == 0 {
        hud::put(buf, x, y, "No git repositories found.", th.text(), w);
        hud::put_spans(
            buf,
            x,
            y + 1,
            &[("Press ", th.dim()), ("a", th.accent_bold()), (" to add a project or folder", th.dim())],
            w,
        );
    } else if vis.is_empty() {
        hud::put(buf, x, y, &format!("Nothing matches “{}”", app.bridge.filter), th.dim(), w);
    } else {
        // Column headers above the list when there is room, dimmed.
        if header {
            hud::set_bg_row(buf, inner.x, y, inner.width, th.raised);
            let head = th.dim_on(th.raised).add_modifier(Modifier::BOLD);
            let mut hx = x + 1;
            hud::put(buf, hx, y, "PROJECT", head, name_w);
            hx += name_w + 1;
            hud::put(buf, hx, y, "BRANCH", head, branch_w);
            hx += branch_w + 1;
            if status_w > 0 {
                hud::put(buf, hx, y, "STATUS", head, status_w);
                hx += status_w + status_pad + 1;
            }
            hud::put_right(buf, hx + ago_w, y, "LAST", head);
            y += 1;
            list_h -= 1;
            if rule {
                hud::hline(buf, x, y, w, "─", th.line());
                y += 1;
                list_h -= 1;
            }
        }
        let glide = app.fx.glide("projects", sel);
        for (row, idx) in vis.iter().enumerate().skip(offset).take(visible_rows) {
            let p = &app.projects[*idx];
            let ry = y + (row - offset) as u16;
            let selected = row == sel;
            let bgc = glide.bg(row, th.bg, th.sel_strong());
            if bgc != th.bg {
                hud::set_bg_row(buf, inner.x, ry, inner.width, bgc);
            }
            if selected {
                hud::put(buf, inner.x, ry, "▌", Style::default().fg(th.accent).bg(bgc), 1);
            }
            let st = |s: Style| s.bg(bgc);
            let mut cx = x + 1;
            let name_style = if selected { th.accent_bold() } else { th.text() };
            // Open AI session in the project: next to the name, the marker of the most urgent state.
            let sessions = agents.get(&p.path).map_or(&[][..], Vec::as_slice);
            let marker =
                sessions.iter().map(|(_, st)| *st).max_by_key(AgentState::urgency).map(|st| state_mark(st, th));
            let pinned = app.ui_state.is_pinned(&p.path);
            let pin_w = if pinned { 2 } else { 0 };
            let text_w = if marker.is_some() { name_w.saturating_sub(2) } else { name_w }.saturating_sub(pin_w);
            if pinned {
                cx = hud::put(buf, cx, ry, "★ ", st(Style::default().fg(th.accent)), 2);
            }
            let name = util::truncate(&p.name, text_w as usize);
            let end = x + 1 + name_w;
            cx = hud::put(buf, cx, ry, &name, st(name_style), text_w);
            if let Some((glyph, style)) = marker {
                cx = hud::put(buf, cx, ry, " ", st(th.dim()), 1);
                cx = hud::put(buf, cx, ry, glyph, st(style), 1);
            }
            cx = hud::put(
                buf,
                cx,
                ry,
                &" ".repeat(end.saturating_sub(cx) as usize),
                st(th.dim()),
                end.saturating_sub(cx),
            );
            if branch_w > 0 {
                cx = hud::put(buf, cx, ry, " ", st(th.dim()), 1);
                let branch = p.branch.clone().unwrap_or_default();
                cx = hud::put(
                    buf,
                    cx,
                    ry,
                    &util::pad_right(&branch, branch_w as usize),
                    // Text takes the text colors (`accent_dim` is a border color); on the tinted selected row the
                    // dim one would lose contrast.
                    st(Style::default().fg(if selected { th.fg } else { th.dim })),
                    branch_w,
                );
            }
            if status_w > 0 {
                cx = hud::put(buf, cx, ry, " ", st(th.dim()), 1);
                let end = cx + status_w + status_pad;
                for (text, color) in git_badge(p, status_w >= 16, th) {
                    let fg = if color == th.dim { th.dim_color_on(bgc) } else { color };
                    cx = hud::put(buf, cx, ry, &text, st(Style::default().fg(fg)), end.saturating_sub(cx));
                }
                cx = hud::put(
                    buf,
                    cx,
                    ry,
                    &" ".repeat(end.saturating_sub(cx) as usize),
                    st(th.dim()),
                    end.saturating_sub(cx),
                );
            }
            cx = hud::put(buf, cx, ry, " ", st(th.dim()), 1);
            let a = p.last_active.map(ago).unwrap_or_default();
            let ago_style = if selected { Style::default().fg(th.fg) } else { th.dim() };
            hud::put(buf, cx, ry, &util::pad_left(&a, ago_w as usize), st(ago_style), ago_w);
            hits.push((Rect::new(inner.x, ry, inner.width, 1), Hit::Project(row)));
            // Quick actions on the right end of the selected or hovered row. They only cover the
            // "LAST" column (and the padding beside it); the git status stays visible.
            // → focuses them from the keyboard (`BridgeState::proj_act`).
            let hovered = app.hover.is_some_and(|(hx, hy)| hy == ry && hx >= inner.x && hx < inner.right());
            if (hovered || selected) && app.overlay.is_none() && w >= 40 {
                let acts = [(if pinned { " ★ " } else { " ☆ " }, ProjectAct::Pin), (" ⋯ ", ProjectAct::More)];
                let total: u16 = acts.iter().map(|(l, _)| util::width(l) as u16).sum();
                let mut ax = (x + w).saturating_sub(total).max(inner.x);
                for (label, act) in acts {
                    let lw = util::width(label) as u16;
                    let focused = selected && app.bridge.proj_act == Some(act);
                    let style = if focused {
                        Style::default().fg(th.bg).bg(th.accent).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(th.fg).bg(th.raised)
                    };
                    hud::put(buf, ax, ry, label, style, lw);
                    hits.push((Rect::new(ax, ry, lw, 1), Hit::ProjectAct(row, act)));
                    ax += lw;
                }
            }
        }
        if show_more {
            let above = offset;
            let below = vis.len().saturating_sub(offset + visible_rows);
            let marker = match (above, below) {
                (a, b) if a > 0 && b > 0 => {
                    let both = format!("↑ {a} · ↓ {b} more");
                    if util::width(&both) <= w as usize { both } else { format!("↓ {b} more") }
                }
                (_, b) if b > 0 => format!("↓ {b} more"),
                (a, _) if a > 0 => format!("↑ {a} more"),
                _ => String::new(),
            };
            if !marker.is_empty() && util::width(&marker) <= w as usize {
                hud::put_right(buf, x + w, y + visible_rows as u16, &marker, th.dim());
            }
        }
    }

    let (mut card_used, mut card_top) = (0u16, 0u16);
    if card_h > 0
        && let Some(p) = app.selected_project()
    {
        card_used = project_card(buf, Rect::new(inner.x, y + list_h, inner.width, card_h), app, p, hits);
        card_top = y + list_h;
    }
    if footer_h == 0 {
        return;
    }
    let by = inner.bottom() - 1;
    // The selected project's open AI sessions: the summary row's only part while the card is open.
    let sessions = app.selected_project().map_or_else(Vec::new, |p| session_parts(p, agents, th));
    // A faint rule above the summary anchors it to the action bar when the card leaves a gap.
    if footer_h == 3 && card_h > 0 && !sessions.is_empty() && by >= 3 && by - 3 > card_used && by - 3 > card_top {
        hud::hline(buf, x, by - 3, w, "─", th.line());
    }
    if footer_h == 3 {
        // Selected project: open AI sessions on the summary row. Without the card (a small terminal) the row also
        // holds the git status sentence, the pull request, the ports and the last commit (or the folder path); the
        // card shows all of those itself, so with it the row has only the sessions.
        if let Some(p) = app.selected_project() {
            let mut parts: Vec<(String, Style, Option<Hit>)> = Vec::new();
            if card_h == 0 {
                parts.extend(git_summary(p, th).into_iter().map(|(t, c)| (t, Style::default().fg(c), None)));
            }
            parts.extend(sessions.iter().map(|(t, st)| (t.clone(), *st, None)));
            if card_h == 0 {
                parts.extend(footer_live_parts(app, p));
                let detail = match p.git.as_ref().and_then(|g| g.last_subject.clone().map(|s| (s, g.last_commit))) {
                    Some((s, Some(t))) => format!("last commit: {s} · {} ago", ago_ts(t)),
                    Some((s, None)) => format!("last commit: {s}"),
                    None => util::tilde(&p.path),
                };
                parts.push((detail, th.dim(), None));
            }
            let mut cx = x + 1;
            let mut drawn = false;
            for (text, style, hit) in &parts {
                let sep = if drawn { 3 } else { 0 };
                let room = (x + w).saturating_sub(cx);
                // A separator only goes before a part that still gets a few readable cells.
                if drawn && room < 3 + 4 {
                    break;
                }
                // A part with a hit (the pull request, a port) is drawn whole or skipped: a cut one
                // would be a clickable stub. Plain text parts are cut to fit.
                if hit.is_some() && util::width(text) as u16 + sep > room {
                    continue;
                }
                if drawn {
                    cx = hud::put(buf, cx, by - 2, " · ", th.dim(), room);
                }
                let room = (x + w).saturating_sub(cx);
                let start = cx;
                cx = hud::put(buf, cx, by - 2, &util::truncate(text, room as usize), *style, room);
                if let Some(hit) = hit
                    && cx > start
                {
                    hits.push((Rect::new(start, by - 2, cx - start, 1), hit.clone()));
                }
                drawn = true;
            }
        }
    }
    let end = x + w;
    let mut cx = x;
    let typing = app.bridge.filtering;
    let mut button = |cx: &mut u16, key: &str, label: &str, hit: Hit, enabled: bool| {
        let pad = if key.is_empty() { 3 } else { util::width(key) + 4 };
        let need = (pad + util::width(label)) as u16;
        if *cx + need > end {
            return;
        }
        let start = *cx;
        *cx = hud::button(buf, *cx, by, key, label, th, enabled);
        hits.push((Rect::new(start, by, *cx - start, 1), hit));
        *cx += 1;
    };
    if total == 0 {
        // No project to act on: the one button adds a project, as the `a` key does.
        button(&mut cx, if typing { "" } else { "a" }, "Add project", Hit::AddProject, true);
    } else if !vis.is_empty() {
        // The action bar acts on the selected project. A filter that matches none has no project to act on, so it
        // draws no buttons. Launchers are drawn in order; when not all fit, a clickable "+N ›" button opens the
        // Start agent menu with all of them.
        button(&mut cx, "⏎", "Open", Hit::OpenSelected, true);
        let btn_w = |k: &str, l: &str| (if k.is_empty() { 3 } else { util::width(k) + 4 } + util::width(l)) as u16;
        let launchers: Vec<(usize, String, String)> = app
            .quick_launchers()
            .map(|(i, l)| {
                // A full quota of the agent's subscription marks its chip (`App::launcher_quota_full`).
                let full = if app.launcher_quota_full(&l.command) { " ⚠" } else { "" };
                (i, if typing { String::new() } else { l.key.clone() }, format!("{}{full}", capitalize(&l.name)))
            })
            .collect();
        let all_launchers_w: u16 =
            launchers.iter().enumerate().map(|(n, (_, k, l))| btn_w(k, l) + u16::from(n > 0)).sum();
        if cx + all_launchers_w <= end {
            for (i, key, label) in &launchers {
                button(&mut cx, key, label, Hit::Launcher(*i), true);
            }
            button(&mut cx, if typing { "" } else { "o" }, "Folder", Hit::OpenFiles, true);
        } else {
            let avail = end.saturating_sub(cx);
            let mut shown = 0usize;
            let mut used = 0u16;
            for (n, (_, key, label)) in launchers.iter().enumerate() {
                let bw = btn_w(key, label) + u16::from(n > 0);
                let left = launchers.len() - (n + 1);
                let more_w = if left > 0 { 1 + btn_w(&format!("+{left}"), "›") } else { 0 };
                if used + bw + more_w <= avail {
                    used += bw;
                    shown = n + 1;
                } else {
                    break;
                }
            }
            for (i, key, label) in launchers.iter().take(shown) {
                button(&mut cx, key, label, Hit::Launcher(*i), true);
            }
            let hidden = launchers.len() - shown;
            if hidden > 0 {
                button(&mut cx, &format!("+{hidden}"), "›", Hit::MoreLaunchers, true);
            }
        }
    }
}

/// The open AI sessions of a project as footer parts: "claude working", "codex needs you" in their state colors.
fn session_parts(p: &Project, agents: &AgentsByProject, th: &Theme) -> Vec<(String, Style)> {
    agents
        .get(&p.path)
        .into_iter()
        .flatten()
        .map(|&(kind, state)| (format!("{kind} {}", state.label()), state_mark(state, th).1))
        .collect()
}

/// "/ search" on the Projects panel's top border, just left of the count ("/ search · 6"). A click
/// starts the filter, as "/" does. It is left out when the title and the count leave no room.
fn search_label(buf: &mut Buffer, area: Rect, tag: &str, th: &Theme, hits: &mut Vec<(Rect, Hit)>) {
    // The frame's title and count positions (see `hud::frame_outline`).
    let max_title = area.width.saturating_sub(6) as usize;
    let title_end = area.left() + 3 + util::width(&util::truncate("Projects", max_title)) as u16;
    if area.width <= 17 {
        return;
    }
    let count = format!(" {} ", util::truncate(tag, area.width.saturating_sub(16) as usize));
    let count_start = area.right().saturating_sub(2 + util::width(&count) as u16);
    // A space on each side of the label keeps it apart from the border dashes and the count.
    let text = " / search ·";
    let start = count_start.saturating_sub(util::width(text) as u16);
    if start < title_end + 2 {
        return;
    }
    hud::put_right(buf, count_start, area.top(), text, th.accent2().bg(th.raised));
    hits.push((Rect::new(start + 1, area.top(), util::width("/ search") as u16, 1), Hit::HomeSearch));
}

/// Minimum visible project rows before sharing the panel with the card (on tiny screens the list wins).
const LIST_MIN: u16 = 5;

/// Minimum height of a project card (separator + title + a few rows).
const CARD_MIN: u16 = 6;

/// Commits the project card shows before the changed files get their rows; a taller card shows more.
const CARD_COMMITS: u16 = 8;

/// The selected project's card: recent commits and changed files. The data comes
/// from the `git status` / `git log` output the project scan already runs.
fn project_card(buf: &mut Buffer, area: Rect, app: &App, p: &Project, hits: &mut Vec<(Rect, Hit)>) -> u16 {
    let th = &app.theme;
    let x = area.x + 1;
    let w = area.width.saturating_sub(2);
    let mut y = area.y;
    // Separator: "── noble-rs · ~\Desktop\noble-rs ─────────". The name is accent bold and the folder dim, cut from the
    // left to the room left (two dashes stay at the right end). Under 8 cells for the folder: the name alone.
    hud::hline(buf, area.x, y, area.width, "─", th.line().bg(th.raised));
    let title_max = w.saturating_sub(2) as usize;
    let name = util::truncate(&p.name, w.saturating_sub(4) as usize);
    // " name · " and the space before the dashes take the cells beside the folder.
    let folder_room = title_max.saturating_sub(1 + util::width(&name) + 3 + 1);
    if folder_room >= 8 {
        let folder = util::truncate_left(&util::tilde(&p.path), folder_room);
        let (head, tail) = (format!(" {name}"), format!(" · {folder} "));
        hud::put_spans(buf, x + 1, y, &[(&head, th.accent_bold().bg(th.raised)), (&tail, th.dim_on(th.raised))], w);
    } else {
        hud::put(buf, x + 1, y, &format!(" {name} "), th.accent_bold().bg(th.raised), w);
    }
    y += 1;
    // The spacer row under the title carries the pull request and the ports.
    live_row(buf, x, y, w, app, p, hits);
    // The Claude line comes under the spacer row (one row, when the project has a conversation), then the TASKS
    // section when there is room; the rest of the card follows them.
    let claude_used = claude_line(buf, Rect::new(x, y + 1, w, area.bottom().saturating_sub(y + 1)), app, p, hits);
    let tasks_top = y + 1 + claude_used;
    let tasks_used = task_section(buf, x, tasks_top, w, area.bottom().saturating_sub(tasks_top), app, p, hits);
    let rows = area.bottom().saturating_sub(y).saturating_sub(claude_used + tasks_used);
    y += 1 + claude_used + tasks_used;
    let Some(g) = p.git.as_ref() else {
        let text = if p.repo { "checking git status…" } else { "not a git repository" };
        hud::put(buf, x, y, text, th.dim(), w);
        return y;
    };
    // Files in columns; the column width follows the longest path.
    let longest = g.changes.iter().map(|(_, f)| util::width(f)).max().unwrap_or(0) as u16;
    let col_w = (longest + 5).clamp(16, w.max(16));
    let cols = (w / col_w).clamp(1, 4) as usize;
    // A "+N more" cell for files missing from the list (e.g. the `MAX_CHANGES` cap).
    let entries = g.changes.len() + usize::from(g.dirty as usize > g.changes.len());
    let change_want = entries.div_ceil(cols).max(1) as u16;
    // The first `CARD_COMMITS` commits get room first; files keep at least 3 rows (or as many as needed). More
    // commits only take the rows the files leave free, so a tall card shows more history without hiding files.
    let first = (g.commits.len() as u16).min(CARD_COMMITS).min(rows.saturating_sub(4 + change_want.min(3)));
    let spare = rows.saturating_sub(4 + change_want + first);
    let commit_rows = (g.commits.len() as u16).min(first + spare);
    let change_rows = rows.saturating_sub(if commit_rows > 0 { commit_rows + 2 } else { 0 } + 2).min(change_want);

    if commit_rows > 0 {
        section_header(buf, x, y, w, "RECENT COMMITS", "", th);
        y += 1;
        for c in g.commits.iter().take(commit_rows as usize) {
            let right = format!("{:>4}  {}", ago_ts(c.time), util::truncate(&c.author, 12));
            let right_w = util::width(&right) as u16;
            let mut cx = hud::put(buf, x, y, &c.hash, th.accent2(), 8);
            cx += 1;
            let room = (x + w).saturating_sub(cx + right_w + 2);
            hud::put(buf, cx, y, &util::truncate(&c.subject, room as usize), th.text(), room);
            hud::put_right(buf, x + w, y, &right, th.dim());
            y += 1;
        }
        y += 1;
    }
    if change_rows == 0 || y >= area.bottom() {
        return y;
    }
    let count = if g.dirty > 0 { g.dirty.to_string() } else { String::new() };
    section_header(buf, x, y, w, "CHANGES", &count, th);
    y += 1;
    if g.dirty == 0 {
        hud::put(buf, x, y, "✓ working tree clean", Style::default().fg(th.ok), w);
        return y;
    }
    let slots = change_rows as usize * cols;
    let all_fit = g.changes.len() >= g.dirty as usize && g.changes.len() <= slots;
    let shown = if all_fit { g.changes.len() } else { g.changes.len().min(slots.saturating_sub(1)) };
    let hidden = (g.dirty as usize).saturating_sub(shown);
    for (i, (code, file)) in g.changes.iter().take(shown).enumerate() {
        let (row, col) = (i % change_rows as usize, i / change_rows as usize);
        let cx = x + col as u16 * col_w;
        let cy = y + row as u16;
        let (mark, color) = change_mark(code, th);
        hud::put(buf, cx, cy, mark, Style::default().fg(color), 1);
        hud::put(buf, cx + 2, cy, &util::truncate_left(file, col_w.saturating_sub(4) as usize), th.text(), col_w - 3);
    }
    if hidden > 0 {
        let i = shown;
        let (row, col) = (i % change_rows as usize, i / change_rows as usize);
        let more = format!("+{hidden} more");
        hud::put(buf, x + col as u16 * col_w, y + row as u16, &more, th.dim(), col_w);
    }
    y + change_rows
}

/// The Claude line of the selected project's card: a chip `↻ Continue claude · 2h ago`, drawn like the TASKS chips,
/// when the project has a Claude conversation folder and a `claude` launcher is installed. A click continues that
/// conversation (`Hit::ClaudeContinue`, the chip's whole width). `line` is the row it would take (drawn only when it
/// has a row). Returns the rows used (0 or 1).
fn claude_line(buf: &mut Buffer, line: Rect, app: &App, p: &Project, hits: &mut Vec<(Rect, Hit)>) -> u16 {
    let Some(when) = p.claude else { return 0 };
    if line.height == 0 || line.width < 12 || app.claude_launcher().is_none() {
        return 0;
    }
    let th = &app.theme;
    let since = ago(when);
    let text = if since == "now" {
        "Continue claude · just now".to_string()
    } else {
        format!("Continue claude · {since} ago")
    };
    // The chip is " ↻ label ": a label that does not fit is cut, as the line was before.
    let label = util::truncate(&text, line.width.saturating_sub(4) as usize);
    let end = hud::button(buf, line.x, line.y, "↻", &label, th, true);
    hits.push((Rect::new(line.x, line.y, end.saturating_sub(line.x), 1), Hit::ClaudeContinue));
    1
}

/// Most rows the TASKS chips take (they wrap onto a second row).
const TASK_ROWS: u16 = 2;

/// The TASKS section of the selected project's card: a header and the quick tasks as clickable chips
/// (`▸ npm run dev`), wrapped to at most `TASK_ROWS` rows. It is drawn only when three rows stay free for
/// the card below it. Returns the rows it used (0 when not drawn).
#[allow(clippy::too_many_arguments)]
fn task_section(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    w: u16,
    room: u16,
    app: &App,
    p: &Project,
    hits: &mut Vec<(Rect, Hit)>,
) -> u16 {
    let chip_rows = room.saturating_sub(4).min(TASK_ROWS);
    if p.tasks.is_empty() || chip_rows == 0 || w < 12 {
        return 0;
    }
    let th = &app.theme;
    section_header(buf, x, y, w, "TASKS", "", th);
    let right = x + w;
    let (mut cx, mut row) = (x, 0u16);
    let mut shown = 0;
    for (i, command) in p.tasks.iter().enumerate() {
        // A chip is " ▸ command ": the command is cut to the width, and a chip that does not fit wraps.
        let label = util::truncate(command, w.saturating_sub(4) as usize);
        let need = util::width(&label) as u16 + 4;
        if cx + need > right {
            if row + 1 >= chip_rows {
                break;
            }
            row += 1;
            cx = x;
        }
        let ry = y + 1 + row;
        let start = cx;
        cx = hud::button(buf, cx, ry, "▸", &label, th, true);
        hits.push((Rect::new(start, ry, cx - start, 1), Hit::ProjectTask(i)));
        cx += 1;
        shown += 1;
    }
    let hidden = p.tasks.len() - shown;
    if hidden > 0 {
        let more = format!("+{hidden} more");
        if cx + util::width(&more) as u16 <= right {
            hud::put(buf, cx, y + 1 + row, &more, th.dim(), right - cx);
        }
    }
    row + 2
}

/// The spacer row under a card's title: the selected project's pull request with its CI (`PR #42 open ·
/// ✓ CI 12/12`), then its listening ports (`⇄ :3000 :5173 +1`). Each part is drawn whole or left out; the
/// `+N` counts the ports that did not fit. Both are clickable.
fn live_row(buf: &mut Buffer, x: u16, y: u16, w: u16, app: &App, p: &Project, hits: &mut Vec<(Rect, Hit)>) {
    let th = &app.theme;
    let right = x + w;
    let mut cx = x;
    let mut room = w as usize;
    if let Some(pr) = app.project_pr(p) {
        let head = pr_head(pr, th);
        let head_w = spans_width(&head);
        let mut segment = head.clone();
        let mut seg_w = head_w;
        if let Some((text, color)) = ci_part(pr.checks, th) {
            let ci_w = 3 + util::width(&text);
            if head_w + ci_w <= room {
                segment.push((" · ".into(), th.dim()));
                segment.push((text, Style::default().fg(color)));
                seg_w += ci_w;
            }
        }
        if seg_w <= room {
            let refs: Vec<(&str, Style)> = segment.iter().map(|(t, st)| (t.as_str(), *st)).collect();
            cx = hud::put_spans(buf, cx, y, &refs, seg_w as u16);
            hits.push((Rect::new(x, y, seg_w as u16, 1), Hit::ProjectPr));
            room -= seg_w;
        }
    }
    let ports = app.project_ports(p);
    if !ports.is_empty() {
        let sep = if cx > x { 3 } else { 0 };
        if let Some(shown) = ports_shown(ports, room.saturating_sub(sep)) {
            if sep > 0 {
                cx = hud::put(buf, cx, y, " · ", th.dim(), right.saturating_sub(cx));
            }
            cx = hud::put(buf, cx, y, "⇄", th.accent2(), right.saturating_sub(cx));
            for port in &ports[..shown] {
                let token = format!(":{port}");
                let start = cx + 1;
                cx = hud::put(buf, cx, y, &format!(" {token}"), th.accent(), right.saturating_sub(cx));
                hits.push((Rect::new(start, y, util::width(&token) as u16, 1), Hit::Port(*port)));
            }
            if shown < ports.len() {
                cx = hud::put(buf, cx, y, &format!(" +{}", ports.len() - shown), th.dim(), right.saturating_sub(cx));
            }
        }
    }
    let _ = cx;
}

/// The ports as `⇄ :3000 :5173` with the first `shown` ports and `+N` for the rest.
fn ports_text(ports: &[u16], shown: usize) -> String {
    let mut text = String::from("⇄");
    for port in &ports[..shown] {
        text.push_str(&format!(" :{port}"));
    }
    if shown < ports.len() {
        text.push_str(&format!(" +{}", ports.len() - shown));
    }
    text
}

/// How many ports fit in `avail` columns (the most that do); `None` when not even the mark and `+N` fit.
fn ports_shown(ports: &[u16], avail: usize) -> Option<usize> {
    (0..=ports.len()).rev().find(|&shown| util::width(&ports_text(ports, shown)) <= avail)
}

/// The pull request's state and number: `PR #42 open`; the state is dim unless the pull request is open.
fn pr_head(pr: &PrInfo, th: &Theme) -> Vec<(String, Style)> {
    let (label, dim) = match pr.state {
        PrState::Open => ("open", false),
        PrState::Draft => ("draft", true),
        PrState::Merged => ("merged", true),
        PrState::Closed => ("closed", true),
    };
    let label_style = if dim { th.dim() } else { th.text() };
    vec![(format!("PR #{}", pr.number), th.accent_bold()), (format!(" {label}"), label_style)]
}

/// The CI part of a pull request: `✗ CI 2 failing`, `● CI 3 running` or `✓ CI 12/12`; `None` without checks.
fn ci_part(checks: Checks, th: &Theme) -> Option<(String, ratatui::style::Color)> {
    let total = checks.passed + checks.failed + checks.pending;
    if total == 0 {
        return None;
    }
    Some(if checks.failed > 0 {
        (format!("✗ CI {} failing", checks.failed), th.crit)
    } else if checks.pending > 0 {
        (format!("● CI {} running", checks.pending), th.accent2)
    } else {
        (format!("✓ CI {}/{}", checks.passed, total), th.ok)
    })
}

/// Columns of styled text parts written one after another.
fn spans_width(parts: &[(String, Style)]) -> usize {
    parts.iter().map(|(t, _)| util::width(t)).sum()
}

/// The pull request and the ports as footer parts, for a screen without the card: `PR #42 ✓`, then up to
/// three ports (each clickable) and `+N`.
fn footer_live_parts(app: &App, p: &Project) -> Vec<(String, Style, Option<Hit>)> {
    let th = &app.theme;
    let mut parts = Vec::new();
    if let Some(pr) = app.project_pr(p) {
        let checks = pr.checks;
        let (mark, color) = if checks.failed > 0 {
            (" ✗", th.crit)
        } else if checks.pending > 0 {
            (" ●", th.accent2)
        } else if checks.passed > 0 {
            (" ✓", th.ok)
        } else {
            ("", th.accent)
        };
        parts.push((format!("PR #{}{mark}", pr.number), Style::default().fg(color), Some(Hit::ProjectPr)));
    }
    let ports = app.project_ports(p);
    for port in ports.iter().take(3) {
        parts.push((format!(":{port}"), th.accent(), Some(Hit::Port(*port))));
    }
    if ports.len() > 3 {
        parts.push((format!("+{}", ports.len() - 3), th.dim(), None));
    }
    parts
}

/// Section header: bold accent label, an optional count and a faint rule to the edge (as in Settings).
fn section_header(buf: &mut Buffer, x: u16, y: u16, w: u16, label: &str, count: &str, th: &Theme) {
    let mut cx = hud::put(buf, x, y, label, th.accent().add_modifier(Modifier::BOLD), w);
    if !count.is_empty() {
        // Uncommitted changes are ordinary work, not a warning: keep the count in the text color.
        cx = hud::put(buf, cx + 1, y, count, th.text().add_modifier(Modifier::BOLD), 6);
    }
    let start = cx + 1;
    hud::hline(buf, start, y, (x + w).saturating_sub(start), "─", th.line());
}

/// Single letter and color from a porcelain status code: M changed, A added, D deleted, ? new.
fn change_mark(code: &str, th: &Theme) -> (&'static str, ratatui::style::Color) {
    match code.trim().chars().next().unwrap_or(' ') {
        '?' => ("?", th.accent),
        'A' => ("A", th.ok),
        'D' => ("D", th.crit),
        'R' => ("R", th.accent2),
        'U' => ("U", th.crit),
        _ => ("M", th.accent2),
    }
}

fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Short git status on a project row: "● 3 changed ↑1 ↓2", "✓ clean". In a
/// narrow column the words are dropped ("● 3 ↑1").
fn git_badge(p: &crate::projects::Project, wide: bool, th: &Theme) -> Vec<(String, ratatui::style::Color)> {
    if !p.repo {
        // A folder added by hand that is not a git repository: nothing to check.
        return vec![((if wide { "no git" } else { "–" }).into(), th.dim)];
    }
    let Some(g) = p.git.as_ref() else { return vec![("…".into(), th.dim)] };
    let mut v = Vec::new();
    if g.dirty > 0 {
        // Uncommitted work is the normal state of a project, not a warning: the text color.
        v.push((if wide { format!("● {} changed", g.dirty) } else { format!("● {}", g.dirty) }, th.fg));
    } else if wide && g.ahead == 0 && g.behind == 0 {
        v.push(("✓ clean".into(), th.ok));
    } else {
        v.push(("✓".into(), th.ok));
    }
    if g.ahead > 0 {
        v.push((format!(" ↑{}", g.ahead), th.accent2));
    }
    if g.behind > 0 {
        v.push((format!(" ↓{}", g.behind), th.accent));
    }
    v
}

/// The selected project's git status, as a sentence.
fn git_summary(p: &crate::projects::Project, th: &Theme) -> Vec<(String, ratatui::style::Color)> {
    if !p.repo {
        return vec![("not a git repository".into(), th.dim)];
    }
    let Some(g) = p.git.as_ref() else { return vec![("checking git status…".into(), th.dim)] };
    let mut v = Vec::new();
    if g.dirty > 0 {
        let mut text = plural(g.dirty, "uncommitted change", "uncommitted changes");
        if g.untracked > 0 {
            text.push_str(&format!(" ({} new)", g.untracked));
        }
        v.push((text, th.fg));
    } else {
        v.push(("clean".into(), th.ok));
    }
    if g.ahead > 0 {
        v.push((plural(g.ahead, "commit to push", "commits to push"), th.accent2));
    }
    if g.behind > 0 {
        v.push((plural(g.behind, "commit to pull", "commits to pull"), th.accent));
    }
    v
}

/// Providers with a live session (credentials found).
fn signed_in(app: &App) -> Vec<&ProviderState> {
    app.quota_providers().collect()
}

/// The marker of a state on Home, the one the tabs and pane titles show. No pane is on screen here, so nothing spins
/// and a working agent is "…".
fn state_mark(state: AgentState, th: &crate::theme::Theme) -> (&'static str, Style) {
    agent_glyph(state, "…", th)
}

/// Maximum rows shown in the session list.
const MAX_SESSION_ROWS: usize = 4;

/// Maximum background Claude rows (`claude --bg`) shown under the session rows.
const MAX_BG_ROWS: usize = 3;

/// Height of the AI usage panel, capped at `max_h`. When the full multi-bar view exceeds `max_h`,
/// `ai_panel` shrinks providers to one row each, so the panel shrinks to fit that compact height instead
/// of leaving blank rows and starving the System panel below it.
fn ai_height(app: &App, list: &[&ProviderState], sessions: usize, bg: usize, w: u16, max_h: u16) -> u16 {
    let mut base: u16 = 2;
    // Agent and background rows share one spacer row under the session block; the background rows have their own
    // "BACKGROUND" header row above them.
    let rows = sessions.min(MAX_SESSION_ROWS)
        + usize::from(sessions > MAX_SESSION_ROWS)
        + bg.min(MAX_BG_ROWS)
        + usize::from(bg > MAX_BG_ROWS);
    if rows > 0 {
        base += rows as u16 + 1 + u16::from(bg > 0);
    }
    let full_provs: u16 = list
        .iter()
        .map(|p| provider_full_height(app, p, w))
        .sum::<u16>()
        .saturating_add(list.len().saturating_sub(1) as u16);
    let full_h = base + full_provs + u16::from(!list.is_empty());
    if full_h <= max_h {
        return full_h;
    }
    let compact_h = base + list.len() as u16;
    compact_h.min(max_h)
}

fn reset_in(ts: i64) -> String {
    crate::ai::reset_in(ts, crate::util::unix_now())
}

/// Windows that would fill before they reset at the current pace (the 5-hour and the weekly ones), one line each
/// (`pace::line`). The count is the same at every width, so `ai_height` can use it.
fn pace_forecasts(app: &App, p: &ProviderState) -> Vec<crate::pace::Forecast> {
    crate::pace::forecasts(&app.usage_history, p, crate::util::unix_now())
}

/// Age of cached quota numbers ("5m", "2h"); `None` while they are fresh, missing or
/// younger than a minute.
fn cache_age(p: &ProviderState) -> Option<String> {
    if !p.is_stale() || p.usage.as_ref().is_none_or(|u| u.windows.is_empty()) {
        return None;
    }
    let age = ago_ts(p.fetched_at?);
    (age != "now").then_some(age)
}

/// What a provider's name row says after the name about cached numbers (`w`: the panel's text width): the error that
/// kept them from refreshing and their age ("offline · 1h ago"), or the age alone. `true` when the error is in it;
/// an error that does not fit there takes its own row under the bars (`ai_height` counts that row).
fn name_note(p: &ProviderState, w: u16) -> (Option<String>, bool) {
    let has_bars = p.usage.as_ref().is_some_and(|u| !u.windows.is_empty());
    let age = cache_age(p);
    let spinning = p.status == Status::Loading || p.status == Status::Pending;
    let plan_w = p.usage.as_ref().and_then(|u| u.plan.as_ref()).map_or(0, |plan| util::width(plan) + 2);
    // The name, a space, the spinner, "· " before the note, and a cell before the plan chip.
    let used = util::width(p.name) + 1 + if spinning { 2 } else { 0 } + 2 + 1 + plan_w;
    let room = (w as usize).saturating_sub(used);
    if let Status::Error(e) = &p.status
        && has_bars
    {
        let full = match &age {
            Some(a) => format!("{e} · {a} ago"),
            None => e.clone(),
        };
        if util::width(&full) <= room {
            return (Some(full), true);
        }
    }
    (age.map(|a| format!("{a} ago")).filter(|t| util::width(t) <= room), false)
}

/// One line for an expired login that fits `w` cells: "expired · run claude to refresh", or without
/// "to refresh" when the panel is narrow.
fn expired_hint(p: &ProviderState, w: u16) -> String {
    let full = format!("expired · run {} to refresh", p.login_hint);
    if util::width(&full) as u16 <= w { full } else { format!("expired · run {}", p.login_hint) }
}

/// One background Claude session: `… Fix the build`, its mapped state at the right edge (falling back to the
/// CLI's raw word only for unknown states). The section's "BACKGROUND" header says what the rows are. The name
/// is the session's name, or its folder when it has none.
fn bg_row(buf: &mut Buffer, x: u16, y: u16, w: u16, s: &crate::bg::BgSession, th: &Theme) {
    use crate::bg::BgKind;
    let (state, label) = match s.kind() {
        BgKind::Working => (Some(AgentState::Working), "working"),
        BgKind::NeedsYou => (Some(AgentState::NeedsYou), "needs you"),
        BgKind::Done => (Some(AgentState::Idle), "done"),
        BgKind::Failed => (Some(AgentState::Error), "failed"),
        BgKind::Other => (None, s.state.as_str()),
    };
    let (glyph, style) = state.map_or(("·", th.dim()), |state| state_mark(state, th));
    // Only the glyph takes the warning color; "needs you" stays in the text color so light themes stay readable.
    let color = if state == Some(AgentState::NeedsYou) { th.fg } else { style.fg.unwrap_or(th.dim) };
    hud::put(buf, x, y, glyph, style, 1);
    let folder = s.cwd.as_ref().and_then(|c| c.file_name()).map(|n| n.to_string_lossy().into_owned());
    let place = if s.name.is_empty() { folder.unwrap_or_default() } else { s.name.clone() };
    // The title starts two cells in; one cell stays free before the state at the right edge.
    let text_x = x + 2;
    let room = (x + w).saturating_sub(text_x + util::width(label) as u16 + 1);
    hud::put(buf, text_x, y, &util::truncate(&place, room as usize), th.text(), room);
    hud::put_right(buf, x + w, y, label, Style::default().fg(color));
}

/// "◆ 2 need you" on the AI panel's top line, after its title: opens the Agent Inbox. Drawn only while an agent needs
/// you and the line has room for it beside the title and the age tag.
fn inbox_chip(
    buf: &mut Buffer,
    area: Rect,
    tag: &str,
    sessions: &[crate::app::AgentSession],
    th: &Theme,
    hits: &mut Vec<(Rect, Hit)>,
) {
    let needs = sessions.iter().filter(|s| s.state == AgentState::NeedsYou).count();
    if needs == 0 {
        return;
    }
    let tail = format!(" {needs} {} you ", if needs == 1 { "needs" } else { "need" });
    // After " AI usage " (the title and a blank on each side); the age tag keeps the right end.
    let x = area.x + 12;
    let tag_w = if tag.is_empty() { 0 } else { util::width(tag) as u16 + 4 };
    let room = area.right().saturating_sub(1 + tag_w).saturating_sub(x);
    let w = (2 + util::width(&tail)) as u16;
    if w > room {
        return;
    }
    let glyph = Style::default().fg(th.warn).add_modifier(Modifier::BOLD);
    let words = th.text().add_modifier(Modifier::BOLD);
    let end = hud::put_spans(buf, x, area.y, &[(" ", words), ("◆", glyph), (&tail, words)], w);
    hits.push((Rect::new(x, area.y, end - x, 1), Hit::Inbox));
}

fn ai_panel(
    buf: &mut Buffer,
    area: Rect,
    app: &App,
    list: &[&ProviderState],
    sessions: &[crate::app::AgentSession],
    bg: &[(usize, &crate::bg::BgSession)],
    hits: &mut Vec<(Rect, Hit)>,
) {
    let th = &app.theme;
    hits.push((area, Hit::AiRefresh));
    let newest = list.iter().filter(|p| p.status == Status::Ok).filter_map(|p| p.fetched_at).max();
    let tag = newest.map(|t| format!("{} ago", ago_ts(t))).unwrap_or_default();
    let inner = hud::frame(buf, area, "AI usage", &tag, false, th);
    if inner.height == 0 || inner.width < 16 {
        return;
    }
    inbox_chip(buf, area, &tag, sessions, th, hits);
    let ms = app.started.elapsed().as_millis();
    let x = inner.x + 1;
    let w = inner.width.saturating_sub(2);
    let bottom = inner.bottom();
    let mut y = inner.y;
    // Open AI sessions: clicking one jumps to that tab. Background Claude sessions follow them, under the same
    // spacer row; clicking one attaches to it in a new tab.
    if !sessions.is_empty() || !bg.is_empty() {
        for sess in sessions.iter().take(MAX_SESSION_ROWS) {
            if y >= bottom {
                break;
            }
            let (glyph, style) = state_mark(sess.state, th);
            let color = style.fg.unwrap_or(th.fg);
            let label = sess.state.label();
            // A session that just changed state lights its row up in its color, fading back.
            if let Some(t) = app.fx.raw(crate::app::fx::Fx::Agent(sess.pane)) {
                let glow = crate::theme::Theme::mix(th.bg, color, 0.35 * (1.0 - t));
                hud::set_bg_row(buf, inner.x, y, inner.width, glow);
            }
            let cx = hud::put(buf, x, y, glyph, style, 1);
            let cx = hud::put(buf, cx + 1, y, sess.kind, th.text().add_modifier(Modifier::BOLD), w);
            let room = (x + w).saturating_sub(cx + util::width(label) as u16 + 4);
            hud::put(buf, cx, y, &format!(" · {}", util::truncate(&sess.place, room as usize)), th.dim(), room + 3);
            let label_color = if sess.state == AgentState::NeedsYou { th.fg } else { color };
            hud::put_right(buf, x + w, y, label, Style::default().fg(label_color));
            hits.push((Rect::new(inner.x, y, inner.width, 1), Hit::Tab(app.tabs[sess.tab].id)));
            y += 1;
        }
        if sessions.len() > MAX_SESSION_ROWS && y < bottom {
            hud::put(buf, x, y, &format!("+{} more", sessions.len() - MAX_SESSION_ROWS), th.dim(), w);
            y += 1;
        }
        // Running, waiting and unknown sessions take the rows first; finished ones only fill what is left (stable,
        // so each group keeps its newest-first order).
        let mut rows: Vec<(usize, &crate::bg::BgSession)> = bg.to_vec();
        rows.sort_by_key(|(_, s)| matches!(s.kind(), crate::bg::BgKind::Done | crate::bg::BgKind::Failed));
        // The "BACKGROUND" header takes a row only when a session row still fits under it; with one row left the
        // session is shown without the header.
        if !bg.is_empty() && bottom.saturating_sub(y) >= 2 {
            section_header(buf, x, y, w, "BACKGROUND", "", th);
            y += 1;
        }
        for &(index, s) in rows.iter().take(MAX_BG_ROWS) {
            if y >= bottom {
                break;
            }
            bg_row(buf, x, y, w, s, th);
            hits.push((Rect::new(inner.x, y, inner.width, 1), Hit::BgSession(index)));
            y += 1;
        }
        if bg.len() > MAX_BG_ROWS && y < bottom {
            hud::put(buf, x, y, &format!("+{} more", bg.len() - MAX_BG_ROWS), th.dim(), w);
            y += 1;
        }
        y += 1;
    }
    let prov_room = bottom.saturating_sub(y);
    if list.is_empty() || prov_room == 0 {
        return;
    }
    let full_need: u16 = list
        .iter()
        .map(|p| provider_full_height(app, p, w))
        .sum::<u16>()
        .saturating_add(list.len().saturating_sub(1) as u16);
    if full_need <= prov_room {
        for p in list {
            draw_provider_full(buf, inner, x, &mut y, w, bottom, ms, app, p);
        }
        return;
    }
    // Not every provider fits in full: shrink to one row each (name, bar and highest window). If even
    // those do not all fit, keep the providers closest to their limits visible and count the rest.
    let name_w = list.iter().map(|p| util::width(p.name) as u16).max().unwrap_or(8).min(w.saturating_sub(14).max(8));
    if list.len() <= prov_room as usize {
        for p in list {
            draw_provider_compact(buf, x, y, w, name_w, app, p, None);
            y += 1;
        }
    } else if prov_room == 1 {
        let best = (0..list.len()).max_by_key(|&i| (list[i].peak(), std::cmp::Reverse(i))).unwrap_or(0);
        draw_provider_compact(buf, x, y, w, name_w, app, list[best], Some(list.len() - 1));
    } else {
        let slots = (prov_room as usize) - 1;
        let mut by_peak: Vec<usize> = (0..list.len()).collect();
        by_peak.sort_by_key(|&i| (std::cmp::Reverse(list[i].peak()), i));
        let mut shown: Vec<usize> = by_peak[..slots].to_vec();
        shown.sort_unstable();
        let hidden = &by_peak[slots..];
        for i in shown {
            draw_provider_compact(buf, x, y, w, name_w, app, list[i], None);
            y += 1;
        }
        let highest = hidden.iter().filter_map(|&i| list[i].peak()).max();
        let summary = match highest {
            Some(pct) => format!("+{} more · highest {pct}%", hidden.len()),
            None => format!("+{} more", hidden.len()),
        };
        hud::put(buf, x, y, &util::truncate(&summary, w as usize), th.dim(), w);
    }
}

/// Rows a single provider takes in the full AI panel layout (without the trailing blank row).
fn provider_full_height(app: &App, p: &ProviderState, w: u16) -> u16 {
    let bars = p.usage.as_ref().map(|u| u.windows.len().min(3) as u16).unwrap_or(1).max(1);
    let has_bars = p.usage.as_ref().is_some_and(|u| !u.windows.is_empty());
    let note = u16::from(match p.status {
        Status::Error(_) => has_bars && !name_note(p, w).1,
        Status::Expired => has_bars,
        _ => false,
    });
    let pace = pace_forecasts(app, p).len() as u16;
    1 + bars + note + pace
}

/// Draws one provider in full (header, up to three window bars, optional note and pace forecasts).
#[allow(clippy::too_many_arguments)]
fn draw_provider_full(
    buf: &mut Buffer,
    inner: Rect,
    x: u16,
    y: &mut u16,
    w: u16,
    bottom: u16,
    ms: u128,
    app: &App,
    p: &ProviderState,
) {
    let th = &app.theme;
    if *y + 2 > bottom {
        return;
    }
    let ok = p.status == Status::Ok;
    hud::set_bg_row(buf, inner.x, *y, inner.width, th.raised);
    let name_style = th.text().add_modifier(Modifier::BOLD);
    let cx = hud::put(buf, x, *y, p.name, name_style, w);
    let spinning = p.status == Status::Loading || p.status == Status::Pending;
    if spinning {
        hud::put(buf, cx + 1, *y, hud::spinner(ms), th.dim_on(th.raised), 1);
    }
    let plan_x = match p.usage.as_ref().and_then(|u| u.plan.clone()) {
        Some(plan) => {
            let chip = format!(" {} ", capitalize(&plan.to_lowercase()));
            hud::put_right(buf, x + w, *y, &chip, Style::default().fg(th.accent2).bg(th.raised))
        }
        None => x + w,
    };
    // Cached numbers ("~" below): why they did not refresh and how old they are, e.g. "· offline · 5m ago".
    // Home redraws at least once a minute, so the age keeps up without extra wakeups.
    let (note, error_shown) = name_note(p, w);
    if let Some(note) = note {
        let ax = cx + if spinning { 3 } else { 1 };
        hud::put_spans(
            buf,
            ax,
            *y,
            &[("· ", Style::default().fg(th.line).bg(th.raised)), (&note, th.dim_on(th.raised))],
            plan_x.saturating_sub(ax + 1),
        );
    }
    *y += 1;
    match &p.usage {
        Some(u) if !u.windows.is_empty() => {
            for win in u.windows.iter().take(3) {
                if *y >= bottom {
                    break;
                }
                // The bar and the number slide to a new value.
                let pct = app.fx.tween(&format!("ai:{}:{}", p.id, win.label), win.used as f64, 1.0);
                let color = if ok { th.level(pct) } else { th.dim };
                hud::put(buf, x, *y, &crate::ai::window_name(&win.label), th.dim().add_modifier(Modifier::BOLD), 5);
                let reset = win.resets_at.map(reset_in).unwrap_or_default();
                let bar_w = w.saturating_sub(5 + 5 + 7);
                hud::bar(buf, x + 5, *y, bar_w, pct, color, th);
                let pct_s = format!("{}{}%", if ok { "" } else { "~" }, pct.round() as u64);
                hud::put(buf, x + 5 + bar_w, *y, &util::pad_left(&pct_s, 5), Style::default().fg(color), 5);
                hud::put(buf, x + 10 + bar_w, *y, &util::pad_left(&reset, 7), th.dim(), 7);
                *y += 1;
            }
        }
        _ => {
            let msg = match &p.status {
                Status::Error(e) => e.clone(),
                Status::Expired => expired_hint(p, w),
                _ => "connecting…".into(),
            };
            hud::put(buf, x, *y, &msg, th.dim(), w);
            *y += 1;
        }
    }
    let has_bars = p.usage.as_ref().is_some_and(|u| !u.windows.is_empty());
    let cached_note = match (&p.status, &p.usage) {
        (Status::Error(e), Some(_)) if has_bars && !error_shown => Some(e.clone()),
        (Status::Expired, Some(_)) if has_bars => Some(expired_hint(p, w)),
        _ => None,
    };
    if let Some(note) = cached_note
        && *y < bottom
    {
        // The age of the cached numbers is on the name row.
        hud::put(buf, x, *y, &note, th.dim(), w);
        *y += 1;
    }
    let now = crate::util::unix_now();
    for f in pace_forecasts(app, p) {
        if *y >= bottom {
            break;
        }
        let text = crate::pace::line(&f, now, &jiff::tz::TimeZone::system(), w as usize);
        // Only the warning glyph takes `th.warn`; the words stay in the text color so light themes stay readable.
        if let Some(rest) = text.strip_prefix('▲') {
            hud::put_spans(buf, x, *y, &[("▲", Style::default().fg(th.warn)), (rest, th.text())], w);
        } else {
            hud::put(buf, x, *y, &text, th.text(), w);
        }
        *y += 1;
    }
    *y += 1;
}

/// Draws one provider on a single row: its name, a compact bar for its highest window and its percentage
/// (with an optional `+N` suffix when only one row is left for several providers).
#[allow(clippy::too_many_arguments)]
fn draw_provider_compact(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    w: u16,
    name_w: u16,
    app: &App,
    p: &ProviderState,
    more: Option<usize>,
) {
    let th = &app.theme;
    let more_text = more.map(|n| format!(" +{n}")).unwrap_or_default();
    let more_w = util::width(&more_text) as u16;
    let right = (x + w).saturating_sub(more_w);
    if more_w > 0 {
        hud::put_right(buf, x + w, y, &more_text, th.dim());
    }
    let row_w = right.saturating_sub(x);
    let name_w = name_w.min(row_w.saturating_sub(6));
    hud::put(buf, x, y, &util::truncate(p.name, name_w as usize), th.text().add_modifier(Modifier::BOLD), name_w);
    let ok = p.status == Status::Ok;
    if let Some(pct) = p.peak() {
        let color = if ok { th.level(pct as f64) } else { th.dim };
        let pct_s = format!("{}{}%", if ok { "" } else { "~" }, pct);
        let pct_w = util::width(&pct_s) as u16;
        let bar_x = x + name_w + 1;
        let bar_w = right.saturating_sub(bar_x + pct_w + 1);
        if bar_w >= 4 {
            hud::bar(buf, bar_x, y, bar_w, pct as f64, color, th);
        }
        hud::put_right(buf, right, y, &pct_s, Style::default().fg(color));
    } else {
        let msg = match &p.status {
            Status::Expired => "expired",
            Status::Error(e) => e.as_str(),
            _ => "…",
        };
        let room = right.saturating_sub(x + name_w + 1);
        hud::put_right(buf, right, y, &util::truncate(msg, room as usize), th.dim());
    }
}

/// The CPU graph's scale in percent: the smallest of 25, 50 and 100 that holds `peak`, the highest sample in the
/// history. Only Home uses it; the System screen keeps the full 0-100 scale.
fn cpu_ceiling(peak: f32) -> u32 {
    [25u32, 50].into_iter().find(|&c| peak <= c as f32).unwrap_or(100)
}

fn system_panel(buf: &mut Buffer, area: Rect, app: &App, hits: &mut Vec<(Rect, Hit)>) {
    let th = &app.theme;
    hits.push((area, Hit::TabSystem));
    let s = &app.sensors;
    let inner = hud::frame(buf, area, "System", "details ›", false, th);
    if inner.height == 0 || inner.width < 16 {
        return;
    }
    let x = inner.x + 1;
    let w = inner.width.saturating_sub(2);
    // Battery at the very bottom; the other rows stay above it.
    let bat_h = super::battery_rows(app, inner.height);
    if bat_h > 0 {
        let by = inner.bottom() - bat_h;
        super::battery_block(buf, Rect::new(inner.x + 1, by, inner.width.saturating_sub(2), bat_h), app);
    }
    let bottom = inner.bottom() - if bat_h > 0 { bat_h + 1 } else { 0 };
    let mut y = inner.y;
    let Some(last) = &s.last else {
        hud::put(
            buf,
            x,
            y,
            &format!("{} reading sensors…", hud::spinner(app.started.elapsed().as_millis())),
            th.dim(),
            w,
        );
        return;
    };
    let metric = |buf: &mut Buffer, y: u16, label: &str, pct: f64| {
        // The bar and the number slide to a new value.
        let pct = app.fx.tween(&format!("home:{label}"), pct, 1.0);
        hud::put(buf, x, y, label, th.dim().add_modifier(Modifier::BOLD), 5);
        let bar_w = w.saturating_sub(5 + 5);
        hud::bar(buf, x + 5, y, bar_w, pct, th.level(pct), th);
        hud::put_right(buf, x + w, y, &format!("{pct:.0}%"), Style::default().fg(th.level(pct)));
    };
    // The CPU graph takes the rows the fixed lines leave free, up to 10. RAM is a line without a graph (memory barely
    // changes). Fixed rows: CPU, gap, RAM, info, gap, disks, gap, NET, UP. In tight spaces a 1-2 row CPU graph comes
    // before NET/UP.
    let disks = last.disks.len().min(2) as u16;
    let avail = bottom.saturating_sub(y);
    let spare = avail.saturating_sub(8 + disks);
    let cpu_g = if spare >= 2 { spare.min(10) } else { avail.saturating_sub(5 + disks).min(2) };
    if y < bottom {
        metric(buf, y, "CPU", last.cpu as f64);
        y += 1;
    }
    if cpu_g > 0 && y + cpu_g <= bottom {
        // The scale fits the highest sample, so a 20-40% load uses the graph's height.
        let peak = s.cpu_hist.iter().copied().fold(0.0, f32::max);
        let ceiling = cpu_ceiling(peak);
        let vals: Vec<f64> = s.cpu_hist.iter().map(|v| (*v as f64 / ceiling as f64).min(1.0)).collect();
        hud::braille_area(buf, Rect::new(x, y, w, cpu_g), &vals, th.accent_dim, th.accent);
        // A scale below 100% is named, so the graph's height reads honestly. The label goes on after the graph.
        if ceiling < 100 && cpu_g >= 2 && w >= 12 {
            hud::put_right(buf, x + w, y, &format!("{ceiling}%"), th.dim());
        }
        y += cpu_g;
    }
    y += 1;
    if y < bottom {
        metric(buf, y, "RAM", s.mem_pct() as f64);
        y += 1;
    }
    if y < bottom {
        let info = format!("{} of {}", util::fmt_bytes(last.mem_used), util::fmt_bytes(last.mem_total));
        hud::put(buf, x + 5, y, &info, th.dim(), w.saturating_sub(5));
        y += 2;
    }
    for d in last.disks.iter().take(2) {
        if y >= bottom {
            break;
        }
        let pct = if d.total > 0 { d.used as f64 / d.total as f64 * 100.0 } else { 0.0 };
        metric(buf, y, &util::truncate(&d.mount, 4), pct);
        y += 1;
    }
    y += 1;
    if y < bottom {
        if let Some((rx, tx)) = last.network_rates {
            hud::put_spans(
                buf,
                x,
                y,
                &[
                    ("NET  ", th.dim().add_modifier(Modifier::BOLD)),
                    ("↓ ", Style::default().fg(th.accent2)),
                    (&util::fmt_rate(rx), th.text()),
                    ("   ↑ ", Style::default().fg(th.accent)),
                    (&util::fmt_rate(tx), th.text()),
                ],
                w,
            );
        } else {
            hud::put(buf, x, y, "NET  unavailable", th.dim(), w);
        }
        y += 1;
    }
    if y < bottom {
        let up = util::fmt_duration(Duration::from_secs(last.uptime));
        hud::put_spans(buf, x, y, &[("UP   ", th.dim().add_modifier(Modifier::BOLD)), (&up, th.text())], w);
    }
}

#[cfg(test)]
mod tests {
    use super::{cpu_ceiling, ports_shown, ports_text};

    /// The CPU graph scales to its highest sample: the smallest of 25, 50 and 100 percent that holds it.
    #[test]
    fn cpu_graph_scale_is_the_smallest_nice_ceiling() {
        assert_eq!(cpu_ceiling(0.0), 25);
        assert_eq!(cpu_ceiling(20.0), 25);
        assert_eq!(cpu_ceiling(25.0), 25);
        assert_eq!(cpu_ceiling(25.5), 50);
        assert_eq!(cpu_ceiling(37.0), 50);
        assert_eq!(cpu_ceiling(50.0), 50);
        assert_eq!(cpu_ceiling(50.5), 100);
        assert_eq!(cpu_ceiling(90.0), 100);
        assert_eq!(cpu_ceiling(100.0), 100);
    }

    /// The port list names the shown ports and counts the rest as `+N`.
    #[test]
    fn ports_text_lists_shown_ports_and_counts_the_rest() {
        let ports = [3000, 5173];
        assert_eq!(ports_text(&ports, 2), "⇄ :3000 :5173");
        assert_eq!(ports_text(&ports, 1), "⇄ :3000 +1");
        assert_eq!(ports_text(&ports, 0), "⇄ +2");
        assert_eq!(ports_text(&[], 0), "⇄");
    }

    /// The most ports that fit are shown; too little room for even the mark and `+N` gives `None`.
    #[test]
    fn ports_shown_takes_the_most_that_fit() {
        let ports = [3000, 5173];
        assert_eq!(ports_shown(&ports, 80), Some(2));
        assert_eq!(ports_shown(&ports, 13), Some(2));
        assert_eq!(ports_shown(&ports, 12), Some(1));
        assert_eq!(ports_shown(&ports, 11), Some(1));
        assert_eq!(ports_shown(&ports, 10), Some(1));
        assert_eq!(ports_shown(&ports, 9), Some(0));
        assert_eq!(ports_shown(&ports, 4), Some(0));
        assert_eq!(ports_shown(&ports, 3), None);
        assert_eq!(ports_shown(&ports, 0), None);
    }

    /// With no ports only the mark is needed.
    #[test]
    fn ports_shown_for_an_empty_list_needs_only_the_mark() {
        assert_eq!(ports_shown(&[], 1), Some(0));
        assert_eq!(ports_shown(&[], 40), Some(0));
        assert_eq!(ports_shown(&[], 0), None);
    }
}
