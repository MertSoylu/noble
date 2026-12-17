//! SYSTEM: CPU history and cores, memory/network/disks, sortable process table.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use super::hud;
use crate::app::{App, Hit, SortKey};
use crate::util;

pub fn draw(buf: &mut Buffer, area: Rect, app: &App, hits: &mut Vec<(Rect, Hit)>) {
    let th = &app.theme;
    if area.width < 30 || area.height < 6 {
        hud::too_small(buf, area, th);
        return;
    }
    if area.height < 9 {
        processes(buf, area, app, hits);
        return;
    }
    let area = if area.width >= 80 { Rect::new(area.x + 1, area.y, area.width - 2, area.height) } else { area };
    let top_h = if area.height >= 30 { area.height * 2 / 5 } else { (area.height / 2).max(8) }.min(area.height - 5);
    let top = Rect::new(area.x, area.y, area.width, top_h);
    let procs_area = Rect::new(area.x, area.y + top_h, area.width, area.height - top_h);
    if area.width >= 90 {
        let cpu_w = area.width * 3 / 5;
        cpu(buf, Rect::new(top.x, top.y, cpu_w, top.height), app, false);
        memory(buf, Rect::new(top.x + cpu_w + 1, top.y, top.width - cpu_w - 1, top.height), app);
    } else {
        cpu(buf, top, app, true);
    }
    processes(buf, procs_area, app, hits);
}

fn cpu(buf: &mut Buffer, area: Rect, app: &App, compact: bool) {
    let th = &app.theme;
    let s = &app.sensors;
    let tag = match &s.last {
        Some(last) => {
            let ghz =
                if last.freq_mhz > 0 { format!(" · {:.1} GHz", last.freq_mhz as f64 / 1000.0) } else { String::new() };
            format!("{:.0}% · {} cores{ghz}", last.cpu, s.info.cores)
        }
        None => "warming up".into(),
    };
    let inner = hud::frame(buf, area, "CPU", &tag, false, th);
    if inner.height < 2 || inner.width < 10 {
        return;
    }
    let x = inner.x + 1;
    let w = inner.width.saturating_sub(2);
    hud::set_bg_row(buf, inner.x, inner.y, inner.width, th.raised);
    hud::put(buf, x, inner.y, &util::truncate(&s.info.cpu_brand, w as usize), th.text(), w);
    let Some(last) = &s.last else { return };
    // A single-column monitor still has room for memory and transfer rates under the graph.
    let summary = compact && inner.height >= 4;
    if summary {
        let y = inner.bottom() - 1;
        let ram = format!("RAM  {} / {}", util::fmt_bytes(last.mem_used), util::fmt_bytes(last.mem_total));
        let net = match last.network_rates {
            Some((rx, tx)) => format!("↓ {}   ↑ {}", util::fmt_rate(rx), util::fmt_rate(tx)),
            None => "Network unavailable".into(),
        };
        hud::set_bg_row(buf, inner.x, y, inner.width, th.raised);
        hud::put(buf, x, y, &ram, th.accent2(), w);
        if util::width(&ram) + util::width(&net) + 2 <= w as usize {
            hud::put_right(buf, x + w, y, &net, th.text());
        }
    }
    let cores = last.cores.len().max(1);
    let col_w: u16 = 16;
    let cols = core_columns(cores, (w / col_w).clamp(1, 8) as usize);
    let core_rows = cores.div_ceil(cols) as u16;
    let avail = inner.height.saturating_sub(1 + u16::from(summary));
    let core_rows = if avail >= core_rows + 3 { core_rows } else { 0 };
    let graph_h = avail.saturating_sub(core_rows + if core_rows > 0 { 1 } else { 0 });
    if graph_h > 0 {
        let start = s.cpu_hist.len().saturating_sub(usize::from(w) * 2);
        let vals: Vec<f64> = s.cpu_hist.iter().skip(start).map(|v| *v as f64 / 100.0).collect();
        if !vals.is_empty() {
            let avg = vals.iter().sum::<f64>() * 100.0 / vals.len() as f64;
            let peak = vals.iter().copied().fold(0.0, f64::max) * 100.0;
            let stats = format!("avg {avg:.0}%  peak {peak:.0}%");
            if util::width(&s.info.cpu_brand) + 2 + util::width(&stats) <= w as usize {
                hud::put_right(buf, x + w, inner.y, &stats, th.accent2());
            }
        }
        hud::braille_area(buf, Rect::new(x, inner.y + 1, w, graph_h), &vals, th.accent_dim, th.accent);
    }
    if core_rows > 0 {
        let y0 = inner.y + 1 + graph_h + 1;
        let cell_w = w / cols as u16;
        for (i, v) in last.cores.iter().enumerate() {
            let (row, col) = ((i / cols) as u16, (i % cols) as u16);
            let cx = x + col * cell_w;
            let y = y0 + row;
            let pct = app.fx.tween(&format!("sys:core:{i}"), *v as f64, 1.0);
            hud::put(buf, cx, y, &format!("{:>2}", i + 1), th.dim(), 2);
            let bar_w = cell_w.saturating_sub(2 + 1 + 5 + 1);
            hud::bar(buf, cx + 3, y, bar_w, pct, th.level(pct), th);
            hud::put(buf, cx + 3 + bar_w, y, &format!("{pct:>4.0}%"), Style::default().fg(th.level(pct)), 5);
        }
    }
}

