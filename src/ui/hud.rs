//! HUD drawing primitives. All of them are bounds-safe against the buffer:
//! nothing overflows or panics in small windows.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use crate::theme::Theme;
use crate::util;

/// Fills an area with the background color.
pub fn clear(buf: &mut Buffer, area: Rect, th: &Theme) {
    fill(buf, area, Style::default().bg(th.bg).fg(th.fg));
}

pub fn fill(buf: &mut Buffer, area: Rect, style: Style) {
    let area = area.intersection(buf.area);
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(c) = buf.cell_mut((x, y)) {
                c.reset();
                c.set_style(style);
            }
        }
    }
}

/// Writes text, at most `max` columns; returns the x where it ends.
pub fn put(buf: &mut Buffer, x: u16, y: u16, s: &str, style: Style, max: u16) -> u16 {
    let area = buf.area;
    if y < area.top() || y >= area.bottom() || x >= area.right() || x < area.left() || max == 0 {
        return x;
    }
    let limit = max.min(area.right() - x);
    let (nx, _) = buf.set_stringn(x, y, s, limit as usize, style);
    nx
}

/// Writes the parts one after another.
pub fn put_spans(buf: &mut Buffer, x: u16, y: u16, spans: &[(&str, Style)], max: u16) -> u16 {
    let end = x.saturating_add(max);
    let mut cx = x;
    for (s, st) in spans {
        if cx >= end {
            break;
        }
        cx = put(buf, cx, y, s, *st, end - cx);
    }
    cx
}

/// Right-aligns text to end at column `right` (exclusive); returns the x it starts at.
pub fn put_right(buf: &mut Buffer, right: u16, y: u16, s: &str, style: Style) -> u16 {
    let w = util::width(s) as u16;
    let x = right.saturating_sub(w);
    put(buf, x, y, s, style, w);
    x
}

/// Writes text in the middle of the area.
pub fn put_center(buf: &mut Buffer, area: Rect, y: u16, s: &str, style: Style) {
    let w = (util::width(s) as u16).min(area.width);
    let x = area.x + (area.width - w) / 2;
    put(buf, x, y, s, style, area.width);
}

/// Moves a list's first visible row (`offset`) only when the span `first..=last` leaves the visible
/// window of `rows` rows (out of `total`), and clamps the result to the list's end.
pub fn scroll_range(offset: usize, first: usize, last: usize, rows: usize, total: usize) -> usize {
    if rows == 0 || total == 0 {
        return 0;
    }
    let mut off = offset;
    if first < off {
        off = first;
    } else if last >= off + rows {
        off = last + 1 - rows;
    }
    off.min(total.saturating_sub(rows))
}

/// Moves a list's first visible row (`offset`) only when `selected` leaves the visible window of
/// `rows` rows (out of `total`).
pub fn scroll_into_view(offset: usize, selected: usize, rows: usize, total: usize) -> usize {
    if total == 0 {
        return 0;
    }
    let sel = selected.min(total - 1);
    scroll_range(offset, sel, sel, rows, total)
}

/// The top row of an overlay box `h` rows tall: a third of the free rows down from the top of `area`. With two
/// or more free rows, at least one stays above the box, so the top bar (the first row) is never covered.
pub fn box_top(area: Rect, h: u16) -> u16 {
    let free = area.height.saturating_sub(h);
    let down = if free >= 2 { (free / 3).max(1) } else { free / 3 };
    area.y + down
}

/// Blank columns between two key hints of a footer (`key_hints`).
const HINT_GAP: usize = 2;

