use unicode_width::{UnicodeWidthChar as _, UnicodeWidthStr as _};

// chosen to make the size of the cell struct 32 bytes
const CONTENT_BYTES: usize = 22;

const IS_WIDE: u8 = 0b1000_0000;
const IS_WIDE_CONTINUATION: u8 = 0b0100_0000;
// NOBLE: marks the empty last cell of a row that a wide character did not fit into, so it moved to the next row
const LEADING_SPACER: u8 = 0b0010_0000;
const LEN_BITS: u8 = 0b0001_1111;

/// Represents a single terminal cell.
#[derive(Clone, Debug, Eq)]
pub struct Cell {
    contents: [u8; CONTENT_BYTES],
    len: u8,
    attrs: crate::vt100::attrs::Attrs,
}
const _: () = assert!(core::mem::size_of::<Cell>() == 32);

impl PartialEq<Self> for Cell {
    fn eq(&self, other: &Self) -> bool {
        if self.len != other.len {
            return false;
        }
        if self.attrs != other.attrs {
            return false;
        }
        let len = self.len();
        self.contents[..len] == other.contents[..len]
    }
}

impl Cell {
    pub(crate) const DEFAULT: Self = Self::new();

    pub(crate) const fn new() -> Self {
        Self { contents: [0; CONTENT_BYTES], len: 0, attrs: crate::vt100::attrs::Attrs::new() }
    }

    fn len(&self) -> usize {
        usize::from(self.len & LEN_BITS)
    }

    pub(crate) fn set(&mut self, c: char, a: crate::vt100::attrs::Attrs) {
        self.len = 0;
        self.append_char(0, c);
        // if we're setting a single character, we can just look at that one
        // character to determine the cell width
        self.set_wide(c.width().unwrap_or(1) > 1);
        self.attrs = a;
    }

    pub(crate) fn append(&mut self, c: char) {
        let len = self.len();
        if len >= CONTENT_BYTES - 4 {
            return;
        }
        if len == 0 {
            self.contents[0] = b' ';
            self.len += 1;
        }

        // we already checked that we have space for another codepoint
        self.append_char(self.len(), c);
    }