/// Columns of the per-core grid: the largest count up to `max_cols` that divides `cores` evenly, so the
/// last row is full, when that count is at least half of `max_cols`; otherwise `max_cols` (a short last
/// row). With no more cores than `max_cols` they fit on one row, so the grid has one column per core.
fn core_columns(cores: usize, max_cols: usize) -> usize {
    let max_cols = max_cols.max(1);
    let cores = cores.max(1);
    if cores <= max_cols {
        return cores;
    }
    let even = (1..=max_cols).rev().find(|&c| cores.is_multiple_of(c)).unwrap_or(1);
    if even >= max_cols.div_ceil(2) { even } else { max_cols }
}

fn memory(buf: &mut Buffer, area: Rect, app: &App) {
    let th = &app.theme;
    let s = &app.sensors;
    let inner = hud::frame(buf, area, "Memory · Net · Disk", "", false, th);
    if inner.height < 2 || inner.width < 16 {
        return;
    }
    let Some(last) = &s.last else { return };
    let x = inner.x + 1;
    let w = inner.width.saturating_sub(2);
    // Battery at the very bottom; memory, network and disks stay above it.
    let bat_h = super::battery_rows(app, inner.height + 4);
    if bat_h > 0 {
        let by = inner.bottom() - bat_h;
        super::battery_block(buf, Rect::new(x, by, w, bat_h), app);
    }
    let bottom = inner.bottom() - if bat_h > 0 { bat_h + 1 } else { 0 };
    let mut y = inner.y;
    let gauge = |buf: &mut Buffer, y: u16, label: &str, used: u64, total: u64| {
        let pct = if total > 0 { used as f64 / total as f64 * 100.0 } else { 0.0 };
        let pct = app.fx.tween(&format!("sys:{label}"), pct, 1.0);
        hud::put(buf, x, y, label, th.dim(), 5);
        let right = format!("{} / {}", util::fmt_bytes(used), util::fmt_bytes(total));
        let bar_w = w.saturating_sub(5 + util::width(&right) as u16 + 1);
        hud::bar(buf, x + 5, y, bar_w, pct, th.level(pct), th);
        hud::put_right(buf, x + w, y, &right, th.text());
    };
    gauge(buf, y, "RAM", last.mem_used, last.mem_total);
    y += 1;
    if last.swap_total > 0 && y < bottom {
        gauge(buf, y, "SWAP", last.swap_used, last.swap_total);
        y += 1;
    }
    y += 1;
    let max = s.rx_hist.iter().chain(s.tx_hist.iter()).fold(64.0 * 1024.0, |m, v| if *v > m { *v } else { m });
    let disk_rows = last.disks.len().min(4) as u16;
    let net_space = bottom.saturating_sub(y + disk_rows);
    if net_space > 0 {
        if let Some((rx, tx)) = last.network_rates {
            let end = hud::put_spans(
                buf,
                x,
                y,
                // Each rate takes the color of its graph below: download accent2, upload accent.
                &[
                    ("↓ ", Style::default().fg(th.accent2)),
                    (&util::fmt_rate(rx), Style::default().fg(th.accent2)),
                    ("   ↑ ", Style::default().fg(th.accent)),
                    (&util::fmt_rate(tx), Style::default().fg(th.accent)),
                ],
                w,
            );
            let peak = format!("peak {}", util::fmt_rate(max));
            if end + 2 + util::width(&peak) as u16 <= x + w {
                hud::put_right(buf, x + w, y, &peak, th.dim());
            }
        } else {
            hud::put(buf, x, y, "Network unavailable", th.dim(), w);
        }
        y += 1;
    }
    if net_space >= 4 && last.network_rates.is_some() {
        let net_rows = net_space - 2;
        let half = net_rows / 2;
        let rx: Vec<f64> = s.rx_hist.iter().map(|v| (v / max).sqrt()).collect();
        let tx: Vec<f64> = s.tx_hist.iter().map(|v| (v / max).sqrt()).collect();
        // Each graph stays in its rate's color, only darker toward the bottom: fading into the line color turned
        // low rates into gray dots that matched neither label.
        let low = |c: ratatui::style::Color| crate::theme::Theme::mix(c, th.bg, 0.4);
        hud::braille_area(buf, Rect::new(x, y, w, half), &rx, low(th.accent2), th.accent2);
        y += half;
        hud::braille_area(buf, Rect::new(x, y, w, net_rows - half), &tx, low(th.accent), th.accent);
        y += net_rows - half + 1;
    } else if net_space >= 2 {
        y += 1;
    }
    for d in last.disks.iter().take(4) {
        if y >= bottom {
            break;
        }
        let label = util::truncate(&d.mount, 4);
        let pct = if d.total > 0 { d.used as f64 / d.total as f64 * 100.0 } else { 0.0 };
        let pct = app.fx.tween(&format!("sys:disk:{}", d.mount), pct, 1.0);
        hud::put(buf, x, y, &label, th.dim(), 5);
        let right = format!("{} free", util::fmt_bytes(d.total.saturating_sub(d.used)));
        let bar_w = w.saturating_sub(5 + util::width(&right) as u16 + 1);
        hud::bar(buf, x + 5, y, bar_w, pct, th.level(pct), th);
        hud::put_right(buf, x + w, y, &right, th.dim());
        y += 1;
    }
}

