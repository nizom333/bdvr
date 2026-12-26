//! Подсветка JSON: имена ключей, значения и знаки между ними.
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Key,
    Value,
    Mark,
}

/// Куски по порядку, без пробелов. Текст может быть и не JSON: тогда что-то останется знаками.
pub fn tones(text: &str) -> Vec<(Range<usize>, Tone)> {
    let mut all: Vec<(Range<usize>, Tone)> = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((from, c)) = chars.next() {
        let mut to = from + c.len_utf8();
        let tone = match c {
            '"' => {
                let mut escaped = false;
                for (at, c) in chars.by_ref() {
                    to = at + c.len_utf8();
                    if c == '"' && !escaped {
                        break;
                    }
                    escaped = c == '\\' && !escaped;
                }
                // Ключ — строка, за которой идёт двоеточие.
                match text[to..].trim_start().starts_with(':') {
                    true => Tone::Key,
                    false => Tone::Value,
                }
            }
            c if c.is_alphanumeric() || c == '-' => {
                while let Some(&(at, c)) = chars.peek().filter(|(_, c)| c.is_alphanumeric() || "+-.".contains(*c)) {
                    to = at + c.len_utf8();
                    chars.next();
                }
                Tone::Value
            }
            c if c.is_whitespace() => continue,
            _ => Tone::Mark,
        };
        all.push((from..to, tone));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Vec<(&str, Tone)> {
        tones(text).into_iter().map(|(at, tone)| (&text[at], tone)).collect()
    }

    #[test]
    fn keys_values_and_marks_are_told_apart() {
        use Tone::{Key, Mark, Value};
        assert_eq!(
            said("{\"a\" : \"б\\\"\", \"n\": -1.5}"),
            [
                ("{", Mark),
                ("\"a\"", Key),
                (":", Mark),
                ("\"б\\\"\"", Value),
                (",", Mark),
                ("\"n\"", Key),
                (":", Mark),
                ("-1.5", Value),
                ("}", Mark),
            ]
        );
        // Недописанная строка не роняет разбор.
        assert_eq!(said("\"ab"), [("\"ab", Value)]);
    }
}
