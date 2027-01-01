//! Сводка за ночь: что влито, что застряло, сколько ушло токенов и какой код прочесть человеку.
//! Всё берётся с доски, и не из очереди, где можно: после «всё сделано» доска её забывает.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail};
use jiff::civil::{Date, DateTime, Time};
use jiff::{Timestamp, ZonedDateTime};
use serde::{Deserialize, Serialize};

use crate::board::{Board, Run};
use crate::decided::{self, Shown};
use crate::ending;
use crate::engine::{Pause, Queue};
use crate::forest::Target;
use crate::pace::{self, Limits};
use crate::revert::{self, Span};
use crate::review::Place;
use crate::rules;
use crate::spans::{self, Phase, Sleep, Stage, StageMark};
use crate::study::Purpose;
use crate::work::{Range, Work};
use crate::{rate, study, summary, words};

/// Запись доски: что влито в основную ветку, от старого к новому.
const LANDED: &str = "landed";

/// Запись доски: что человека просили прочесть, от старого к новому.
const LOOKS: &str = "looks";

/// Запись доски: где сделано сверх задачи. Отдельно от `LOOKS`: просьба о рискованных местах
/// той же работы иначе стёрла бы это.
const BEYOND: &str = "beyond";

/// Запись доски: эпик или группа проверены и ждут человека перед слиянием.
const LANDING: &str = "landing";

/// Запись доски: имя эпика или группы, показанного раньше, но без согласия на слияние.
const REFUSED: &str = "land-refused";

/// Запись доски: итог последней очереди, для экрана.
const PAST: &str = "past";

/// Сколько последних записей хранить: сводка смотрит на дни, а не на месяцы.
const KEPT: usize = 100;

/// Запись доски: показания недельного лимита, от старого к новому.
const WEEK: &str = "week-readings";

/// Сколько разных показаний недели помнить: проценты за неделю меняются около ста раз на аккаунт.
const READINGS: usize = 500;

/// С какого часа начинается «прошлый вечер».
pub(crate) const EVENING: Time = Time::constant(18, 0, 0, 0);

/// Работа целиком дошла до основной ветки.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Landed {
    pub at: Timestamp,
    /// ID эпика или имя группы.
    pub name: String,
    pub base: String,
    pub range: Range,
}

/// Эти места просили прочесть.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    pub at: Timestamp,
    pub name: String,
    pub places: Vec<Place>,
    pub range: Range,
}

pub fn landed(board: &Board, one: Landed) -> Result<()> {
    push(board, LANDED, one, |_| true)
}

/// Какие спецификации и группы влиты: строки «ID: название», от старого к новому. Нужна ли запись, `fresh` решает по
/// коммиту, которым кончилось слияние.
pub fn landed_titles(board: &Board, fresh: &dyn Fn(&str) -> bool) -> Result<Vec<String>> {
    let all: Vec<Landed> = board.note(LANDED)?.unwrap_or_default();
    let mut lines = Vec::new();
    for one in all.into_iter().filter(|l| fresh(&l.range.1)) {
        let title = board.note::<String>(&title_note(&one.name))?;
        let line = title.map_or_else(|| format!("- {}", one.name), |title| format!("- {}: {title}", one.name));
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    Ok(lines)
}

/// Влита ли эта спецификация или группа с тех пор.
pub fn landed_since(board: &Board, name: &str, since: Timestamp) -> Result<bool> {
    let all: Vec<Landed> = board.note(LANDED)?.unwrap_or_default();
    Ok(all.iter().any(|one| one.name == name && one.at >= since))
}

/// Эпик или группа проверены, и вливает их слово человека: очередь продолжат — значит, он согласен.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Landing {
    pub name: String,
    /// Основная ветка и общая на тот миг, когда остановились.
    pub range: Range,
    pub rule: Rule,
    /// Почему после «Влить» остановились снова; `None` — показали впервые, всё проверено.
    pub why: Option<String>,
}

impl Landing {
    /// Ждёт ли это готовое слова человека. `Closed` с записью — «Пауза» после «Влить»: заново прогон на паузе
    /// не начнётся, и коммиты поверх согласия покажут перед слиянием. Прогон забраковал готовое — очередь стоит
    /// уже не на `Closed`: см. `Engine::more`.
    pub fn awaits(&self, queue: &Queue) -> bool {
        matches!(queue.pause, Some(Pause::Whole { .. } | Pause::Closed)) && self.name == queue.target.name()
    }
}

/// Какое правило остановило.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    /// `git.land` = `ask`.
    Ask,
    /// Рискованные места читает человек (`queue.accept_changes` выключен).
    Risky,
}

