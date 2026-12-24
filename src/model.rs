//! Задача beads, как её отдаёт `bd list --json`.

use jiff::Timestamp;
use serde::{Deserialize, Deserializer};

/// Метка задачи, которую делает человек: агенту её не дают.
pub const HUMAN_LABEL: &str = "ready-for-human";

/// Метка срочной задачи (`bdvr bug --urgent`): готовой очередь берёт её раньше прочих. Одного
/// приоритета мало: среди равных решает дата, и старый P0 шёл бы раньше.
pub const URGENT_LABEL: &str = "urgent";

/// Метка главной задачи, пока `bdvr merge` вливает в неё другую: после двоеточия — ID влитой.
pub const MERGING_PREFIX: &str = "merging:";

/// Метка задачи, которую `bdvr split` спрятал от очереди на время деления.
pub const SPLITTING_PREFIX: &str = "splitting:";

/// То же, но отложенной не им: после деления она такой и останется.
pub const SPLIT_KEPT_PREFIX: &str = "split-kept:";

/// Метка заведённой им части: по ней повтор её находит.
pub const PART_PREFIX: &str = "part:";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "String")]
pub enum Status {
    InProgress,
    #[default]
    Open,
    Blocked,
    Deferred,
    /// Свой статус проекта, которого мы не знаем.
    Other,
    Closed,
}

impl From<String> for Status {
    fn from(s: String) -> Self {
        match s.as_str() {
            "in_progress" => Self::InProgress,
            "open" => Self::Open,
            "blocked" => Self::Blocked,
            "deferred" => Self::Deferred,
            "closed" => Self::Closed,
            _ => Self::Other,
        }
    }
}

impl Status {
    /// Как статус называет bd.
    pub fn name(self) -> &'static str {
        match self {
            Self::InProgress => "in_progress",
            Self::Open => "open",
            Self::Blocked => "blocked",
            Self::Deferred => "deferred",
            Self::Other => "other",
            Self::Closed => "closed",
        }
    }
}

/// Связь задачи с другой задачей.
#[derive(Debug, Clone, Deserialize)]
pub struct Dep {
    pub issue_id: String,
    pub depends_on_id: String,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Issue {
    pub id: String,
    pub title: String,
    pub description: String,
    #[serde(deserialize_with = "or_default")]
    pub design: String,
    #[serde(deserialize_with = "or_default")]
    pub acceptance_criteria: String,
    #[serde(deserialize_with = "or_default")]
    pub notes: String,
    pub status: Status,
    pub priority: i64,
    #[serde(deserialize_with = "or_default")]
    pub issue_type: String,
    #[serde(deserialize_with = "or_default")]
    pub labels: Vec<String>,
    #[serde(deserialize_with = "or_default")]
    pub parent: String,
    #[serde(deserialize_with = "or_default")]
    pub dependencies: Vec<Dep>,
    /// Растёт с каждым комментарием: по нему видно, что ответили.
    pub comment_count: u64,
    pub created_at: Timestamp,
    pub closed_at: Option<Timestamp>,
    pub is_template: bool,
}

impl Issue {
    pub fn closed(&self) -> bool {
        self.status == Status::Closed
    }

    /// Кого в неё вливает `bdvr merge`, начатая и ещё не доделанная.
    pub fn merging(&self) -> impl Iterator<Item = &str> {
        self.labels.iter().filter_map(|l| l.strip_prefix(MERGING_PREFIX))
    }

    /// Спрятана на время `bdvr split`.
    pub fn splitting(&self) -> bool {
        self.labels.iter().any(|l| l.starts_with(SPLITTING_PREFIX))
    }

    /// Отложена не человеком, а на время `bdvr merge` или `split`: она вернётся, и это по-прежнему
    /// работа.
    pub fn held(&self) -> bool {
        self.status == Status::Deferred && (self.merging().next().is_some() || self.splitting())
    }

    /// Блокеры задачи, закрытые и открытые.
    pub fn blockers(&self) -> impl Iterator<Item = &str> {
        self.dependencies
            .iter()
            .filter(|d| d.kind == "blocks" && d.issue_id == self.id && d.depends_on_id != self.id)
            .map(|d| d.depends_on_id.as_str())
    }
}

/// `null` в ответе bd — то же, что поля нет.
fn or_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::deserialize(d)?.unwrap_or_default())
}