    /// Join a recognized emoji sequence only if it still occupies this wide cell.
    pub(crate) fn try_join_wide_emoji(&mut self, c: char) -> bool {
        if !self.is_wide() || !(self.contents().ends_with('\u{200D}') || ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)) {
            return false;
        }
        let start = self.len();
        let end = start + c.len_utf8();
        if end > CONTENT_BYTES {
            return false;
        }
        c.encode_utf8(&mut self.contents[start..end]);
        let joined = core::str::from_utf8(&self.contents[..end]).unwrap();
        if joined.width() != 2 {
            return false;
        }
        self.len += u8::try_from(c.len_utf8()).unwrap();
        true
    }

    pub(crate) fn set_contents(&mut self, s: &str, a: crate::vt100::attrs::Attrs) {
        let mut chars = s.chars();
        let Some(c) = chars.next() else {
            return;
        };
        self.set(c, a);
        for c in chars {
            self.append(c);
        }
    }

    // Writes bytes representing c at start
    // Requires caller to verify start <= CODEPOINTS_IN_CELL * 4
    fn append_char(&mut self, start: usize, c: char) {
        c.encode_utf8(&mut self.contents[start..]);
        self.len += u8::try_from(c.len_utf8()).unwrap();
        // if we're appending characters, we have to account for emoji
        // presentation being requested, which can turn a base character that
        // is otherwise considered to be narrow into a wide character
        if c == '\u{FE0F}' {
            self.set_wide(self.contents().width() > 1);
        }
    }

    pub(crate) fn clear(&mut self, attrs: crate::vt100::attrs::Attrs) {
        self.len = 0;
        self.attrs = attrs;
    }

    /// Returns the text contents of the cell.
    ///
    /// Can include combining marks and multiple scalars in an emoji sequence.
    // Since contents has been constructed by appending chars encoded as UTF-8 it will be valid UTF-8
    #[allow(clippy::missing_panics_doc)]
    #[must_use]
    pub fn contents(&self) -> &str {
        core::str::from_utf8(&self.contents[..self.len()]).unwrap()
    }

    /// Returns whether the cell contains any text data.
    #[must_use]
    pub fn has_contents(&self) -> bool {
        self.len() > 0
    }

    /// Returns whether the text data in the cell represents a wide character.
    #[must_use]
    pub fn is_wide(&self) -> bool {
        self.len & IS_WIDE != 0
    }

    /// Returns whether the cell contains the second half of a wide character
    /// (in other words, whether the previous cell in the row contains a wide
    /// character)
    #[must_use]
    pub fn is_wide_continuation(&self) -> bool {
        self.len & IS_WIDE_CONTINUATION != 0
    }

    /// Returns whether the cell is the blank placeholder at the end of a row
    /// that was left empty because a wide character did not fit and wrapped to
    /// the next row. It has no text and is never part of the contents.
    #[must_use]
    pub fn is_leading_spacer(&self) -> bool {
        self.len & LEADING_SPACER != 0
    }

    pub(crate) fn set_leading_spacer(&mut self, spacer: bool) {
        if spacer {
            self.len |= LEADING_SPACER;
        } else {
            self.len &= !LEADING_SPACER;
        }
    }

    fn set_wide(&mut self, wide: bool) {
        if wide {
            self.len |= IS_WIDE;
        } else {
            self.len &= !IS_WIDE;
        }
    }

    pub(crate) fn set_wide_continuation(&mut self, wide: bool) {
        if wide {
            self.len |= IS_WIDE_CONTINUATION;
        } else {
            self.len &= !IS_WIDE_CONTINUATION;
        }
    }

    pub(crate) fn attrs(&self) -> &crate::vt100::attrs::Attrs {
        &self.attrs
    }

    /// Returns the foreground color of the cell.
    #[must_use]
    pub fn fgcolor(&self) -> crate::vt100::Color {
        self.attrs.fgcolor
    }

    /// Returns the background color of the cell.
    #[must_use]
    pub fn bgcolor(&self) -> crate::vt100::Color {
        self.attrs.bgcolor
    }

    /// Returns whether the cell should be rendered with the bold text
    /// attribute.
    #[must_use]
    pub fn bold(&self) -> bool {
        self.attrs.bold()
    }

    /// Returns whether the cell should be rendered with the dim text
    /// attribute.
    #[must_use]
    pub fn dim(&self) -> bool {
        self.attrs.dim()
    }

    /// Returns whether the cell should be rendered with the italic text
    /// attribute.
    #[must_use]
    pub fn italic(&self) -> bool {
        self.attrs.italic()
    }

    /// Returns whether the cell should be rendered with the underlined text
    /// attribute.
    #[must_use]
    pub fn underline(&self) -> bool {
        self.attrs.underline()
    }

    /// Returns whether the cell should be rendered with the inverse text
    /// attribute.
    #[must_use]
    pub fn inverse(&self) -> bool {
        self.attrs.inverse()
    }

    /// Returns whether the cell should be rendered with the strikethrough
    /// text attribute.
    #[must_use]
    pub fn strikethrough(&self) -> bool {
        self.attrs.strikethrough()
    }

    /// Returns whether the cell should be rendered concealed (hidden text,
    /// still selectable and copied).
    #[must_use]
    pub fn conceal(&self) -> bool {
        self.attrs.conceal()
    }

    /// Returns whether the cell should be rendered with the blink text
    /// attribute (SGR 5 and 6).
    #[must_use]
    pub fn blink(&self) -> bool {
        self.attrs.blink()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_stays_32_bytes_with_the_spacer_flag() {
        assert_eq!(core::mem::size_of::<Cell>(), 32);
        // the flag must not overlap the length bits (the longest content is 22 bytes)
        assert_eq!(LEADING_SPACER & LEN_BITS, 0);
        assert_eq!(LEADING_SPACER & (IS_WIDE | IS_WIDE_CONTINUATION), 0);
    }

    #[test]
    fn spacer_has_no_text_and_is_cleared_by_writes() {
        let mut cell = Cell::new();
        cell.set_leading_spacer(true);
        assert!(cell.is_leading_spacer());
        assert!(!cell.has_contents());
        assert_eq!(cell.contents(), "");
        let mut writes = cell.clone();
        writes.set('x', crate::vt100::attrs::Attrs::default());
        assert!(!writes.is_leading_spacer());
        cell.clear(crate::vt100::attrs::Attrs::default());
        assert!(!cell.is_leading_spacer());
    }

    #[test]
    fn spacer_is_part_of_equality() {
        let mut cell = Cell::new();
        cell.set_leading_spacer(true);
        assert_ne!(cell, Cell::new());
    }
}
