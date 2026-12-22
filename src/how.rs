//! Как ведётся очередь: значения, с которыми её запустили. Живут на доске, поэтому правка файла
//! настроек идущую очередь не меняет; исключения применяет `revise`.

use anyhow::Result;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::board::Board;
use crate::rate::Picks;
use crate::review;
use crate::settings::{self, CAP, CAP_TOKENS, Layer, MIN_FREE, Origin, Value};
use crate::words;

/// Запись о запуске на доске.
pub const KEY: &str = "how";

fn cap() -> u32 {
    CAP
}

fn cap_tokens() -> u32 {
    CAP_TOKENS
}

fn min_free() -> u32 {
    MIN_FREE
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct How {
    pub parallel: u8,
    pub ask: bool,
    pub prompt: String,
    pub model: Option<String>,
    /// `None` — по `effort.*`, `auto` — встроенное по сложности, `model` — уровень самой модели.
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub advisor: Option<String>,
    #[serde(default)]
    pub picks: Picks,
    pub branch: Option<String>,
    #[serde(default)]
    pub base: Option<String>,
    #[serde(default)]
    pub no_review: bool,
    #[serde(default)]
    pub review: review::Rules,
    pub no_branch: bool,
    #[serde(default)]
    pub pace: bool,
    #[serde(default = "cap")]
    pub cap: u32,
    #[serde(default = "cap_tokens")]
    pub cap_tokens: u32,
    #[serde(default = "min_free")]
    pub min_free: u32,
    #[serde(default)]
    pub fresh_above: Option<u32>,
    #[serde(default)]
    pub quiet: bool,
    /// Что о `queue.parallel` и `queue.ask` говорили настройки, когда их смотрели в последний раз:
    /// `revise` применяет только то, что с тех пор изменилось, и не затирает флаги запуска.
    #[serde(default)]
    set_parallel: Option<u8>,
    #[serde(default)]
    set_ask: Option<bool>,
}

/// Значение ключа из таблицы: ключи здесь свои, неизвестного среди них нет.
fn value(key: &str, layers: &[Layer]) -> Value {
    settings::find(key).map_or(Value::Unset, |entry| settings::resolve(entry, layers).0)
}

fn parallel(layers: &[Layer]) -> u8 {
    value("queue.parallel", layers).int().and_then(|n| n.try_into().ok()).unwrap_or(1)
}

impl How {
    /// Настройки запуска: флаг, затем файлы, затем умолчание. Чего в таблице настроек нет, —
    /// модель, ветки, ревью, — вписывает вызывающий.
    pub fn new(flags: Layer, files: Vec<Layer>) -> Self {
        let set_parallel = Some(parallel(&files));
        let set_ask = Some(value("queue.ask", &files).on());
        let layers: Vec<Layer> = std::iter::once(flags).chain(files).collect();
        let number = |key, otherwise| value(key, &layers).int().unwrap_or(otherwise);
        let text = |key| value(key, &layers).text().map(str::to_owned);
        let word = |key: &str| value(key, &layers).text().unwrap_or_default().to_owned();
        let by_level = |section: &str| ["simple", "medium", "hard"].map(|level| word(&format!("{section}.{level}")));
        // `auto` из файла и по умолчанию — это «по настройкам уровней»; названное флагом — как есть.
        let flagged = settings::find("queue.effort").is_ok_and(|e| settings::resolve(e, &layers).1 == Origin::Flag);
        let effort = text("queue.effort").filter(|e| flagged || e != "auto");
        Self {
            parallel: parallel(&layers),
            ask: value("queue.ask", &layers).on(),
            prompt: text("queue.prompt").unwrap_or_default(),
            effort,
            picks: Picks {
                models: by_level("models"),
                effort: by_level("effort"),
                advisor: by_level("advisor"),
                rating: value("rate.enabled", &layers).on(),
                rater: word("rate.model"),
            },
            review: review::Rules {
                enabled: value("review.enabled", &layers).on(),
                model: word("review.model"),
                effort: word("review.effort"),
                rounds: number("review.rounds", review::ROUNDS),
                budget: number("review.budget", review::BUDGET),
            },
            base: text("queue.base"),
            pace: value("queue.pace", &layers).on(),
            cap: number("queue.cap", CAP),
            cap_tokens: number("queue.cap_tokens", CAP_TOKENS),
            min_free: number("queue.min_free", MIN_FREE),
            fresh_above: value("queue.fresh_above", &layers).int(),
            quiet: value("queue.quiet", &layers).on(),
            set_parallel,
            set_ask,
            ..Self::default()
        }
    }

    /// `resume`: берёт из настроек новые `queue.parallel` и `queue.ask`, флаг важнее. Отдаёт
    /// строки о том, что изменилось.
    pub fn revise(&mut self, flag: Option<u8>, files: &[Layer]) -> Vec<String> {
        let (was_parallel, was_ask) = (self.parallel, self.ask);
        let (now_parallel, now_ask) = (parallel(files), value("queue.ask", files).on());
        // Очередь, запущенная до настроек, их не видела: новое для неё всё, что названо не умолчанием.
        let seen = |key| settings::find(key).map(|e| e.default.clone()).unwrap_or(Value::Unset);
        let old_parallel = self.set_parallel.map_or_else(|| seen("queue.parallel").int(), |n| Some(n.into()));
        let old_ask = self.set_ask.unwrap_or_else(|| seen("queue.ask").on());
        if old_parallel != Some(now_parallel.into()) {
            self.parallel = now_parallel;
        }
        if old_ask != now_ask {
            self.ask = now_ask;
        }
        self.parallel = flag.unwrap_or(self.parallel);
        (self.set_parallel, self.set_ask) = (Some(now_parallel), Some(now_ask));
        let mut said = Vec::new();
        if self.parallel != was_parallel {
            let int = |n: u8| Value::Int(n.into());
            said.push(words::changed("queue.parallel", &int(was_parallel), &int(self.parallel)));
        }
        if self.ask != was_ask {
            said.push(words::changed("queue.ask", &Value::Bool(was_ask), &Value::Bool(self.ask)));
        }
        said
    }
}

/// `revise` записи на доске: изменения — в ленту и на экран вызывающего. Отдаёт запись и строки.
pub fn revise(board: &Board, flag: Option<u8>, files: &[Layer]) -> Result<Option<(How, Vec<String>)>> {
    let Some(mut how) = board.note::<How>(KEY)? else { return Ok(None) };
    let said = how.revise(flag, files);
    board.put(KEY, &how)?;
    for line in &said {
        board.tell(Timestamp::now(), None, line)?;
    }
    Ok(Some((how, said)))
}