fn processes(buf: &mut Buffer, area: Rect, app: &App, hits: &mut Vec<(Rect, Hit)>) {
    let th = &app.theme;
    let procs = app.visible_procs();
    let total = app.sensors.last.as_ref().map(|s| s.proc_count).unwrap_or(0);
    let arrow = if app.system.desc { "▼" } else { "▲" };
    let sort_name = match app.system.sort {
        SortKey::Cpu => "CPU",
        SortKey::Mem => "MEM",
        SortKey::Pid => "PID",
        SortKey::Name => "NAME",
    };
    let tag = if area.width < 40 {
        format!("{total}")
    } else if app.system.filter.is_empty() {
        format!("{total} · sort {sort_name} {arrow}")
    } else {
        format!("{}/{total} · sort {sort_name} {arrow}", procs.len())
    };
    let inner = hud::frame(buf, area, "Processes", &tag, true, th);
    if inner.height < 3 || inner.width < 24 {
        return;
    }
    let x = inner.x + 1;
    let w = inner.width.saturating_sub(2);
    let mut y = inner.y;
    if app.system.filtering || !app.system.filter.is_empty() {
        let cursor = if app.system.filtering { "▏" } else { "" };
        let count = format!("{} match", procs.len());
        let room = w.saturating_sub(util::width(&count) as u16 + 2);
        let query = util::truncate_left(&app.system.filter, room.saturating_sub(3) as usize);
        hud::put_spans(buf, x, y, &[("/ ", th.accent()), (&query, th.accent_bold()), (cursor, th.accent())], room);
        // Match count on the right while a filter is active.
        if !app.system.filter.is_empty() {
            hud::put_right(buf, x + w, y, &count, th.dim());
        }
        y += 1;
    }
    // Columns: PID | NAME | CPU% + bar | MEM. NAME keeps its natural width (the longest listed name plus 2, at
    // least 16) so the numbers stay next to the names; the bar takes all the spare width (at least 12 cells), so MEM
    // ends at the panel's right edge. On a narrow panel NAME takes whatever the 12-cell bar leaves.
    // The longest name comes from the whole filtered list, so the columns do not move while scrolling.
    let (pid_w, cpu_w, mem_w) = if w < 36 { (7u16, 6u16, 6u16) } else { (8, 7, 9) };
    let longest = procs.iter().map(|p| util::width(&p.name)).max().unwrap_or(0);
    let natural = (longest + 2).max(16) as u16;
    let bar_w = if w >= 70 {
        let spare = (w as usize).saturating_sub((pid_w + cpu_w + 1 + mem_w + natural) as usize);
        spare.max(12) as u16
    } else {
        0
    };
    let name_w = w.saturating_sub(pid_w + cpu_w + 1 + bar_w + mem_w).min(if bar_w > 0 { natural } else { u16::MAX });
    // The bars fill relative to the busiest listed process; the 5% floor keeps an idle list from showing
    // full bars for 0.1%. The colors stay by absolute load.
    let top = procs.iter().map(|p| p.cpu as f64).fold(0.0, f64::max);
    let header = |key: SortKey, label: &str| {
        let active = app.system.sort == key;
        let text = if active { format!("{label}{arrow}") } else { label.to_string() };
        let style = if active { th.accent_bold() } else { th.dim().add_modifier(Modifier::BOLD) };
        (text, style)
    };
    let cols = [
        (SortKey::Pid, "PID", pid_w, true),
        (SortKey::Name, "NAME", name_w, false),
        (SortKey::Cpu, "CPU%", cpu_w, true),
    ];
    let mut cx = x;
    hud::set_bg_row(buf, inner.x, y, inner.width, th.raised);
    for (key, label, cw, right) in cols {
        let (text, style) = header(key, label);
        let text =
            if right { util::pad_left(&text, cw as usize - 1) + " " } else { util::pad_right(&text, cw as usize) };
        hud::put(buf, cx, y, &text, style, cw);
        hits.push((Rect::new(cx, y, cw, 1), Hit::SortCol(key)));
        cx += cw;
    }
    cx += 1 + bar_w;
    let (text, style) = header(SortKey::Mem, "MEM");
    hud::put(buf, cx, y, &util::pad_left(&text, mem_w as usize), style, mem_w);
    hits.push((Rect::new(cx, y, mem_w, 1), Hit::SortCol(SortKey::Mem)));
    y += 1;

    let rows = inner.bottom().saturating_sub(y + 1) as usize;
    if procs.is_empty() && rows > 0 {
        let msg = if app.sensors.last.is_none() { "sampling processes…" } else { "no process matches the filter" };
        hud::put(buf, x, y, msg, th.dim(), w);
    }
    let sel = app.system.selected_pid.and_then(|pid| procs.iter().position(|p| p.pid == pid));
    let offset = match sel {
        Some(s) if s >= rows => s + 1 - rows,
        _ => 0,
    };
    for (i, p) in procs.iter().enumerate().skip(offset).take(rows) {
        let ry = y + (i - offset) as u16;
        let selected = Some(i) == sel;
        let bgc = if selected {
            th.sel_bg
        } else if i % 2 == 1 {
            th.raised
        } else {
            th.bg
        };
        if bgc != th.bg {
            hud::set_bg_row(buf, inner.x, ry, inner.width, bgc);
        }
        if selected {
            hud::put(buf, inner.x, ry, "▌", Style::default().fg(th.accent).bg(th.sel_bg), 1);
        }
        let cpu = p.cpu as f64;
        let mut cx = x;
        cx = hud::put(buf, cx, ry, &util::pad_left(&p.pid.to_string(), pid_w as usize - 1), th.dim().bg(bgc), pid_w);
        cx = hud::put(buf, cx, ry, " ", th.dim().bg(bgc), 1);
        let name_style = if selected { th.accent_bold().bg(bgc) } else { th.text().bg(bgc) };
        cx = hud::put(buf, cx, ry, &util::pad_right(&p.name, name_w as usize), name_style, name_w);
        cx = hud::put(
            buf,
            cx,
            ry,
            &util::pad_left(&format!("{cpu:.1}"), cpu_w as usize),
            Style::default().fg(th.level(cpu * 2.0)).bg(bgc),
            cpu_w,
        );
        cx += 1;
        if bar_w > 0 {
            let fill = (cpu / top.max(5.0) * 100.0).clamp(0.0, 100.0);
            hud::bar(buf, cx, ry, bar_w, fill, th.level(cpu * 2.0), th);
            cx += bar_w;
        }
        hud::put(buf, cx, ry, &util::pad_left(&util::fmt_bytes(p.mem), mem_w as usize), th.text().bg(bgc), mem_w);
        hits.push((Rect::new(inner.x, ry, inner.width, 1), Hit::Proc(p.pid)));
    }
    // The panel's actions: buttons on the reserved bottom row. One that does not fit is left out, never cut.
    let by = inner.bottom() - 1;
    let mut cx = x;
    let actions = [("/", "Filter", Hit::SystemFilter, true), ("K", "Terminate", Hit::SystemTerminate, sel.is_some())];
    for (key, label, hit, enabled) in actions {
        let need = (util::width(key) + util::width(label) + 4) as u16;
        if cx + need > x + w {
            break;
        }
        let start = cx;
        cx = hud::button(buf, cx, by, key, label, th, enabled);
        hits.push((Rect::new(start, by, cx - start, 1), hit));
        cx += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::core_columns;

    #[test]
    fn core_columns_fill_the_last_row_when_an_even_split_is_close() {
        assert_eq!(core_columns(16, 5), 4);
        assert_eq!(core_columns(12, 5), 4);
        assert_eq!(core_columns(6, 5), 3);
        assert_eq!(core_columns(32, 8), 8);
    }

    #[test]
    fn core_columns_keep_the_maximum_when_no_even_split_is_close() {
        // 7 has no divisor between 2 and 5; 1 is under half of 5, so the last row stays short.
        assert_eq!(core_columns(7, 5), 5);
        assert_eq!(core_columns(17, 8), 8);
    }

    #[test]
    fn core_columns_put_fewer_cores_than_columns_on_one_row() {
        assert_eq!(core_columns(1, 5), 1);
        assert_eq!(core_columns(2, 5), 2);
        assert_eq!(core_columns(8, 8), 8);
    }

    #[test]
    fn core_columns_stay_in_range() {
        assert_eq!(core_columns(0, 0), 1);
        for cores in 1..=64 {
            for max in 1..=8 {
                let c = core_columns(cores, max);
                assert!((1..=max).contains(&c), "cores {cores}, max {max}: {c}");
            }
        }
    }
}
