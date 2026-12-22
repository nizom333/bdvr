//! Таблица настроек и порядок источников. Без диска: получает текст файла, отдаёт значения
//! и новый текст; файлы читает и пишет `config`.

use std::collections::BTreeMap;

use serde_json::{Map, Value as Json};

use crate::words;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Queue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bool,
    /// Целое в границах, обе входят.
    Int {
        min: u32,
        max: u32,
    },
    /// Целые доллары, как у `--cap`; от одного: с нулём не пошла бы ни одна задача.
    Dollars,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    Int(u32),
}

/// Откуда значение.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Flag,
    Person,
    Default,
}

#[derive(Debug)]
pub struct Entry {
    /// `раздел.имя`: в файле это объект раздела и ключ в нём.
    pub key: &'static str,
    pub section: Section,
    pub kind: Kind,
    /// Повторяет поведение без настроек.
    pub default: Value,
}

/// Все настройки, по разделам.
pub const TABLE: &[Entry] = &[
    Entry {
        key: "queue.parallel",
        section: Section::Queue,
        kind: Kind::Int { min: 1, max: 3 },
        default: Value::Int(1),
    },
    Entry { key: "queue.ask", section: Section::Queue, kind: Kind::Bool, default: Value::Bool(false) },
    Entry { key: "queue.cap", section: Section::Queue, kind: Kind::Dollars, default: Value::Int(40) },
];

/// Настройка по ключу; отказ называет все ключи.
pub fn find(key: &str) -> Result<&'static Entry, String> {
    TABLE.iter().find(|e| e.key == key).ok_or_else(|| {
        let known: Vec<_> = TABLE.iter().map(|e| e.key).collect();
        words::no_setting(key, &known.join(", "))
    })
}

impl Entry {
    /// Значение, набранное человеком.
    pub fn parse(&self, text: &str) -> Result<Value, String> {
        let value = match self.kind {
            Kind::Bool => match text {
                "да" | "true" => Some(Value::Bool(true)),
                "нет" | "false" => Some(Value::Bool(false)),
                _ => None,
            },
            Kind::Int { .. } | Kind::Dollars => text.parse().ok().map(Value::Int),
        };
        value.filter(|v| self.allows(*v)).ok_or_else(|| words::bad_value(self.key, text, self.kind))
    }

    /// Значение из файла: тип JSON должен совпасть, строка «2» — не число.
    fn read(&self, json: &Json) -> Option<Value> {
        let value = match self.kind {
            Kind::Bool => json.as_bool().map(Value::Bool),
            Kind::Int { .. } | Kind::Dollars => json.as_u64().and_then(|n| n.try_into().ok()).map(Value::Int),
        };
        value.filter(|v| self.allows(*v))
    }

    fn allows(&self, value: Value) -> bool {
        match (self.kind, value) {
            (Kind::Bool, Value::Bool(_)) => true,
            (Kind::Int { min, max }, Value::Int(n)) => (min..=max).contains(&n),
            (Kind::Dollars, Value::Int(n)) => n >= 1,
            _ => false,
        }
    }
}

/// Что назвал один источник.
#[derive(Debug)]
pub struct Layer {
    origin: Origin,
    values: BTreeMap<&'static str, Value>,
}

/// Разделы файла; не тот вид — словами, что не так.
fn sections(text: &str) -> Result<Map<String, Json>, String> {
    match serde_json::from_str(text) {
        Ok(Json::Object(top)) => Ok(top),
        Ok(_) => Err(words::NOT_SECTIONS.into()),
        Err(e) => Err(words::not_json(&e.to_string())),
    }
}

/// Читает файл источника. Второе — что в нём пропущено и почему.
pub fn layer(origin: Origin, text: &str) -> (Layer, Vec<String>) {
    let mut values = BTreeMap::new();
    let mut skipped = Vec::new();
    let top = sections(text).unwrap_or_else(|why| {
        skipped.push(why);
        Map::new()
    });
    for (section, body) in &top {
        let Some(body) = body.as_object() else {
            skipped.push(words::not_a_section(section));
            continue;
        };
        for (name, json) in body {
            match find(&format!("{section}.{name}")) {
                Ok(entry) => match entry.read(json) {
                    Some(value) => {
                        values.insert(entry.key, value);
                    }
                    None => skipped.push(words::bad_value(entry.key, &json.to_string(), entry.kind)),
                },
                Err(why) => skipped.push(why),
            }
        }
    }
    (Layer { origin, values }, skipped)
}

/// Значение настройки: из первого источника, который его назвал, иначе умолчание.
pub fn resolve(entry: &Entry, layers: &[Layer]) -> (Value, Origin) {
    let named = layers.iter().find_map(|l| l.values.get(entry.key).map(|v| (*v, l.origin)));
    named.unwrap_or((entry.default, Origin::Default))
}

/// Новый текст файла: настройка записана или, без `value`, убрана; остальное как было.
/// `None` — менять нечего. Файл, который не разобрать, не переписывается.
pub fn edit(text: Option<&str>, entry: &Entry, value: Option<Value>) -> Result<Option<String>, String> {
    let mut top = text.map(sections).transpose()?.unwrap_or_default();
    let (section, name) = entry.key.split_once('.').unwrap_or((entry.key, ""));
    if top.get(section).is_some_and(|body| !body.is_object()) {
        return Err(words::not_a_section(section));
    }
    match value {
        Some(value) => {
            let json = match value {
                Value::Bool(b) => Json::from(b),
                Value::Int(n) => Json::from(n),
            };
            let body = top.entry(section).or_insert_with(|| Json::Object(Map::new()));
            if let Some(body) = body.as_object_mut() {
                body.insert(name.into(), json);
            }
        }
        None => {
            let Some(body) = top.get_mut(section).and_then(Json::as_object_mut) else { return Ok(None) };
            if body.remove(name).is_none() {
                return Ok(None);
            }
            if body.is_empty() {
                top.remove(section);
            }
        }
    }
    Ok(Some(format!("{:#}\n", Json::Object(top))))
}
