//! Text that comes from somebody else, made safe to show: no control
//! characters, none of the invisible ones that reorder it, and not too long.
//! It is always shown as plain text, never as markup.

/// One line of at most `max` characters.
pub fn line(text: &str, max: usize) -> String {
    clean(text, max, false)
}

/// Text that keeps its line breaks, at most `max` characters.
pub fn lines(text: &str, max: usize) -> String {
    clean(text, max, true)
}

fn clean(text: &str, max: usize, breaks: bool) -> String {
    let kept: String = text
        .trim()
        .chars()
        .filter(|c| (breaks && *c == '\n') || !c.is_control())
        .filter(|c| {
            !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}')
        })
        .take(max)
        .collect();
    kept.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invisible_characters_go() {
        assert_eq!(line(" Dom\n\u{202e}<b>x</b>\u{7} ", 60), "Dom<b>x</b>");
        assert_eq!(lines("a\r\nb\u{0}\u{2066}c\n", 60), "a\nbc");
        assert_eq!(line(&"ą".repeat(500), 60).chars().count(), 60);
    }
}
