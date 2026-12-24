//! Сколько стоят проверки безопасности, которые плагин `security-guidance` делает сам, мимо журнала
//! сессии [замер 24.12.2026, 15 задач: 5,25 млн токенов и $15,17 против $15,13 самих задач]. Плагин
//! пишет о них в свой журнал — два файла по 1 МиБ по кругу [`hooks/_base.py` плагина 2.0.27], —
//! поэтому счёт ведётся на доске.

use std::fs;
use std::ops::AddAssign;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Сначала старый файл: строки учитываются по порядку времени.
const LOGS: [&str; 2] = ["security/log.txt.1", "security/log.txt"];

/// Проверки одной сессии.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reviews {
    pub count: u32,
    pub tokens: u64,
    /// Цена по прайсу API, как её посчитал сам плагин, в миллионных долях доллара.
    pub micros: u64,
    /// Время последней учтённой строки: журнал читается много раз.
    pub seen: String,
}

/// Запись доски о проверках сессии.
pub fn note(session: &str) -> String {
    format!("security {session}")
}

impl Reviews {
    /// Добавляет ещё не учтённые проверки сессии с коротким id `session`. Плагина нет, журнала нет или
    /// строка в нём незнакомая — добавлять нечего.
    pub fn read(&mut self, account: &Path, session: &str) {
        for log in LOGS {
            let Ok(text) = fs::read(account.join(log)) else { continue };
            String::from_utf8_lossy(&text).lines().for_each(|line| {
                if let Some(one) = review(line, session).filter(|one| one.seen > self.seen) {
                    *self += &one;
                }
            });
        }
    }
}

impl AddAssign<&Self> for Reviews {
    fn add_assign(&mut self, other: &Self) {
        self.count += other.count;
        self.tokens += other.tokens;
        self.micros += other.micros;
        self.seen = self.seen.clone().max(other.seen.clone());
    }
}

/// `[время] Review usage: review=commit session=… model=… calls=1 in=4 out=774 cache_read=… cache_write=… est_cost_usd=0.0951`,
/// с `~` на конце, если цены модели плагин не знает.
fn review(line: &str, session: &str) -> Option<Reviews> {
    let (at, said) = line.strip_prefix('[')?.split_once("] Review usage: ")?;
    let field = |name: &str| said.split(' ').find_map(|word| word.strip_prefix(name)?.strip_prefix('='));
    field("session").filter(|id| !session.is_empty() && id.starts_with(session))?;
    let mut tokens = 0;
    for name in ["in", "out", "cache_read", "cache_write"] {
        tokens += field(name)?.parse::<u64>().ok()?;
    }
    let dollars: f64 = field("est_cost_usd")?.trim_end_matches('~').parse().ok()?;
    Some(Reviews { count: 1, tokens, micros: (dollars * 1e6).round() as u64, seen: at.to_owned() })
}
