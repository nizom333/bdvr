//! Цена токенов по прайсу API, 20.12.2026: <https://platform.claude.com/docs/en/about-claude/pricing>.
//!
//! Подписка считает иначе и формулу не раскрывает, но доллары позволяют сравнить сессии
//! разных моделей одной цифрой.

use crate::journal::{Paid, Spend};

/// Семейство с версией, цена миллиона токенов входа и доля от неё за чтение кеша. Неизвестная
/// младшая версия считается по ближайшей известной ниже, неизвестная старшая — по семейству.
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
    let p = paid(model, s);
    p.new + p.output + p.read
}

/// Запасная цена запроса модели, которой нет в прайсе: только для пределов расходов, на экране
/// такая модель показана токенами. У известной модели — ноль.
pub fn guess(model: &str, s: &Spend) -> u64 {
    match unknown(model) {
        true => micros("", s),
        false => 0,
    }
}

/// Чужое имя без семейства: цены не угадать.
fn unknown(model: &str) -> bool {
    !model.is_empty() && !model.starts_with('<') && names(model).next().is_none()
}

/// Цена одного запроса по видам токенов.
pub fn paid(model: &str, s: &Spend) -> Paid {
    // Ноль, а на экране только токены (`words::unpriced`).
    if unknown(model) {
        return Paid::default();
    }
    let known =
        names(model).find_map(|n| PRICES.iter().find(|(name, ..)| *name == n)).map(|&(_, input, read)| (input, read));
    let (input, read) = known.unwrap_or_else(|| match model.contains("haiku") {
        true if s.input + s.written + s.read > LONG => (0.5, 0.1),
        true => (0.1, 0.1),
        false => (2.0, 0.05),
    });
    let n = |tokens: u64| tokens as f64;
    let short = n(s.written.saturating_sub(s.hour));
    let part = |tokens: f64| (input * tokens).round() as u64;
    Paid {
        new: part(n(s.input) + short * 1.25 + n(s.hour) * 2.0),
        output: part(n(s.output) * 5.0),
        read: part(n(s.read) * read),
        again: 0,
    }
}

/// Имена, под которыми модель может стоять в прайсе, от частного к общему: `opus-5-6` даёт
/// `opus-5-6`, `opus-5-5` … `opus-5-0`, `opus-5`, `opus`. Дата в конце имени — не версия.
fn names(model: &str) -> impl Iterator<Item = String> {
    let parts: Vec<&str> = model.split('-').collect();
    let at = parts.iter().position(|p| ["fable", "opus", "sonnet", "haiku"].contains(p));
    let version = |i: usize| parts.get(i).filter(|p| p.len() <= 2).and_then(|p| p.parse::<u32>().ok());
    let family = at.map(|i| (parts[i], version(i + 1), version(i + 2)));
    family.into_iter().flat_map(|(name, major, minor)| {
        let minors = major
            .zip(minor)
            .map_or(Vec::new(), |(major, minor)| (0..=minor).rev().map(|m| format!("{name}-{major}-{m}")).collect());
        minors.into_iter().chain(major.map(|major| format!("{name}-{major}"))).chain([name.to_owned()])
    })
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
            // Дата — не версия: это Fable 5, а не 5.2.
            ("claude-fable-5-20260101", 100),
            // Новая версия — по последней известной своего семейства.
            ("claude-opus-5-6", 20),
            ("claude-sonnet-5-6", 10),
        ] {
            assert_eq!(micros(model, &read), cents * 10_000, "{model}");
        }
        let all = Spend { input: MILLION, output: MILLION, written: 2 * MILLION, hour: MILLION, ..Spend::default() };
        assert_eq!(micros("claude-opus-5-5", &all), (4 + 20 + 5 + 8) * MILLION);
        assert_eq!(micros("claude-haiku-5-5", &Spend { output: MILLION, ..Spend::default() }), MILLION / 2);
    }
}