/// The key hints of a footer row: each pair is its key in the accent color and what it does in dim text
/// (`⏎ run`), one blank between them and two blanks between pairs. A pair is drawn whole or not at all. When
/// not all of them fit in `w` columns, the pairs at the end go first, except the last pair (the way out,
/// "esc close"): it is kept whenever it fits alone. Returns the x after the last drawn cell (`x` when none fits).
pub fn key_hints(buf: &mut Buffer, x: u16, y: u16, w: u16, pairs: &[(&str, &str)], th: &Theme) -> u16 {
    let widths: Vec<usize> = pairs.iter().map(|(key, what)| util::width(key) + 1 + util::width(what)).collect();
    // The columns of the pairs `widths[..k]` with a gap between each two.
    let span = |k: usize| widths[..k].iter().sum::<usize>() + HINT_GAP * k.saturating_sub(1);
    let budget = usize::from(w);
    let n = pairs.len();
    let shown: Vec<usize> = if n == 0 || span(n) <= budget {
        (0..n).collect()
    } else if widths[n - 1] <= budget {
        // The last pair stays; as many of the pairs before it as fit beside it.
        let last = n - 1;
        let head = (0..last).rev().find(|&k| k == 0 || span(k) + HINT_GAP + widths[last] <= budget).unwrap_or(0);
        (0..head).chain(std::iter::once(last)).collect()
    } else {
        // Even the last pair does not fit alone: the pairs before it, as many as fit.
        let head = (1..n).rev().find(|&k| span(k) <= budget).unwrap_or(0);
        (0..head).collect()
    };
    let dim = Style::default().fg(th.dim_color_on(th.raised));
    let end = x.saturating_add(w);
    let mut cx = x;
    for (at, &i) in shown.iter().enumerate() {
        if at > 0 {
            cx = put(buf, cx, y, &" ".repeat(HINT_GAP), dim, end.saturating_sub(cx));
        }
        let (key, what) = pairs[i];
        cx = put_spans(buf, cx, y, &[(key, th.accent2()), (" ", dim), (what, dim)], end.saturating_sub(cx));
    }
    cx
}

/// The "enlarge window" note for an area too small to draw in. Its row is cleared first, so the text
/// never lands on what was drawn there before (the dimmed screen under an overlay, for one).
pub fn too_small(buf: &mut Buffer, area: Rect, th: &Theme) {
    let y = area.y + area.height / 2;
    fill(buf, Rect::new(area.x, y, area.width, 1), Style::default().bg(th.bg).fg(th.fg));
    put_center(buf, area, y, "enlarge window", th.dim());
}

/// Repeat a single-cell drawing glyph without segmenting text for every column.
pub fn hline(buf: &mut Buffer, x: u16, y: u16, w: u16, ch: &str, style: Style) {
    for col in x..x.saturating_add(w).min(buf.area.right()) {
        if let Some(cell) = buf.cell_mut((col, y)) {
            cell.set_symbol(ch).set_style(style);
        }
    }
}

pub fn set_bg_row(buf: &mut Buffer, x: u16, y: u16, w: u16, color: Color) {
    for i in 0..w {
        if let Some(c) = buf.cell_mut((x + i, y)) {
            c.set_bg(color);
        }
    }
}

/// A frame's rectangle and which of its sides are left open (no vertical line: the content
/// reaches the edge, the top and bottom lines run through). Terminal panes leave the window's
/// outer sides open. `open_bottom` drops the bottom line instead, for a frame on the screen's last
/// row in focus mode: its content reaches that row, and its side lines run on down to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    pub rect: Rect,
    pub open_left: bool,
    pub open_right: bool,
    pub open_bottom: bool,
}

impl Outline {
    pub fn closed(rect: Rect) -> Self {
        Outline { rect, open_left: false, open_right: false, open_bottom: false }
    }

    /// The area inside the lines.
    pub fn inner(&self) -> Rect {
        let (l, r) = (u16::from(!self.open_left), u16::from(!self.open_right));
        let bottom = u16::from(!self.open_bottom);
        let a = self.rect;
        Rect::new(a.x + l, a.y + 1, a.width.saturating_sub(l + r), a.height.saturating_sub(1 + bottom))
    }

