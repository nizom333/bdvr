//! Цена токенов по прайсу API, 20.12.2026: <https://platform.claude.com/docs/en/about-claude/pricing>.
//!
//! Подписка считает иначе и формулу не раскрывает, но доллары позволяют сравнить сессии
//! разных моделей одной цифрой.

use crate::journal::Spend;

/// Часть имени модели, цена миллиона токенов входа и доля от неё за чтение кеша. От частного
/// к общему: новая версия считается по последней известной в своём семействе.
const PRICES: [(&str, f64, f64); 12] = [
    ("fable-5-1", 10.0, 0.025),
    ("fable-5-2", 8.0, 0.025),
    ("fable-5", 10.0, 0.1),
    ("fable", 8.0, 0.025),
    ("opus-5-5", 4.0, 0.05),
    ("opus-5", 5.0, 0.1),
    ("opus-4", 5.0, 0.1),
    ("opus", 4.0, 0.05),
    ("sonnet-4", 3.0, 0.1),
    ("sonnet-5-5", 2.0, 0.05),
    ("sonnet-5", 2.0, 0.1),
    ("haiku-4", 1.0, 0.1),
];

/// Запрос длиннее этого у Haiku 5.5 впятеро дороже.
const LONG: u64 = 100_000;

/// Цена одного запроса в миллионных долях доллара.
pub fn micros(model: &str, s: &Spend) -> u64 {
    let known = PRICES.iter().find(|(name, ..)| model.contains(name)).map(|&(_, input, read)| (input, read));
    let (input, read) = known.unwrap_or_else(|| match model.contains("haiku") {
        true if s.input + s.written + s.read > LONG => (0.5, 0.1),
        true => (0.1, 0.1),
        false => (2.0, 0.05),
    });
    let n = |tokens: u64| tokens as f64;
    let short = n(s.written.saturating_sub(s.hour));
    (input * (n(s.input) + n(s.output) * 5.0 + short * 1.25 + n(s.hour) * 2.0 + n(s.read) * read)).round() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    const MILLION: u64 = 1_000_000;

    #[test]
    fn follows_the_price_list() {
        let read = Spend { read: MILLION, ..Spend::default() };
        for (model, cents) in [
            ("claude-opus-5-5", 20),
            ("claude-opus-5", 50),
            ("claude-opus-4-8", 50),
            ("claude-sonnet-5-5", 10),
            ("claude-sonnet-4-6", 30),
            ("claude-fable-5-2", 20),
            ("claude-haiku-5-5", 5),
            ("claude-haiku-4-5-20251001", 10),
            ("claude-opus-9", 20),
        ] {
            assert_eq!(micros(model, &read), cents * 10_000, "{model}");
        }
        let all = Spend { input: MILLION, output: MILLION, written: 2 * MILLION, hour: MILLION, ..Spend::default() };
        assert_eq!(micros("claude-opus-5-5", &all), (4 + 20 + 5 + 8) * MILLION);
        assert_eq!(micros("claude-haiku-5-5", &Spend { output: MILLION, ..Spend::default() }), MILLION / 2);
    }
}