pub fn set_landing(board: &Board, landing: Option<&Landing>) -> Result<()> {
    board.put(LANDING, &landing)
}

pub fn landing(board: &Board) -> Result<Option<Landing>> {
    Ok(board.note::<Option<Landing>>(LANDING)?.flatten())
}

/// Согласия на слияние нет, хотя готовое уже показывали: его вернули с замечанием или очередь продолжили не «Влить».
/// Следующий прогон покажет его снова. `None` — согласие дано.
pub fn refuse(board: &Board, name: Option<&str>) -> Result<()> {
    board.put(REFUSED, &name)
}

pub fn refused(board: &Board, name: &str) -> Result<bool> {
    Ok(board.note::<Option<String>>(REFUSED)?.flatten().is_some_and(|one| one == name))
}

/// Что об этой работе советовали прочитать.
pub fn advised(board: &Board, name: &str) -> Result<Vec<Place>> {
    let all: Vec<Look> = board.note(LOOKS)?.unwrap_or_default();
    Ok(all.into_iter().filter(|one| one.name == name).flat_map(|one| one.places).collect())
}

/// Задача от самой очереди или окна чинит готовое: её сессия запускает тесты и при отложенном прогоне.
pub fn repair_note(issue: &str) -> String {
    format!("repair {issue}")
}

/// О той же работе просят снова — прежняя просьба устарела.
pub fn look(board: &Board, one: Look) -> Result<()> {
    let name = one.name.clone();
    push(board, LOOKS, one, move |old: &Look| old.name != name)
}

pub fn beyond(board: &Board, one: Look) -> Result<()> {
    push(board, BEYOND, one.clone(), move |old: &Look| old.name != one.name || old.places != one.places)
}

fn push<T: Serialize + serde::de::DeserializeOwned>(
    board: &Board,
    key: &str,
    one: T,
    keep: impl Fn(&T) -> bool,
) -> Result<()> {
    let mut all: Vec<T> = board.note(key)?.unwrap_or_default();
    all.retain(keep);
    all.push(one);
    let old = all.len().saturating_sub(KEPT);
    board.put(key, &all.split_off(old))
}

pub fn title_note(issue: &str) -> String {
    format!("title {issue}")
}

/// Название задачи: трекер сводка не спрашивает.
pub fn titled(board: &Board, issue: &str, title: &str) -> Result<()> {
    board.put(&title_note(issue), &title)
}

/// Форма `bdvr digest --json`: описана в `docs/screen.md`, её читает бот.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Digest {
    pub since: Timestamp,
    pub until: Timestamp,
    /// Есть ли очередь на доске и ведёт ли её кто-нибудь.
    pub queue: State,
    pub merged: Vec<Merged>,
    pub landed: Vec<Whole>,
    pub held: Vec<Held>,
    pub stuck: Vec<Stuck>,
    pub spent: Spent,
    pub read: Vec<Read>,
    /// Что очередь приняла без человека (`queue.accept_changes`).
    pub accepted: Vec<Accepted>,
    /// Что очередь решила сама и чем это вернуть.
    pub decided: Vec<Shown>,
    /// Кто когда занимал места очереди; пусто — отметок на доске нет.
    pub places: Vec<Vec<Stint>>,
    /// Когда ждали человека.
    pub waited: Vec<Stint>,
    /// `None` — ни о одной сделанной задаче нет записей о сессиях.
    pub first_try: Option<Tries>,
    /// На что ушли токены разобранных сессий; пусто — разобранных нет.
    pub purposes: Vec<Share>,
    /// `None` — за этот срок лимит не снимали.
    pub week: Option<Week>,
}

/// С `from` по `to` задача (или спецификация целиком) была в этой фазе.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stint {
    pub issue: String,
    pub title: String,
    /// Это спецификация или группа целиком: ревью, полный прогон, слияние.
    pub whole: bool,
    pub phase: Phase,
    pub from: Timestamp,
    pub to: Timestamp,
}

