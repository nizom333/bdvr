//! О чём зовут уведомлением и что значит нажатие на него.
use std::path::PathBuf;

use bdvr_desk::briefs::{Brief, Wait, What};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::{Deed, Tray, choices, key, words};

/// Вопрос, с которым зовут уведомлением.
#[derive(Clone, PartialEq, Debug)]
pub struct Call {
    pub project: PathBuf,
    pub issue: String,
    pub key: String,
    pub since: Timestamp,
    pub title: String,
    pub body: String,
    /// Готовые ответы — кнопки; номер ответа — его место.
    pub answers: Vec<String>,
}

impl Call {
    /// Имя уведомления: по нему система вернёт нажатое, даже если программу запускали заново.
    pub fn tag(&self) -> String {
        format!("{}\n{}\n{}", self.project.display(), self.issue, self.key)
    }

    /// Что значит нажатие: кнопка отвечает, щелчок открывает задачу.
    pub fn pressed(tag: &str, button: Option<&str>) -> Option<Deed> {
        let mut parts = tag.splitn(3, '\n');
        let (project, issue, key) = (PathBuf::from(parts.next()?), parts.next()?, parts.next()?);
        Some(match button {
            Some(at) => Deed::Answer { project, key: key.to_owned(), at: at.parse().ok()? },
            None => Deed::Show { project, issue: Some(issue.to_owned()) },
        })
    }
}

impl Tray {
    /// О чём зовут уведомлением. О готовом к «Влить» и о тихом проекте — нет: первое говорит очередь, а второй
    /// просил молчать.
    pub fn calls(&self) -> Vec<Call> {
        let several = self.briefs.len() > 1;
        let call = |(brief, wait): (&Brief, &Wait)| {
            let What::Task(ask) = &wait.what else { return None };
            let head = words::asks(&wait.title, ask);
            Some(Call {
                project: brief.path.clone(),
                issue: wait.issue.clone(),
                key: key(wait),
                since: ask.since?,
                title: if several { words::of(&self.name(&brief.path), &head) } else { head },
                body: ask.title.clone(),
                answers: if ask.answers { choices(ask).into_iter().map(|c| c.name).collect() } else { Vec::new() },
            })
        };
        let (now, zone) = (Timestamp::now(), TimeZone::system());
        // О вопросах ночи очередь утром зовёт один раз обо всех; вышла — скажем мы, но тоже не раньше утра.
        let kept = |brief: &Brief, wait: &Wait| {
            let What::Task(ask) = &wait.what else { return false };
            let gone = |at| brief.habits.holds(at, &zone);
            wait.asks && (gone(now) || brief.running && ask.since.is_some_and(gone))
        };
        self.waits().filter(|(b, w)| !b.quiet && !kept(b, w)).filter_map(call).collect()
    }

    /// Есть ли где-нибудь очередь: до неё звать не о чем.
    pub fn queued(&self) -> bool {
        self.briefs.iter().any(|b| b.progress.is_some())
    }
}