    /// The cells the lines are drawn on.
    fn border(&self) -> Vec<(u16, u16)> {
        let a = self.rect;
        if a.width == 0 || a.height == 0 {
            return Vec::new();
        }
        let (l, r, t, b) = (a.left(), a.right() - 1, a.top(), a.bottom() - 1);
        let mut out: Vec<(u16, u16)> = (l..=r).map(|x| (x, t)).collect();
        if !self.open_bottom {
            out.extend((l..=r).map(|x| (x, b)));
        }
        for (x, open) in [(l, self.open_left), (r, self.open_right)] {
            if !open {
                out.extend((t..=b).map(|y| (x, y)));
            }
        }
        out
    }
}

/// Rounded-corner HUD panel. Title on the left, label on the right. Returns the inner area.
pub fn frame(buf: &mut Buffer, area: Rect, title: &str, tag: &str, focused: bool, th: &Theme) -> Rect {
    frame_outline(buf, Outline::closed(area), title, tag, focused, th)
}

/// `frame` with sides that may be open (see `Outline`).
pub fn frame_outline(buf: &mut Buffer, o: Outline, title: &str, tag: &str, focused: bool, th: &Theme) -> Rect {
    let area = o.rect;
    if area.width < 4 || area.height < 2 {
        return Rect::new(area.x, area.y, 0, 0);
    }
    let line = if focused { Style::default().fg(th.accent_dim) } else { th.line() };
    let (l, r, t, b) = (area.left(), area.right() - 1, area.top(), area.bottom() - 1);
    hline(buf, l, t, area.width, "─", line);
    if !o.open_bottom {
        hline(buf, l, b, area.width, "─", line);
    }
    for (x, open, top, bottom) in [(l, o.open_left, "╭", "╰"), (r, o.open_right, "╮", "╯")] {
        if open {
            continue;
        }
        // With the bottom open the side runs on to the last row; otherwise it ends in the bottom corner.
        let end = if o.open_bottom { b } else { b - 1 };
        for y in t + 1..=end {
            put(buf, x, y, "│", line, 1);
        }
        put(buf, x, t, top, line, 1);
        if !o.open_bottom {
            put(buf, x, b, bottom, line, 1);
        }
    }
    let max_title = area.width.saturating_sub(6);
    if !title.is_empty() && max_title > 2 {
        let title_style = if focused { th.chip() } else { th.accent2().bg(th.raised).add_modifier(Modifier::BOLD) };
        let x = put(buf, l + 1, t, " ", title_style, 1);
        let x = put(buf, x, t, &util::truncate(title, max_title as usize), title_style, max_title);
        put(buf, x, t, " ", title_style, 1);
        let used = x - l;
        if !tag.is_empty() && area.width > used + 6 {
            let room = (area.width - used - 5) as usize;
            let tag = format!(" {} ", util::truncate(tag, room));
            put_right(buf, r - 1, t, &tag, th.dim());
        }
    }
    o.inner()
}

/// Light frame line pieces: only these are replaced or recolored, never title text or buttons.
fn is_frame_line(sym: &str) -> bool {
    matches!(sym, "─" | "│" | "╭" | "╮" | "╰" | "╯" | "├" | "┤" | "┬" | "┴" | "┼")
}

/// Frames that share border lines (split panes): every line cell gets the piece that joins
/// all the lines meeting there (`├ ┤ ┬ ┴ ┼`). Keeps each cell's color.
pub fn join_frames(buf: &mut Buffer, frames: &[Outline]) {
    let frames: Vec<Outline> = frames.iter().filter(|o| o.rect.width >= 2 && o.rect.height >= 2).copied().collect();
    for f in &frames {
        for (x, y) in f.border() {
            let Some(cell) = buf.cell_mut((x, y)) else { continue };
            if !is_frame_line(cell.symbol()) {
                continue;
            }
            // Directions the lines leave this cell in: up, down, left, right.
            let (mut up, mut down, mut left, mut right) = (false, false, false, false);
            for o in &frames {
                let a = o.rect;
                let (ol, or, ot, ob) = (a.left(), a.right() - 1, a.top(), a.bottom() - 1);
                // An open bottom has no bottom line, and its side lines run on down to the edge.
                if (y == ot || (y == ob && !o.open_bottom)) && (ol..=or).contains(&x) {
                    // Past an open side the line runs on to the edge.
                    left |= x > ol || o.open_left;
                    right |= x < or || o.open_right;
                }
                if ((x == ol && !o.open_left) || (x == or && !o.open_right)) && (ot..=ob).contains(&y) {
                    up |= y > ot;
                    down |= y < ob || o.open_bottom;
                }
            }
            let sym = match (up, down, left, right) {
                (true, true, true, true) => "┼",
                (true, true, true, false) => "┤",
                (true, true, false, true) => "├",
                (false, true, true, true) => "┬",
                (true, false, true, true) => "┴",
                (false, true, false, true) => "╭",
                (false, true, true, false) => "╮",
                (true, false, false, true) => "╰",
                (true, false, true, false) => "╯",
                (true, true, false, false) => "│",
                _ => "─",
            };
            cell.set_symbol(sym);
        }
    }
}