/// Отметки одной задачи или спецификации, из которых складываются места.
#[derive(Debug, Clone)]
pub struct Track {
    pub issue: String,
    pub whole: bool,
    /// С этого времени и до первой отметки агент работает.
    pub from: Timestamp,
    pub marks: Vec<spans::Mark>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Tries {
    pub first: usize,
    /// Сделанные задачи, о которых это известно.
    pub of: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Share {
    pub purpose: Purpose,
    pub tokens: u64,
    pub permille: u64,
}

/// Сколько процентов недели подписки было потрачено в начале срока и в конце.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Week {
    pub from: u32,
    pub to: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Lines {
    pub added: u64,
    pub removed: u64,
}

/// Такой процент показывали с `from` по `to`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Reading {
    from: Timestamp,
    to: Timestamp,
    account: String,
    used: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Accepted {
    pub issue: String,
    pub title: String,
    pub line: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    None,
    Running,
    Standing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Merged {
    pub issue: String,
    pub title: String,
    pub at: Timestamp,
    /// Сколько шла работа, без ожидания человека.
    pub seconds: u64,
    /// Её потом откатили.
    pub reverted: bool,
    /// Строки последнего слияния; `None` — его на доске нет или коммитов в проекте уже нет.
    pub lines: Option<Lines>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Whole {
    pub name: String,
    pub title: String,
    pub at: Timestamp,
    pub base: String,
}

/// Ветка, которую очередь не отправила: похоже, в ней есть ключ или пароль.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Held {
    pub branch: String,
    pub server: String,
    /// Где он нашёлся.
    pub places: Vec<String>,
    /// Отправляет её: это решает человек. Запускать в папке проекта.
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stuck {
    /// `None` — стоит вся очередь.
    pub issue: Option<String>,
    pub title: String,
    pub why: String,
    /// `None` — вернётся сама.
    pub command: Option<String>,
}

/// Токены; цена по прайсу API — справкой.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Spent {
    pub tokens: u64,
    pub review: u64,
    pub rating: u64,
    /// Составление планов задач «По шагам».
    #[serde(default)]
    pub plans: u64,
    pub micros: u64,
    /// Дорогие первыми, вместе с их ревью.
    pub tasks: Vec<Cost>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Cost {
    pub issue: String,
    pub title: String,
    pub tokens: u64,
    pub micros: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Read {
    pub issue: String,
    pub title: String,
    pub why: String,
    pub files: Vec<String>,
    /// Показывает изменения; запускать в папке проекта.
    pub command: String,
}

/// Чем кончилась очередь. Считается один раз, пока она ещё на доске.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Past {
    /// ID эпика или имя группы; пусто — очередь по всему проекту.
    pub name: String,
    /// Пусто — название не записано.
    pub title: String,
    pub tasks: usize,
    pub first_try: usize,
    /// Секунды всех задач по тому, что с ними было; только ненулевые.
    pub steps: Vec<(Phase, u64)>,
    pub tokens: u64,
    pub into: Option<String>,
    pub read: Vec<Read>,
}

/// Записывает итог очереди `queue`; `into` — ветка, куда вливались её задачи. Очередь, что не
/// запустила ни одной сессии, оставляет доску без итога: прежний устарел с её началом.
pub fn finished(board: &Board, queue: &Queue, into: Option<String>, now: Timestamp) -> Result<()> {
    let runs = board.runs(queue.started)?;
    if queue.done.is_empty() && runs.is_empty() {
        return board.put(PAST, &None::<Past>);
    }
    let all = collect(board, queue.started, now, false)?;
    let name = match &queue.target {
        Target::Epic(name) | Target::Group(name) => name.clone(),
        Target::Project => String::new(),
    };
    let title = match &queue.target {
        Target::Epic(id) => title(board, id)?,
        _ => name.clone(),
    };
    // Влитое в основную ветку важнее общей: задачи в ней не остались.
    let landed = all.landed.iter().find(|l| l.name == name).map(|l| l.base.clone());
    let past = Past {
        tasks: queue.done.len(),
        first_try: summary::first_try(board, &queue.done)?,
        steps: steps(board, &runs, now)?,
        tokens: all.spent.tokens,
        into: landed.or(into).filter(|_| !queue.done.is_empty()),
        read: all.read,
        name,
        title,
    };
    board.put(PAST, &Some(past))
}

/// Итог последней очереди. Нет его или он не читается — экрану просто нечего показать.
pub fn past(board: &Board) -> Option<Past> {
    board.note::<Option<Past>>(PAST).ok().flatten().flatten()
}

fn steps(board: &Board, runs: &[Run], now: Timestamp) -> Result<Vec<(Phase, u64)>> {
    let sleeps: Vec<Sleep> = board.note(spans::SLEEPS)?.unwrap_or_default();
    let mut from = BTreeMap::new();
    for r in runs.iter().filter(|r| !r.side()) {
        let first = from.entry(&r.issue).or_insert(r.started);
        *first = r.started.min(*first);
    }
    let mut all =
        [Phase::Works, Phase::Checks, Phase::Merge, Phase::Limit, Phase::Human, Phase::Silent].map(|p| (p, 0));
    for (issue, from) in from {
        let marks: Vec<spans::Mark> = board.note(&spans::note(issue))?.unwrap_or_default();
        // Без отметок всё время до сих пор сошло бы за работу агента.
        if marks.is_empty() {
            continue;
        }
        let split = spans::split(&marks, &sleeps, from, now);
        let times = [split.works, split.checks, split.merge, split.limit, split.human, split.silent];
        for (sum, time) in all.iter_mut().zip(times) {
            sum.1 += u64::try_from(time.as_secs()).unwrap_or_default();
        }
    }
    Ok(all.into_iter().filter(|(_, secs)| *secs > 0).collect())
}

/// Дата строго ГГГГ-ММ-ДД: `%Y` у jiff берёт и одну–три цифры, и `26-12-24` стал бы 26 годом.
pub fn date(text: &str) -> Option<Date> {
    Date::strptime("%Y-%m-%d", text).ok().filter(|day| day.strftime("%Y-%m-%d").to_string() == text)
}

/// Начало сводки за неделю: вечер семь дней назад.
pub fn week_ago(now: &ZonedDateTime) -> Result<Timestamp> {
    let day = now.date().checked_sub(jiff::Span::new().days(7))?;
    Ok(day.to_datetime(EVENING).to_zoned_datetime(now.time_zone().clone())?.timestamp())
}

/// Начало сводки: `ЧЧ:ММ` — последнее такое время, дата, дата со временем; без него — вчера в 18:00.
pub fn since(text: Option<&str>, now: &ZonedDateTime) -> Result<Timestamp> {
    let zone = now.time_zone().clone();
    let at = |day: DateTime| Ok(day.to_zoned_datetime(zone.clone())?.timestamp());
    let Some(text) = text.map(str::trim) else {
        return at(now.date().yesterday()?.to_datetime(EVENING));
    };
    let start = if let Ok(time) = Time::strptime("%H:%M", text) {
        let today = at(now.date().to_datetime(time))?;
        if today <= now.timestamp() { today } else { at(now.date().yesterday()?.to_datetime(time))? }
    } else if let Ok(day) = DateTime::strptime("%Y-%m-%d %H:%M", text)
        && text.split_once(' ').is_some_and(|(day, _)| date(day).is_some())
    {
        at(day)?
    } else if let Some(day) = date(text) {
        at(day.to_datetime(Time::midnight()))?
    } else {
        bail!("не понять --since «{text}»: нужно 18:00, 2026-12-21 или \"2026-12-21 18:00\"")
    };
    if start > now.timestamp() {
        bail!("--since «{text}» ещё не наступило");
    }
    Ok(start)
}

/// Собирает сводку. `running` — ведёт ли очередь какой-нибудь процесс.
pub fn collect(board: &Board, since: Timestamp, until: Timestamp, running: bool) -> Result<Digest> {
    let title = |id: &str| title(board, id);
    let fresh = |at: Timestamp| since <= at && at <= until;
    let runs = board.runs(Timestamp::UNIX_EPOCH)?;
    let events = board.events(None, u32::MAX)?;

    let mut merged: Vec<Merged> = Vec::new();
    let mut read = Vec::new();
    for e in events.iter().filter(|e| fresh(e.at) && e.text.starts_with(words::DONE)) {
        let Some(id) = &e.issue else { continue };
        // Открытая заново задача влита не раз: важно последнее.
        merged.retain(|m| m.issue != *id);
        let spans: Vec<Span> = board.note(&revert::note(id))?.unwrap_or_default();
        merged.push(Merged {
            issue: id.clone(),
            title: title(id)?,
            at: e.at,
            seconds: summary::time(board, id, &runs, &events)?,
            reverted: !spans.is_empty() && spans.iter().all(|s| s.undone.is_some()),
            lines: None,
        });
    }
    for m in &merged {
        if board.note::<String>(&rate::risk_note(&m.issue))?.is_none_or(|risk| risk == "low") {
            continue;
        }
        let spans: Vec<Span> = board.note(&revert::note(&m.issue))?.unwrap_or_default();
        // Файлы записаны только о последнем слиянии.
        let Some(last) = spans.last().filter(|s| s.undone.is_none()) else { continue };
        read.push(Read {
            issue: m.issue.clone(),
            title: m.title.clone(),
            why: words::RISKY_TASK.into(),
            files: board.touched(&m.issue).iter().filter(|f| study::is_code(f)).map(|f| clean(f)).collect(),
            command: format!("git diff {}..{}", short(&last.from), short(&last.to)),
        });
    }
    for l in board.note::<Vec<Look>>(LOOKS)?.unwrap_or_default().into_iter().filter(|l| fresh(l.at)) {
        let known = |file: &str| read.iter().any(|r: &Read| r.files.iter().any(|f| f == file));
        let places: Vec<&Place> = l.places.iter().filter(|p| !known(ending::file(&p.place))).collect();
        if !places.is_empty() {
            read.push(asked(board, l.name, &places, &l.range)?);
        }
    }
    for l in board.note::<Vec<Look>>(BEYOND)?.unwrap_or_default().into_iter().filter(|l| fresh(l.at)) {
        read.push(asked(board, l.name, &l.places.iter().collect::<Vec<_>>(), &l.range)?);
    }

    let mut accepted = Vec::new();
    for e in events.iter().filter(|e| fresh(e.at)) {
        if let (Some(id), Some(line)) = (&e.issue, e.text.strip_prefix(words::ACCEPTED)) {
            accepted.push(Accepted { issue: id.clone(), title: title(id)?, line: clean(line) });
        }
    }

    let mut landed = Vec::new();
    for l in board.note::<Vec<Landed>>(LANDED)?.unwrap_or_default().into_iter().filter(|l| fresh(l.at)) {
        landed.push(Whole { title: title(&l.name)?, name: l.name, at: l.at, base: l.base });
    }

    let mut held: Vec<Held> = Vec::new();
    for e in events.iter().filter(|e| fresh(e.at)) {
        // Ушла потом сама — уже никого не ждёт.
        held.retain(|h| e.text != words::sent(&h.branch, &h.server));
        if let Some((branch, server, places)) = words::held_branch(&e.text) {
            held.retain(|h| h.branch != branch);
            let command = words::push_yourself(branch, server);
            let places = places.into_iter().map(clean).collect();
            held.push(Held { branch: branch.to_owned(), server: server.to_owned(), places, command });
        }
    }
    // Общей ветки влитой спецификации уже нет: её коммиты ждут в основной.
    held.retain(|h| !landed.iter().any(|l| h.branch == rules::integration_branch(&l.name)));

    let queue = board.queue()?;
    let stuck = stuck(board, queue.as_ref(), running)?;
    let counted = counted(queue.as_ref(), &runs, since, until);
    let spent = spent(board, &counted)?;
    let purposes = purposes(&counted);
    let (places, waited) = timeline(board, queue.as_ref(), &runs, &landed, since, until, running)?;
    let ids: Vec<String> = merged.iter().map(|m| m.issue.clone()).collect();
    let (first, of) = summary::tries(board, &ids)?;
    let first_try = (of > 0).then_some(Tries { first, of });
    let week = week(board, since, until)?;

    let state = match queue {
        None => State::None,
        Some(_) if running => State::Running,
        Some(_) => State::Standing,
    };
    let decided = decided::list(board, since, until)?;
    Ok(Digest {
        since,
        until,
        queue: state,
        merged,
        landed,
        held,
        stuck,
        spent,
        read,
        accepted,
        decided,
        places,
        waited,
        first_try,
        purposes,
        week,
    })
}

/// Отметки с доски в дорожки задач и спецификаций и раскладка их по местам.
fn timeline(
    board: &Board,
    queue: Option<&Queue>,
    runs: &[Run],
    landed: &[Whole],
    since: Timestamp,
    until: Timestamp,
    running: bool,
) -> Result<(Vec<Vec<Stint>>, Vec<Stint>)> {
    let sleeps: Vec<Sleep> = board.note(spans::SLEEPS)?.unwrap_or_default();
    let mut begun: BTreeMap<&str, Timestamp> = BTreeMap::new();
    for r in runs.iter().filter(|r| !r.side()) {
        let first = begun.entry(&r.issue).or_insert(r.started);
        *first = r.started.min(*first);
    }
    let mut tracks = Vec::new();
    for (issue, from) in begun {
        let marks: Vec<spans::Mark> = board.note(&spans::note(issue))?.unwrap_or_default();
        // Как и в разборе времени: без отметок всё сошло бы за работу агента.
        if !marks.is_empty() {
            tracks.push(Track { issue: issue.to_owned(), whole: false, from, marks });
        }
    }
    let mut names: BTreeSet<&str> = runs.iter().filter(|r| r.review()).map(|r| r.issue.as_str()).collect();
    names.extend(landed.iter().map(|l| l.name.as_str()));
    if let Some(Target::Epic(name) | Target::Group(name)) = queue.map(|q| &q.target) {
        names.insert(name);
    }
    for name in names {
        let stages: Vec<StageMark> = board.note(&spans::stages(name))?.unwrap_or_default();
        let Some(&(from, _)) = stages.first() else { continue };
        let marks = stages.iter().map(|&(at, stage)| spans::Mark { at, phase: staged(stage) }).collect();
        tracks.push(Track { issue: name.to_owned(), whole: true, from, marks });
    }
    // Очередь никто не ведёт — начатое до её последней записи на ней и кончается.
    let seen = if running { None } else { board.seen()? };
    let alive = seen.map_or(until, |seen| seen.min(until));
    let (mut places, mut waited) = seats(&tracks, &sleeps, since, until, alive);
    if let Some(q) = queue
        && let Some(landing) = landing(board)?.filter(|l| l.awaits(q))
        && let Some(stood) = board.stood()?
        && stood.max(since) < until
    {
        let (from, to) = (stood.max(since), until);
        waited.push(Stint { issue: landing.name, title: String::new(), whole: true, phase: Phase::Human, from, to });
        waited.sort_by_key(|s| s.from);
    }
    for stint in places.iter_mut().flatten().chain(&mut waited) {
        stint.title = title(board, &stint.issue)?;
    }
    Ok((places, waited))
}

fn staged(stage: Option<Stage>) -> Phase {
    match stage {
        Some(Stage::Review) => Phase::Works,
        Some(Stage::Run) => Phase::Checks,
        Some(Stage::Merge) => Phase::Merge,
        None => Phase::Closed,
    }
}

/// Раскладывает дорожки по местам очереди и отдельно ожидание человека, без сна компьютера. Номера
/// мест доска не хранит: отрезок без перерыва занимает первое свободное. Последняя отметка дорожки
/// тянется до `alive`, пока очередь вели, а ожидание человека — до `until`.
pub fn seats(
    tracks: &[Track],
    sleeps: &[Sleep],
    since: Timestamp,
    until: Timestamp,
    alive: Timestamp,
) -> (Vec<Vec<Stint>>, Vec<Stint>) {
    let mut sleeps = sleeps.to_vec();
    sleeps.sort();
    let (mut blocks, mut waited) = (Vec::new(), Vec::new());
    for track in tracks {
        let mut block: Vec<Stint> = Vec::new();
        let (mut at, mut phase) = (track.from, Phase::Works);
        let open = track.marks.last().map(|m| m.phase);
        let end = if open == Some(Phase::Human) { until } else { alive };
        let ends = track.marks.iter().map(|m| (m.at, m.phase)).chain([(end, Phase::Closed)]);
        for (next, then) in ends {
            let next = next.clamp(at, until.max(at));
            let phase_now = if phase == Phase::Accept { Phase::Checks } else { phase };
            let cut = awake(&sleeps, at.max(since), next.min(until));
            let stints = cut.into_iter().map(|(from, to)| Stint {
                issue: track.issue.clone(),
                title: String::new(),
                whole: track.whole,
                phase: phase_now,
                from,
                to,
            });
            match phase_now {
                Phase::Closed => {}
                Phase::Human => waited.extend(stints),
                _ => stints.for_each(|stint| match block.last_mut() {
                    // До первой отметки агент тоже работает: один отрезок, а не два.
                    Some(last) if last.phase == stint.phase && last.to == stint.from => last.to = stint.to,
                    _ => block.push(stint),
                }),
            }
            if matches!(phase_now, Phase::Closed | Phase::Human) && !block.is_empty() {
                blocks.push(std::mem::take(&mut block));
            }
            (at, phase) = (next, then);
        }
        if !block.is_empty() {
            blocks.push(block);
        }
    }
    blocks.sort_by_key(|b| b[0].from);
    let mut places: Vec<Vec<Stint>> = Vec::new();
    for block in blocks {
        match places.iter_mut().find(|p| p.last().is_some_and(|last| last.to <= block[0].from)) {
            Some(place) => place.extend(block),
            None => places.push(block),
        }
    }
    waited.sort_by_key(|s| s.from);
    (places, waited)
}

/// Куски отрезка, когда компьютер не спал. `sleeps` упорядочены.
fn awake(sleeps: &[Sleep], from: Timestamp, to: Timestamp) -> Vec<(Timestamp, Timestamp)> {
    let (mut at, mut all) = (from, Vec::new());
    for &(start, end) in sleeps {
        if start > at && start < to {
            all.push((at, start));
        }
        if start < to {
            at = at.max(end);
        }
    }
    if at < to {
        all.push((at, to));
    }
    all
}

fn purposes(runs: &[&Run]) -> Vec<Share> {
    let mut tokens: BTreeMap<Purpose, u64> = BTreeMap::new();
    for (purpose, spent) in runs.iter().flat_map(|r| &r.total.study.purposes) {
        *tokens.entry(*purpose).or_default() += spent.tokens;
    }
    let sum: u64 = tokens.values().sum();
    let share = |(purpose, tokens): (Purpose, u64)| Share { purpose, tokens, permille: tokens * 1000 / sum };
    let mut all: Vec<Share> = tokens.into_iter().filter(|(_, n)| *n > 0).map(share).collect();
    all.sort_by_key(|s| std::cmp::Reverse(s.tokens));
    all
}

/// Запоминает показание недельного лимита аккаунта: `/usage` отдаёт только нынешнее.
pub fn week_read(board: &Board, at: Timestamp, account: &str, limits: &Limits) -> Result<()> {
    let week = limits.0.iter().find(|w| w.span == pace::Span::Week && w.model.is_none());
    let Some(used) = week.map(|w| w.used.round() as u32) else { return Ok(()) };
    let mut all: Vec<Reading> = board.note(WEEK)?.unwrap_or_default();
    match all.last_mut() {
        // Старое показание берут и из файла настроек: оно не должно отмотать время назад.
        Some(last) if at < last.to => return Ok(()),
        Some(last) if last.account == account && last.used == used => last.to = at,
        _ => all.push(Reading { from: at, to: at, account: account.to_owned(), used }),
    }
    let old = all.len().saturating_sub(READINGS);
    board.put(WEEK, &all.split_off(old))
}

/// Конец — последнее показание за срок; начало — того же аккаунта: свежее на начало срока или первое в нём.
fn week(board: &Board, since: Timestamp, until: Timestamp) -> Result<Option<Week>> {
    let all: Vec<Reading> = board.note(WEEK)?.unwrap_or_default();
    let inside = |r: &&Reading| r.from <= until && r.to >= since;
    let Some(end) = all.iter().rfind(inside) else { return Ok(None) };
    let own = || all.iter().filter(|r| r.account == end.account);
    let before = own().rfind(|r| r.from <= since && since.duration_since(r.to) <= pace::STALE);
    let start = before.or_else(|| own().find(inside)).unwrap_or(end);
    Ok(Some(Week { from: start.used, to: end.used }))
}

/// Строки влитых задач одним вызовом git. Не вышло — строк нет: сводка от этого не падает.
pub fn lines(board: &Board, work: &Work, merged: &mut [Merged]) -> Result<()> {
    let mut last = Vec::new();
    for (i, one) in merged.iter().enumerate() {
        let spans: Vec<Span> = board.note(&revert::note(&one.issue))?.unwrap_or_default();
        if let Some(span) = spans.into_iter().last() {
            last.push((i, span));
        }
    }
    if last.is_empty() {
        return Ok(());
    }
    // Пара «коммит и его родитель»: разница всего слияния. Коммит без изменений git в ответе не называет.
    let input: String = last.iter().map(|(_, s)| format!("{} {}\n", s.to, s.from)).collect();
    let Ok(out) = work.feed(&["diff-tree", "--stdin", "-r", "--numstat", "--always"], input) else { return Ok(()) };
    let mut now = None;
    for line in String::from_utf8_lossy(&out).lines() {
        let mut parts = line.split('\t');
        let (first, removed) = (parts.next().unwrap_or_default(), parts.next());
        match removed {
            None => {
                now = last.iter().find(|(_, s)| s.to == first).map(|(i, _)| *i);
                if let Some(i) = now {
                    merged[i].lines = Some(Lines { added: 0, removed: 0 });
                }
            }
            // У двоичного файла вместо чисел «-».
            Some(removed) => {
                if let Some(lines) = now.and_then(|i| merged[i].lines.as_mut()) {
                    lines.added += first.parse().unwrap_or(0);
                    lines.removed += removed.parse().unwrap_or(0);
                }
            }
        }
    }
    Ok(())
}

/// Просьба прочесть эти места работы `name`.
fn asked(board: &Board, name: String, places: &[&Place], range: &Range) -> Result<Read> {
    let mut files: Vec<String> = places.iter().map(|p| clean(ending::file(&p.place))).collect();
    files.dedup();
    let mut why: Vec<String> = places.iter().map(|p| clean(&p.why)).collect();
    why.dedup();
    let quoted: Vec<String> = files.iter().map(|f| quote(f)).collect();
    Ok(Read {
        title: title(board, &name)?,
        issue: name,
        why: why.join("; "),
        command: format!("git diff {}..{} -- {}", short(&range.0), short(&range.1), quoted.join(" ")),
        files,
    })
}

pub(crate) fn title(board: &Board, id: &str) -> Result<String> {
    Ok(clean(&board.note::<String>(&title_note(id))?.unwrap_or_default()))
}

/// Что стоит сейчас, даже если встало раньше начала сводки.
fn stuck(board: &Board, queue: Option<&Queue>, running: bool) -> Result<Vec<Stuck>> {
    let mut stuck = Vec::new();
    if let Some(q) = queue {
        for p in &q.parked {
            stuck.push(Stuck {
                issue: Some(p.issue.clone()),
                title: title(board, &p.issue)?,
                why: clean(&words::trouble(&p.why)),
                command: words::back(p),
            });
        }
        let stands = match &q.pause {
            Some(why) => Some((words::stands(why), words::go_on(why))),
            None if !running => Some((words::NOBODY.to_owned(), "bdvr resume".to_owned())),
            None => None,
        };
        if let Some((why, command)) = stands {
            stuck.push(Stuck { issue: None, title: String::new(), why: clean(&why), command: Some(command) });
        }
    }
    Ok(stuck)
}

/// Сессии, которые считаются в этот срок.
fn counted<'a>(queue: Option<&Queue>, runs: &'a [Run], since: Timestamp, until: Timestamp) -> Vec<&'a Run> {
    let fresh = |at: Timestamp| since <= at && at <= until;
    // Доска знает итог сессии, а не каждого часа: начатая раньше, но шедшая в этот срок — целиком.
    let going = |r: &Run| {
        let jobs = queue.iter().flat_map(|q| &q.jobs);
        r.ended.is_none() && jobs.into_iter().any(|j| j.session.as_ref() == Some(&r.session))
    };
    let counts = |r: &&Run| r.started <= until && (r.started >= since || r.ended.is_some_and(fresh) || going(r));
    runs.iter().filter(counts).collect()
}

fn spent(board: &Board, runs: &[&Run]) -> Result<Spent> {
    let mut spent = Spent::default();
    for r in runs {
        let (tokens, micros) = (r.total.spend.tokens(), r.total.spend.micros);
        spent.tokens += tokens;
        spent.micros += micros;
        if r.review() {
            spent.review += tokens;
        } else if r.rating() {
            spent.rating += tokens;
        } else if r.planning() {
            spent.plans += tokens;
        }
        if r.issue.is_empty() {
            continue;
        }
        match spent.tasks.iter_mut().find(|t| t.issue == r.issue) {
            Some(t) => {
                t.tokens += tokens;
                t.micros += micros;
            }
            None => spent.tasks.push(Cost { issue: r.issue.clone(), title: title(board, &r.issue)?, tokens, micros }),
        }
    }
    spent.tasks.sort_by_key(|t| std::cmp::Reverse(t.tokens));
    Ok(spent)
}

impl Digest {
    /// За это время ничего не было, и сейчас ничего не ждёт.
    pub fn quiet(&self) -> bool {
        self.merged.is_empty()
            && self.landed.is_empty()
            && self.held.is_empty()
            && self.stuck.is_empty()
            && self.read.is_empty()
            && self.accepted.is_empty()
            && self.decided.is_empty()
            && self.spent.tokens == 0
            && self.spent.micros == 0
    }

    /// Было ли что-нибудь за это время. Застрявшее раньше не в счёт: иначе одна забытая задача звала бы каждое
    /// утро; `stuck` — сколько застряло за это время.
    pub fn eventful(&self, stuck: usize) -> bool {
        stuck > 0 || !Self { stuck: Vec::new(), ..self.clone() }.quiet()
    }

    pub fn json(&self) -> Result<String> {
        serde_json::to_string_pretty(self).context("сводка не записалась")
    }
}

/// Одна строка без управляющих знаков: название или ответ агента не должны менять вид терминала.
pub(crate) fn clean(text: &str) -> String {
    let one = words::line(text);
    one.chars().filter(|c| !c.is_control()).collect()
}

fn short(commit: &str) -> &str {
    commit.get(..12).unwrap_or(commit)
}

/// Имя файла для команды оболочки.
pub(crate) fn quote(file: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "/._-+@".contains(c);
    if !file.starts_with('-') && file.chars().all(plain) {
        return file.to_owned();
    }
    format!("'{}'", file.replace('\'', r"'\''"))
}
