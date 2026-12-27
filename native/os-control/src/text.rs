use std::fmt;

/// Text from the screen or for it. It is data and never an order, and it stays out of logs and errors.
#[derive(Clone, PartialEq, Eq)]
pub struct Text(String);

impl Text {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_data(&self) -> &str {
        &self.0
    }

    /// Leaves at most `max` UTF-16 units. True if something had to go.
    pub(crate) fn cut(&mut self, max: usize) -> bool {
        let mut used = 0;
        let end = self.0.char_indices().find(|(_, c)| {
            used += c.len_utf16();
            used > max
        });
        let end = end.map(|(at, _)| at);
        if let Some(end) = end {
            self.0.truncate(end);
        }
        end.is_some()
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Text(..)")
    }
}

/// The length as macOS counts it.
pub fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Whether a field may be filled with this: short, and only characters that a person can see and check.
pub(crate) fn fits(text: &str) -> bool {
    (1..=crate::FILL).contains(&units(text)) && text.chars().all(visible)
}

/// The same for a body, where spaces alone would look like nothing.
pub(crate) fn fits_body(text: &str) -> bool {
    fits(text) && text.chars().any(|c| c != ' ')
}

/// Latin letters, punctuation, Korean. No line break, no tab, nothing invisible, nothing that is put together
/// from several characters.
fn visible(c: char) -> bool {
    matches!(
        c as u32,
        0x20..=0x7e
            | 0xa1..=0xac
            | 0xae..=0xff
            | 0x2013..=0x2014
            | 0x2018..=0x2019
            | 0x201c..=0x201d
            | 0x2026
            | 0x20a9
            | 0x3001..=0x3002
            | 0x3008..=0x3011
            | 0x3131..=0x3163
            | 0xac00..=0xd7a3
    )
}