/// Recolors a frame's line cells (e.g. the focused pane among frames that share borders).
/// A one-cell-wide or -high rect is a single line (a divider).
pub fn tint_frame(buf: &mut Buffer, o: Outline, color: Color) {
    for (x, y) in o.border() {
        if let Some(cell) = buf.cell_mut((x, y))
            && is_frame_line(cell.symbol())
        {
            cell.set_fg(color);
        }
    }
}

/// Fades an area toward `toward` (usually the background): `amount` 0 leaves it, 1 covers it.
pub fn fade_rect(buf: &mut Buffer, area: Rect, toward: Color, amount: f64) {
    if amount <= 0.0 {
        return;
    }
    let area = area.intersection(buf.area);
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(c) = buf.cell_mut((x, y)) {
                let (fg, bg) = (c.fg, c.bg);
                c.set_fg(Theme::mix(fg, toward, amount));
                if bg != Color::Reset {
                    c.set_bg(Theme::mix(bg, toward, amount));
                }
            }
        }
    }
}

/// Weight as well as color distinguishes the fill from the remaining track.
pub fn bar(buf: &mut Buffer, x: u16, y: u16, w: u16, pct: f64, color: Color, th: &Theme) {
    if w == 0 {
        return;
    }
    let exact = (pct.clamp(0.0, 100.0) / 100.0) * w as f64;
    let full = exact.floor() as u16;
    let fill = Style::default().fg(color);
    hline(buf, x, y, full, "━", fill);
    hline(buf, x.saturating_add(full), y, w - full, "─", th.line());
    if exact - full as f64 >= 0.5 {
        put(buf, x.saturating_add(full), y, "╸", fill, 1);
    }
}

const SPARK: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// Sparkline from 0..1 values.
pub fn spark_char(v: f64) -> char {
    let i = (v.clamp(0.0, 1.0) * 7.0).round() as usize;
    SPARK[i.min(7)]
}

/// Braille area chart: 2 samples × 4 levels per cell. `values` are 0..1, newest last.
/// The chart is right-aligned; old samples flow away to the left.
pub fn braille_area(buf: &mut Buffer, area: Rect, values: &[f64], low: Color, high: Color) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let levels = area.height as f64 * 4.0;
    let n = values.len();
    let cols = area.width as usize * 2;
    const LEFT: [u32; 4] = [0x40, 0x04, 0x02, 0x01];
    const RIGHT: [u32; 4] = [0x80, 0x20, 0x10, 0x08];
    for cy in 0..area.height as usize {
        let t = if area.height > 1 { 1.0 - cy as f64 / (area.height as f64 - 1.0) } else { 1.0 };
        let color = Theme::mix(low, high, t);
        for cx in 0..area.width as usize {
            let base = (area.height as usize - 1 - cy) * 4;
            let mut bits = 0u32;
            for (side, table) in [(0usize, &LEFT), (1, &RIGHT)] {
                let col = cx * 2 + side;
                // Right-aligned: the newest sample in the last column.
                let idx = (n as isize) - (cols as isize - col as isize);
                if idx < 0 {
                    continue;
                }
                let v = values[idx as usize].clamp(0.0, 1.0);
                let mut dots = (v * levels).round() as usize;
                if v > 0.0 && dots == 0 {
                    dots = 1;
                }
                let count = dots.saturating_sub(base).min(4);
                for bit in table.iter().take(count) {
                    bits |= bit;
                }
            }
            let x = area.x + cx as u16;
            let y = area.y + cy as u16;
            if bits != 0
                && let Some(cell) = buf.cell_mut((x, y))
            {
                let ch = char::from_u32(0x2800 + bits).unwrap_or(' ');
                cell.set_char(ch).set_fg(color);
            }
        }
    }
}

