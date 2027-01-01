//! Сводка за ночь: что влито, что застряло, сколько ушло токенов и какой код прочесть человеку.
//! Всё берётся с доски, и не из очереди, где можно: после «всё сделано» доска её забывает.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use jiff::civil::{Date, DateTime, Time};
use jiff::{Timestamp, ZonedDateTime};
use serde::{Deserialize, Serialize};

use crate::board::{Board, Run};
use crate::decided::{self, Shown};
use crate::ending;
use crate::engine::{Pause, Queue};
use crate::forest::Target;
use crate::revert::{self, Span};
use crate::review::Place;
use crate::rules;
use crate::spans::{self, Phase, Sleep};
use crate::work::Range;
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

fn title_note(issue: &str) -> String {
    format!("title {issue}")
}

/// Название задачи: трекер сводка не спрашивает.
pub fn titled(board: &Board, issue: &str, title: &str) -> Result<()> {
    board.put(&title_note(issue), &title)
}

/// Форма `bdvr digest --json`: описана в `docs/screen.md`, её читает бот.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Accepted {
    pub issue: String,
    pub title: String,
    pub line: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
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
    let spent = spent(board, queue.as_ref(), &runs, since, until)?;

    let state = match queue {
        None => State::None,
        Some(_) if running => State::Running,
        Some(_) => State::Standing,
    };
    let decided = decided::list(board, since, until)?;
    Ok(Digest { since, until, queue: state, merged, landed, held, stuck, spent, read, accepted, decided })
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

fn spent(board: &Board, queue: Option<&Queue>, runs: &[Run], since: Timestamp, until: Timestamp) -> Result<Spent> {
    let fresh = |at: Timestamp| since <= at && at <= until;
    // Доска знает итог сессии, а не каждого часа: начатая раньше, но шедшая в этот срок — целиком.
    let going = |r: &Run| {
        let jobs = queue.iter().flat_map(|q| &q.jobs);
        r.ended.is_none() && jobs.into_iter().any(|j| j.session.as_ref() == Some(&r.session))
    };
    let mut spent = Spent::default();
    for r in
        runs.iter().filter(|r| r.started <= until && (r.started >= since || r.ended.is_some_and(fresh) || going(r)))
    {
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
