//! Tests for the character sets (DEC line drawing) and the cursor and editing sequences of `xterm-256color` that
//! NOBLE added to the emulator: saved cursor (`CSI s` / `CSI u`), back tab, autowrap off, insert mode, `ESC D` / `ESC E`.

use crate::term::pane::Callbacks;
use crate::vt100::Parser;
use core::num::NonZeroU16;

fn nz(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n).unwrap()
}

/// The screen text of a `rows` by `cols` screen after `bytes`.
fn shown(rows: u16, cols: u16, bytes: &str) -> String {
    let mut parser = Parser::new(nz(rows), nz(cols), 100);
    parser.process(bytes.as_bytes());
    parser.screen().contents()
}

#[test]
fn dec_line_drawing_draws_lines() {
    assert_eq!(shown(3, 20, "\x1b(0lqqk\x1b(B|ok"), "┌──┐|ok");
    // G1 designated and shifted in (SO), shifted out again (SI).
    assert_eq!(shown(3, 20, "\x1b)0\x0eqq\x0fqq"), "──qq");
    // The whole set, and characters below it stay as they are.
    assert_eq!(shown(3, 40, "\x1b(0`ajklmnqtuvwx{|}~ AZ"), "◆▒┘┐┌└┼─├┤┴┬│π≠£· AZ");
    // A repeated line character (REP) stays a line.
    assert_eq!(shown(3, 20, "\x1b(0q\x1b[3b"), "────");
}

#[test]
fn line_drawing_ends_with_a_reset_and_follows_the_saved_cursor() {
    assert_eq!(shown(3, 20, "\x1b(0\x1bcq"), "q");
    // DECSC keeps the set with the cursor; DECRC brings it back.
    assert_eq!(shown(3, 20, "\x1b(0\x1b7\x1b(Bq\x1b8q"), "─");
    assert_eq!(shown(3, 20, "\x1b7\x1b(0\x1b8q"), "q");
}

/// A program that crashed with line drawing, autowrap off or insert mode on leaves the shell as it was.
#[test]
fn a_shell_prompt_ends_what_a_program_left_on() {
    let mut parser = Parser::new_with_callbacks(nz(3), nz(20), 0, Callbacks::default());
    parser.process(b"\x1b(0\x1b[?7l\x1b[4h\x1b]133;A\x07qq");
    let screen = parser.screen();
    assert_eq!(screen.contents(), "qq");
    assert!(screen.autowrap() && !screen.insert_mode());
}

#[test]
fn saved_cursor_back_tab_insert_and_index() {
    assert_eq!(shown(3, 20, "one\x1b[s two\x1b[uX"), "oneXtwo");
    assert_eq!(shown(3, 40, "abcdefghijklmnopqrst\x1b[2ZX"), "abcdefghXjklmnopqrst");
    assert_eq!(shown(3, 40, "\x1b[ZX"), "X", "no tab stop before the first column");
    assert_eq!(shown(3, 20, "abc\r\x1b[4hX"), "Xabc");
    assert_eq!(shown(3, 20, "abc\r\x1b[4hX\x1b[4lY"), "XYbc");
    assert_eq!(shown(4, 20, "a\x1bEb\x1bDc"), "a\nb\n c");
    // The kitty forms of `u` are no cursor restore.
    assert_eq!(shown(3, 20, "ab\x1b[scd\x1b[>1u\x1b[?u\x1b[<uX"), "abcdX");
}

/// A title with `;` in it arrives in parts; an empty title still clears the old one.
#[test]
fn a_title_keeps_its_semicolons() {
    let mut parser = Parser::new_with_callbacks(nz(3), nz(20), 0, Callbacks::default());
    parser.process(b"\x1b]0;a.rs; b.rs - editor\x07");
    assert_eq!(parser.callbacks().title, "a.rs; b.rs - editor");
    parser.process(b"\x1b]2;x;y\x1b\\");
    assert_eq!(parser.callbacks().title, "x;y");
    parser.process(b"\x1b]0;\x07");
    assert_eq!(parser.callbacks().title, "");
}

#[test]
fn autowrap_off_overwrites_the_last_column() {
    let mut parser = Parser::new(nz(3), nz(10), 100);
    parser.process(b"\x1b[?7labcdefghijklmnop");
    assert_eq!(parser.screen().contents(), "abcdefghip");
    assert!(!parser.screen().row_wrapped(0));
    // On again: text wraps, from the last column that was written too (as in xterm).
    parser.process(b"\x1b[?7hqr");
    assert_eq!(parser.screen().contents(), "abcdefghipqr");
    assert!(parser.screen().row_wrapped(0));
}

/// With autowrap off a wide character takes the last two cells, also one that widens in the last column, and a
/// resize keeps every wide character whole.
#[test]
fn autowrap_off_keeps_wide_characters_whole_at_the_edge() {
    let mut parser = Parser::new(nz(3), nz(10), 100);
    parser.process("\x1b[?7labcdefghi日本".as_bytes());
    assert_eq!(parser.screen().contents(), "abcdefgh本");
    parser.process(b"x");
    assert_eq!(parser.screen().contents(), "abcdefgh x", "the wide character under it goes whole");
    parser.process("\r\nabcdefghi\u{2764}\u{fe0f}".as_bytes());
    let screen = parser.screen();
    assert_eq!(screen.cursor_position().0, 1, "no wrap");
    assert!(screen.cell(1, 8).unwrap().is_wide() && screen.cell(1, 9).unwrap().is_wide_continuation());
    for cols in [6, 3, 10] {
        parser.screen_mut().set_size(nz(3), nz(cols));
        parser.process("\r日本語日本語".as_bytes());
        let screen = parser.screen();
        for row in 0..3 {
            for col in 0..cols {
                let wide = screen.cell(row, col).unwrap().is_wide();
                assert_eq!(wide, screen.cell(row, col + 1).is_some_and(|c| c.is_wide_continuation()), "{cols}");
            }
        }
    }
}

#[test]
fn insert_mode_keeps_wide_characters_whole() {
    assert_eq!(shown(3, 20, "日本\r\x1b[4hx"), "x日本");
    assert_eq!(shown(3, 20, "ab\r\x1b[4h語"), "語ab");
    let mut parser = Parser::new(nz(3), nz(10), 100);
    parser.process(b"abcdefghij\r\x1b[4hX");
    assert_eq!(parser.screen().contents(), "Xabcdefghi");
    assert!(!parser.screen().row_wrapped(0));
}