/// 3-row box drawing digits (for the big clock).
fn glyph(c: char) -> [&'static str; 3] {
    match c {
        '0' => ["┏━┓", "┃ ┃", "┗━┛"],
        '1' => ["╺┓ ", " ┃ ", "╺┻╸"],
        '2' => ["╺━┓", "┏━┛", "┗━╸"],
        '3' => ["╺━┓", " ━┫", "╺━┛"],
        '4' => ["╻ ╻", "┗━┫", "  ╹"],
        '5' => ["┏━╸", "┗━┓", "╺━┛"],
        '6' => ["┏━╸", "┣━┓", "┗━┛"],
        '7' => ["╺━┓", "  ┃", "  ╹"],
        '8' => ["┏━┓", "┣━┫", "┗━┛"],
        '9' => ["┏━┓", "┗━┫", "╺━┛"],
        ':' => ["▄", " ", "▀"],
        _ => ["   ", "   ", "   "],
    }
}

pub fn big_width(s: &str) -> u16 {
    s.chars().map(|c| util::width(glyph(c)[0]) as u16 + 1).sum::<u16>().saturating_sub(1)
}

/// Writes the big text; `colon_style` for the colons (blinking).
pub fn big_text(buf: &mut Buffer, x: u16, y: u16, s: &str, style: Style, colon_style: Style) {
    let mut cx = x;
    for c in s.chars() {
        let g = glyph(c);
        let st = if c == ':' { colon_style } else { style };
        for (row, line) in g.iter().enumerate() {
            put(buf, cx, y + row as u16, line, st, 3);
        }
        cx += util::width(g[0]) as u16 + 1;
    }
}

/// Boot logo (3 rows of block letters).
pub const LOGO: [&str; 3] = ["█▄ █ █▀▀█ █▀▀▄ █    █▀▀▀", "█ ▀█ █  █ █▀▀▄ █    █▀▀ ", "▀  ▀ ▀▀▀▀ ▀▀▀  ▀▀▀▀ ▀▀▀▀"];

/// Spinning indicator square.
pub fn spinner(ms: u128) -> &'static str {
    const FRAMES: [&str; 4] = ["◜", "◝", "◞", "◟"];
    FRAMES[((ms / 120) % 4) as usize]
}

/// Frame time of the working-agent spinner (`agent_spinner`).
pub const AGENT_SPIN_MS: u64 = 130;

/// Braille spinner of a working agent (pane title, tab dot); `ms` is any running clock.
pub fn agent_spinner(ms: u128) -> &'static str {
    const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    FRAMES[((ms / AGENT_SPIN_MS as u128) % FRAMES.len() as u128) as usize]
}

/// Clickable button: " ⏎ Open " — the key in the accent color, background slightly raised.
pub fn button(buf: &mut Buffer, x: u16, y: u16, key: &str, label: &str, th: &Theme, enabled: bool) -> u16 {
    let bg = th.sel_bg;
    let dim = th.dim_on(bg);
    let key_style = if enabled { th.accent2().bg(bg).add_modifier(Modifier::BOLD) } else { dim };
    let label_style = if enabled { th.text().bg(bg) } else { dim };
    if key.is_empty() {
        put_spans(buf, x, y, &[(" ", label_style), (label, label_style), (" ", label_style)], 60)
    } else {
        put_spans(
            buf,
            x,
            y,
            &[(" ", label_style), (key, key_style), (" ", label_style), (label, label_style), (" ", label_style)],
            60,
        )
    }
}

