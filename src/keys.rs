//! Свои клавиши действий экрана. Экран понимает клавиши по умолчанию: нажатая переводится в ту,
//! что была у её действия, поэтому переназначение не меняет разбор клавиш.

use std::borrow::Cow;
use std::collections::BTreeMap;

use ratatui::crossterm::event::KeyCode;

use crate::settings::{self, Entry, Kind, Layer, TABLE, Value};
use crate::words;

/// Клавиши, которые не отдаются действиям: перемещение, выход, пробел и список всех клавиш.
const SERVICE: [char; 7] = ['h', 'j', 'k', 'l', 'q', ' ', '?'];

const RUSSIAN: &str = "йцукенгшщзхъфывапролджэячсмитьбЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭЯЧСМИТЬБёЁ";
const LATIN: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,QWERTYUIOP{}ASDFGHJKL:\"ZXCVBNM<`~";

/// Та же физическая клавиша в латинской раскладке. Точка — это `/` русской раскладки.
pub(crate) fn latin(c: char) -> char {
    if c == '.' {
        return '/';
    }
    RUSSIAN.chars().zip(LATIN.chars()).find(|(ru, _)| *ru == c).map_or(c, |(_, en)| en)
}

/// Настройки-клавиши по порядку таблицы.
pub(crate) fn actions() -> impl Iterator<Item = &'static Entry> {
    TABLE.iter().filter(|e| e.kind == Kind::Key)
}

fn only(value: &Value) -> Option<char> {
    value.text().and_then(|t| t.chars().next())
}

/// Набранная клавиша; отказ говорит, чья она.
pub(crate) fn parse(key: &str, text: &str) -> Result<Value, String> {
    let mut chars = text.chars();
    let one = chars.next().filter(|_| chars.next().is_none()).map(latin);
    match one {
        Some(c) if SERVICE.contains(&c) => Err(words::service_key(c)),
        Some(c) if c.is_ascii_graphic() => Ok(Value::Text(Cow::Owned(c.to_string()))),
        _ => Err(words::bad_value(key, text, Kind::Key)),
    }
}

/// Клавиша действия `keys.<name>`.
pub fn of(layers: &[Layer], name: &str) -> char {
    let entry = actions().find(|e| e.key.strip_prefix("keys.") == Some(name));
    entry.and_then(|e| only(&settings::resolve(e, layers).0)).unwrap_or(' ')
}

/// Нажатая клавиша глазами экрана: клавиша действия становится его умолчанием, а умолчание
/// переназначенного действия — пустой. Остальные проходят как есть.
pub fn pressed(layers: &[Layer], code: KeyCode) -> KeyCode {
    let KeyCode::Char(c) = code else { return code };
    let c = latin(c);
    if let Some(e) = actions().find(|e| only(&settings::resolve(e, layers).0) == Some(c)) {
        return only(&e.default).map_or(KeyCode::Null, KeyCode::Char);
    }
    // Фильтр с Shift листают назад; у переназначенного это Shift его клавиши.
    if c.is_ascii_uppercase() && c.to_ascii_lowercase() == of(layers, "filter") {
        return KeyCode::Char('F');
    }
    // С Shift клавиша открытия раскрывает окошко сессии.
    if c.is_ascii_uppercase() && c.to_ascii_lowercase() == of(layers, "open") {
        return KeyCode::Char('O');
    }
    // С Shift клавиша записи находки разбирает записанное.
    if c.is_ascii_uppercase() && c.to_ascii_lowercase() == of(layers, "found") {
        return KeyCode::Char('N');
    }
    if matches!(c, 'F' | 'N') || actions().any(|e| only(&e.default) == Some(c)) {
        return KeyCode::Null;
    }
    KeyCode::Char(c)
}

/// Убирает из прочитанного файла столкновения клавиш. Ищутся по итоговым клавишам, поэтому обмен
/// двух действий читается как есть. Клавишу оставляет действие, у которого она по умолчанию,
/// иначе первое по таблице.
pub(crate) fn untangle(values: &mut BTreeMap<&'static str, Value>, skipped: &mut Vec<String>) {
    loop {
        let mut holders: BTreeMap<char, Vec<&Entry>> = BTreeMap::new();
        for e in actions() {
            if let Some(c) = only(values.get(e.key).unwrap_or(&e.default)) {
                holders.entry(c).or_default().push(e);
            }
        }
        let mut dropped = false;
        for all in holders.values().filter(|all| all.len() > 1) {
            let moved = |e: &&Entry| values.get(e.key).is_some_and(|v| *v != e.default);
            let keep = all.iter().find(|e| !moved(e)).unwrap_or(&all[0]).key;
            let out: Vec<_> = all.iter().filter(|e| e.key != keep && moved(e)).map(|e| e.key).collect();
            for key in out {
                if let Some(value) = values.remove(key) {
                    skipped.push(format!("{key}: {}", words::key_taken(&value, keep)));
                    dropped = true;
                }
            }
        }
        if !dropped {
            return;
        }
    }
}
