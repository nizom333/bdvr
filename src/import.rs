//! Разовый перенос настроек из прежней программы bdv: получает текст её файла, отдаёт то, чему есть
//! ключ в таблице. Без диска: читает и пишет файлы вызывающий.

use serde_json::Value as Json;

use crate::settings::{self, Entry, Value};
use crate::words;

#[derive(Debug)]
pub struct Taken {
    /// Имя в файле bdv.
    pub from: String,
    pub entry: &'static Entry,
    pub value: Value,
}

#[derive(Debug, Default)]
pub struct Import {
    pub taken: Vec<Taken>,
    /// Имя в файле bdv и почему не взято.
    pub skipped: Vec<(String, String)>,
}

/// Ключ таблицы и набранное значение; `Ok(None)` — в bdv это «по умолчанию».
type Moved = Result<Option<(String, String)>, String>;

pub fn bdv(text: &str) -> Result<Import, String> {
    let top = settings::sections(text)?;
    let mut all = Import::default();
    for (section, body) in &top {
        let Some(body) = body.as_object().filter(|_| section == "ui" || section == "agent") else {
            all.skipped.push((section.clone(), words::NO_SUCH_HERE.into()));
            continue;
        };
        for (name, json) in body {
            let from = format!("{section}.{name}");
            match (from.as_str(), json.as_object()) {
                // Имена ключей — из bdv: internal/agent/config.go, models и advisors по сложности.
                ("agent.models" | "agent.advisors", Some(levels)) => {
                    let ours = if name == "models" { "models" } else { "advisor" };
                    for (level, json) in levels {
                        all.put(format!("{from}.{level}"), word(&format!("{ours}.{level}"), json));
                    }
                }
                _ => all.put(from.clone(), moved(&from, json)),
            }
        }
    }
    Ok(all)
}

impl Import {
    fn put(&mut self, from: String, moved: Moved) {
        let found = moved.and_then(|found| {
            found
                .map(|(key, text)| {
                    let entry = settings::find(&key).map_err(|_| words::NO_SUCH_HERE.to_owned())?;
                    Ok((entry, entry.parse(&text)?))
                })
                .transpose()
        });
        match found {
            Ok(Some((entry, value))) => self.taken.push(Taken { from, entry, value }),
            Ok(None) => {}
            Err(why) => self.skipped.push((from, why)),
        }
    }
}

fn word(key: &str, json: &Json) -> Moved {
    match json {
        Json::Null => Ok(None),
        Json::String(text) if text.is_empty() => Ok(None),
        Json::String(text) => Ok(Some((key.into(), text.clone()))),
        other => Ok(Some((key.into(), other.to_string()))),
    }
}

fn moved(from: &str, json: &Json) -> Moved {
    let flag = |key: &str, on: &str, off: &str| -> Moved {
        let typed = word(key, json)?;
        Ok(typed.map(|(key, text)| {
            let text = match text {
                t if t == on => "да".into(),
                t if t == off => "нет".into(),
                t => t,
            };
            (key, text)
        }))
    };
    match from {
        "ui.parallel" => word("queue.parallel", json),
        "ui.theme" | "ui.card" | "ui.open" => word(from, json),
        "ui.tree" => word("ui.list_width", json),
        "ui.queue" => flag("queue.ask", "ask", "auto"),
        "ui.rate" => flag("rate.enabled", "auto", "off"),
        "agent.queue_command" => {
            let typed = word("queue.prompt", json)?;
            // bdv подставлял ещё {short} и {title}: здесь они ушли бы в сессию как есть.
            match typed {
                Some((_, text)) if text.replace("{id}", "").contains('{') => Err(words::ONLY_ID.into()),
                typed => Ok(typed),
            }
        }
        // 0 в bdv — умолчание, меньше нуля — без потолка (BudgetMicros).
        "agent.task_budget_usd" => match json.as_f64() {
            Some(0.0) => Ok(None),
            Some(n) if n < 0.0 => Err(words::NO_UNLIMITED.into()),
            Some(n) => Ok(Some(("queue.cap".into(), n.to_string()))),
            None => word("queue.cap", json),
        },
        _ => Err(words::NO_SUCH_HERE.into()),
    }
}