/// Short key badge: " c " on an accent background.
#[allow(clippy::too_many_arguments)]
pub fn key_chip(buf: &mut Buffer, x: u16, y: u16, key: &str, label: &str, th: &Theme, enabled: bool, max: u16) -> u16 {
    let key_style = if enabled {
        Style::default().fg(th.on_accent).bg(th.accent_dim).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(th.dim).bg(th.line)
    };
    let label_style = if enabled { th.text() } else { th.dim() };
    put_spans(buf, x, y, &[(&format!(" {key} "), key_style), (" ", th.text()), (label, label_style)], max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitives_are_bounds_safe() {
        let th = crate::theme::Theme::by_name("amber", false);
        let mut buf = Buffer::empty(Rect::new(0, 0, 10, 4));
        put(&mut buf, 8, 0, "hello", th.text(), 20);
        put(&mut buf, 20, 20, "x", th.text(), 5);
        frame(&mut buf, Rect::new(0, 0, 30, 10), "TITLE", "tag", true, &th);
        bar(&mut buf, 5, 1, 20, 50.0, th.accent, &th);
        braille_area(&mut buf, Rect::new(0, 0, 20, 8), &[0.5; 50], th.accent_dim, th.accent);
        big_text(&mut buf, 0, 2, "12:34", th.text(), th.text());
        assert_eq!(buf.area, Rect::new(0, 0, 10, 4));
    }

    #[test]
    fn braille_fills_from_bottom() {
        let th = crate::theme::Theme::by_name("amber", false);
        let mut buf = Buffer::empty(Rect::new(0, 0, 1, 1));
        braille_area(&mut buf, Rect::new(0, 0, 1, 1), &[1.0, 0.25], th.accent, th.accent);
        // Left column full (4 dots), right column 1 dot.
        assert_eq!(buf[(0, 0)].symbol(), char::from_u32(0x2800 + 0x47 + 0x80).unwrap().to_string());
    }

    #[test]
    fn split_frames_share_joined_lines() {
        let th = crate::theme::Theme::by_name("amber", false);
        let mut buf = Buffer::empty(Rect::new(0, 0, 9, 5));
        // Left pane, and two stacked right panes reaching one cell into their neighbours.
        let frames = [Rect::new(0, 0, 5, 5), Rect::new(4, 0, 5, 3), Rect::new(4, 2, 5, 3)].map(Outline::closed);
        for f in frames {
            frame_outline(&mut buf, f, "", "", false, &th);
        }
        join_frames(&mut buf, &frames);
        let rows: Vec<String> = (0..5).map(|y| (0..9).map(|x| buf[(x, y)].symbol().to_string()).collect()).collect();
        assert_eq!(rows, ["╭───┬───╮", "│   │   │", "│   ├───┤", "│   │   │", "╰───┴───╯"]);
        // Four panes: the middle becomes a cross.
        let mut buf = Buffer::empty(Rect::new(0, 0, 7, 7));
        let frames = [Rect::new(0, 0, 4, 4), Rect::new(3, 0, 4, 4), Rect::new(0, 3, 4, 4), Rect::new(3, 3, 4, 4)]
            .map(Outline::closed);
        for f in frames {
            frame_outline(&mut buf, f, "", "", false, &th);
        }
        join_frames(&mut buf, &frames);
        assert_eq!(buf[(3, 3)].symbol(), "┼");
        // Title text on a shared line is kept.
        put(&mut buf, 3, 0, "x", th.text(), 1);
        join_frames(&mut buf, &frames);
        tint_frame(&mut buf, Outline::closed(Rect::new(3, 0, 4, 4)), th.accent);
        assert_eq!(buf[(3, 0)].symbol(), "x");
        assert_ne!(buf[(3, 0)].fg, th.accent);
        assert_eq!(buf[(3, 3)].fg, th.accent);
    }

    #[test]
    fn open_sides_leave_only_the_lines_between() {
        let th = crate::theme::Theme::by_name("amber", false);
        let mut buf = Buffer::empty(Rect::new(0, 0, 9, 5));
        // Left and right panes with the outer sides open; the right one split in two.
        let frames = [
            Outline { rect: Rect::new(0, 0, 5, 5), open_left: true, open_right: false, open_bottom: false },
            Outline { rect: Rect::new(4, 0, 5, 3), open_left: false, open_right: true, open_bottom: false },
            Outline { rect: Rect::new(4, 2, 5, 3), open_left: false, open_right: true, open_bottom: false },
        ];
        for f in frames {
            frame_outline(&mut buf, f, "", "", false, &th);
        }
        join_frames(&mut buf, &frames);
        let rows: Vec<String> = (0..5).map(|y| (0..9).map(|x| buf[(x, y)].symbol().to_string()).collect()).collect();
        assert_eq!(rows, ["────┬────", "    │    ", "    ├────", "    │    ", "────┴────"]);
        assert_eq!(frames[0].inner(), Rect::new(0, 1, 4, 3));
        assert_eq!(frames[1].inner(), Rect::new(5, 1, 4, 1));
    }

    /// Focus mode: the bottom row is the frames' last row, with no bottom lines. The title row stays, the shared side
    /// line runs down to the edge, and the outer sides (open) add no lines.
    #[test]
    fn open_bottom_frames_run_their_sides_to_the_edge() {
        let th = crate::theme::Theme::by_name("amber", false);
        let mut buf = Buffer::empty(Rect::new(0, 0, 9, 4));
        let frames = [
            Outline { rect: Rect::new(0, 0, 5, 4), open_left: true, open_right: false, open_bottom: true },
            Outline { rect: Rect::new(4, 0, 5, 4), open_left: false, open_right: true, open_bottom: true },
        ];
        for f in frames {
            frame_outline(&mut buf, f, "", "", false, &th);
        }
        join_frames(&mut buf, &frames);
        let rows: Vec<String> = (0..4).map(|y| (0..9).map(|x| buf[(x, y)].symbol().to_string()).collect()).collect();
        assert_eq!(rows, ["────┬────", "    │    ", "    │    ", "    │    "]);
        // The content reaches the last row, and the top line is the only horizontal one.
        assert_eq!(frames[0].inner(), Rect::new(0, 1, 4, 3));
        assert_eq!(frames[1].inner(), Rect::new(5, 1, 4, 3));
    }

    /// The agent spinner cycles through ten single-width braille frames, one per `AGENT_SPIN_MS`.
    #[test]
    fn agent_spinner_frames() {
        let step = AGENT_SPIN_MS as u128;
        let frames: Vec<&str> = (0..10).map(|i| agent_spinner(i * step)).collect();
        assert_eq!(frames.concat(), "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏");
        assert_eq!(agent_spinner(10 * step), "⠋");
        assert_eq!(agent_spinner(step - 1), "⠋");
        for f in frames.iter().chain(["…", "◆", "●", "○"].iter()) {
            assert_eq!(unicode_width::UnicodeWidthStr::width(*f), 1, "{f}");
        }
    }

    #[test]
    fn big_digits_width() {
        assert_eq!(big_width("12:34"), 3 + 1 + 3 + 1 + 1 + 1 + 3 + 1 + 3);
    }

    /// The hints drawn at x = 2 in a 40-column row: the text of the row, and the x after it.
    fn hints_row(w: u16, pairs: &[(&str, &str)]) -> (String, u16) {
        let th = crate::theme::Theme::by_name("amber", false);
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 1));
        let end = key_hints(&mut buf, 2, 0, w, pairs, &th);
        ((0..40).map(|x| buf[(x, 0)].symbol().to_string()).collect(), end)
    }

    /// Key hints draw whole pairs: "a one  b two  esc close" is 23 columns, and the pairs at the end go first
    /// while the last one (the way out) stays.
    #[test]
    fn key_hints_drop_whole_pairs_from_the_end() {
        let pairs = [("a", "one"), ("b", "two"), ("esc", "close")];
        let (row, end) = hints_row(23, &pairs);
        assert_eq!(row, format!("  a one  b two  esc close{}", " ".repeat(15)));
        assert_eq!(end, 25);
        // One pair fewer: the middle one goes, the way out stays.
        let (row, end) = hints_row(16, &pairs);
        assert_eq!(&row[..20], "  a one  esc close  ");
        assert_eq!(end, 18);
        // Too narrow for the first pair beside the last one: the last one alone.
        let (row, end) = hints_row(12, &pairs);
        assert_eq!(&row[..13], "  esc close  ");
        assert_eq!(end, 11);
        // The last pair does not fit alone: the pairs before it, as many as fit.
        let (row, end) = hints_row(8, &pairs);
        assert_eq!(&row[..9], "  a one  ");
        assert_eq!(end, 7);
    }

    /// At every width a pair is drawn whole or not at all, and the returned x is the end of what is drawn.
    #[test]
    fn key_hints_never_cut_a_pair() {
        let pairs = [("a", "one"), ("b", "two"), ("esc", "close")];
        let whole = ["", "a one", "esc close", "a one  esc close", "a one  b two  esc close"];
        for w in 0..30u16 {
            let (row, end) = hints_row(w, &pairs);
            let drawn = row[2..].trim_end().to_string();
            assert!(whole.contains(&drawn.as_str()), "width {w}: {drawn:?} cuts a pair");
            assert_eq!(usize::from(end), 2 + util::width(&drawn), "width {w}: the end is not after the text");
        }
    }

    #[test]
    fn list_scroll_moves_only_when_selection_leaves_the_window() {
        // Inside the visible window 10..20: offset stays 10.
        assert_eq!(scroll_into_view(10, 14, 10, 40), 10);
        assert_eq!(scroll_into_view(10, 10, 10, 40), 10);
        assert_eq!(scroll_into_view(10, 19, 10, 40), 10);
        // Leaves above: snaps top to selection.
        assert_eq!(scroll_into_view(10, 9, 10, 40), 9);
        // Leaves below: snaps bottom to selection.
        assert_eq!(scroll_into_view(10, 20, 10, 40), 11);
        // Range (e.g. row + note below it): moves just enough to show both lines.
        assert_eq!(scroll_range(5, 14, 15, 10, 40), 6);
        assert_eq!(scroll_range(5, 4, 5, 10, 40), 4);
        // Clamps to end and handles empty lists.
        assert_eq!(scroll_into_view(35, 38, 10, 40), 30);
        assert_eq!(scroll_into_view(5, 0, 10, 0), 0);
        assert_eq!(scroll_into_view(5, 3, 0, 10), 0);
    }

    /// The keys take the accent color and their meanings the dim color, as the palette footer always did.
    #[test]
    fn key_hints_use_the_footer_colors() {
        let th = crate::theme::Theme::by_name("amber", false);
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 1));
        key_hints(&mut buf, 0, 0, 40, &[("⏎", "run"), ("esc", "close")], &th);
        assert_eq!(buf[(0, 0)].fg, th.accent2, "the key");
        assert_eq!(buf[(1, 0)].fg, th.dim, "the blank after the key");
        assert_eq!(buf[(2, 0)].fg, th.dim, "the meaning");
        assert_eq!(buf[(5, 0)].fg, th.dim, "the blanks between pairs");
    }

    #[test]
    fn box_top_keeps_the_top_bar_free() {
        let area = Rect::new(0, 0, 110, 30);
        // Two free rows: one above the box and one below.
        assert_eq!(box_top(area, 28), 1);
        // Six free rows: a third of them above.
        assert_eq!(box_top(area, 24), 2);
        // Full height and one free row keep the plain third (nothing to leave free).
        assert_eq!(box_top(area, 30), 0);
        assert_eq!(box_top(area, 29), 0);
        // The area's own top row is the reference, not row 0.
        assert_eq!(box_top(Rect::new(0, 5, 80, 30), 28), 6);
    }
}
