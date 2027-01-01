//! Конец спецификации или группы, когда все её задачи влиты в общую ветку: свежая `develop`, одно
//! ревью на всё сразу, полный прогон и слияние. Каждую задачу до этого проверял только скрипт.
//! Всё идёт в отдельной папке, чтобы не мешать человеку.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::accept::{self, Check, Prints};
use crate::board::Flaky;
use crate::config::{self, Personal, Stamp};
use crate::decided::Case;
use crate::digest;
use crate::environ;
use crate::finish::{self, Accepted, Accepting, CHECK, CHECK_TAIL, Flaw, Outside, Proof};
use crate::flow::{Flow, Land, Push};
use crate::model::Issue;
use crate::pace;
use crate::proc::{self, Cmd};
use crate::remote::{self, Beside, Fate, Remote, Request, Sent};
use crate::review::{self, Blind, Finding, Look, Place, Rules};
use crate::rules;
use crate::spans::Stage;
use crate::words;
use crate::work::{Range, Tips, Work};

/// Полный прогон проекта: его пишет человек. Нет его — целое проверяет `CHECK`.
pub const SCRIPT: &str = ".bdvr/final";

/// Через сколько минут повторять ревью, которому помешали сеть или сервер; дальше — как последнее.
const AGAIN: [i64; 4] = [1, 5, 15, 30];

/// Начало отметки о приёмочных проверках: по нему `settled` отличает её от отметки настроек git.
const LATER_MARK: &str = "отложенные ";

/// Память о ревью в папке журналов.
const MEMORY: &str = "review.json";

/// До какого круга человек продлил ревью. Отдельно от памяти: ту в это время может переписывать идущее ревью.
const GIVEN: &str = "review-rounds";

/// Чем кончилось.
#[derive(Debug, PartialEq, Eq)]
pub enum Whole {
    /// Проверено, просмотрено и, если у общей ветки есть основная, влито в неё.
    Passed,
    /// Полный прогон не прошёл.
    Failed { code: i32 },
    /// Отложенные приёмочные проверки не прошли: ID задачи и что в ней не работает, с выводом.
    Missing { tasks: Vec<(String, String)> },
    /// Сломана сама приёмочная проверка.
    Broken { what: String },
    /// Не уложился в срок.
    Late { minutes: u32 },
    /// Уже показанное человеку сменилось, пока шёл прогон: нужен новый.
    Moved,
    /// Общая ветка не сливается с основной.
    Conflict { base: String, files: String },
    /// Ревью нашло дефекты; `last` — кругов больше не будет, дальше решает человек. Мелких тогда здесь нет:
    /// они уже отложены.
    Defects { findings: Vec<Finding>, last: bool },
    /// Ревью не состоялось.
    Blind(Blind),
    /// Перед слиянием эти места читает человек; `code` — каков в них код. Показал их — запомни
    /// через `shown`: очередь продолжат, значит, человек согласен.
    Read { places: Vec<Place>, code: String, range: Range },
    /// Хуки, настройки git, личный файл или отложенные приёмочные проверки не те, с которыми
    /// согласился человек; `mark` — каковы они теперь.
    /// Показал их — запомни через `settled`, как и места для чтения.
    Git { what: String, mark: String },
    /// Проверено, а вливает человек или сервер (`git.land`): что ему сделать. Показал — запомни через `hand`: очередь
    /// продолжат, значит, он посмотрел.
    Own { what: String, handed: Handed },
    /// Влито в `from`, а в `to`, куда срочное исправление нужно тоже, — нет.
    Half { from: String, to: String, why: String },
}

/// Готовое, которое отдали человеку.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handed {
    /// `Ending::queue` и `Ending::merged` на тот миг: с другими человек видел уже не это.
    queue: Timestamp,
    merged: Vec<String>,
    /// Основная ветка и общая.
    range: Range,
    /// Что вышло с pull request; `None` — его не просили или он уже кончился.
    request: Option<Request>,
    /// Вершина общей ветки на сервере, о которой сказано уже после показа: на неё согласие и есть.
    there: Option<String>,
    /// Вершина основной ветки, с которой готовое не слилось: не приняли ли его на сервере, человека уже спросили.
    asked: Option<String>,
}

impl Handed {
    /// Основная ветка и общая, как их отдали человеку.
    pub fn range(&self) -> &Range {
        &self.range
    }

    /// Это первый показ готового, а не новость о том, что человек уже смотрел.
    pub fn is_first(&self) -> bool {
        self.there.is_none()
    }
}

/// Настройки, с которыми согласился человек, какие они сейчас.
struct Agreed {
    git: Option<Prints>,
    person: Option<Stamp>,
}

/// Спецификация или группа, все задачи которой влиты.
#[derive(Debug, Clone)]
pub struct Ending {
    pub work: Work,
    /// ID эпика или имя группы.
    pub name: String,
    /// Сам эпик; у группы его нет.
    pub spec: Option<Issue>,
    /// Нужен ли полный прогон: эпику всегда, группе — с `queue.land_groups`.
    pub full: bool,
    /// Сделанные задачи.
    pub tasks: Vec<Issue>,
    /// Что в рискованных задачах прочесть человеку.
    pub risky: Vec<Place>,
    /// Что в задачах убрано и изменено без человека (`queue.accept_changes`): это проверяет ревью.
    pub accepted: Vec<(String, String)>,
    /// Какие файлы задач очередь слила с чужими правками и проверила сама: как `accepted`.
    pub overlapped: Vec<(String, String)>,
    /// `queue.accept_changes`: рискованные места только называются, слияние их не ждёт.
    pub accept_changes: bool,
    /// Порядок веток: кто вливает готовое и что уходит на сервер.
    pub flow: Flow,
    /// Когда начата очередь: согласие, данное прежней, на новую не переходит.
    pub queue: Timestamp,
    /// Коммиты, которыми очередь вливала задачи: добавился новый — человек видел уже не всё.
    pub merged: Vec<String>,
    /// Куда ещё влить то, что вливается в ветку выпусков: срочное исправление нужно и в рабочей.
    pub also: Option<String>,
    /// Человек велел обойтись без ревью.
    pub unseen: bool,
    /// Личный файл настроек, с которым согласился человек: без ревью сверка тоже нужна.
    pub person: Option<Personal>,
    pub review: Rules,
    /// `checks.final_minutes`: срок полного прогона.
    pub minutes: u32,
    /// `queue.remerges`: сколько раз начинать заново, если ветку сдвинули, пока шли прогон и ревью.
    pub remerges: u32,
    /// Задачи, чьи приёмочные проверки отложены (`session.tests: later`), и отпечатки этих проверок.
    pub later: Vec<(String, Prints)>,
    /// Папка приёмочных проверок всех проектов.
    pub accept: PathBuf,
    /// `checks.accept_minutes`: срок одной приёмочной проверки.
    pub accept_limit: Duration,
    /// Папка журналов прогона и памяти о ревью.
    pub logs: PathBuf,
    /// Очередь забывают: прогон убирает за собой и кончается.
    pub stop: Arc<AtomicBool>,
}

/// Что ревью уже видело и сказало.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Past {
    /// Сколько кругов было за всю работу: продолжение очереди счёт не обнуляет.
    rounds: u32,
    /// Последний просмотренный коммит.
    commit: Option<String>,
    tasks: BTreeSet<String>,
    /// Ещё не исправленное.
    findings: Vec<Finding>,
    /// Замечания каждого круга по порядку, `findings` — последним.
    all: Vec<Vec<Finding>>,
    /// Мелкие замечания последних кругов, ставшие отложенными задачами.
    put_off: Vec<Finding>,
    /// Что советовали прочитать человеку.
    read: Vec<Place>,
    /// Какое содержимое рискованных мест человеку уже показали.
    shown: Option<String>,
    /// Какие настройки git ему уже показали.
    git: Option<String>,
    /// Какой личный файл настроек: своим полем, иначе согласия затирали бы друг друга.
    person: Option<String>,
    /// Какие приёмочные проверки.
    checks: Option<String>,
    /// Принятое без человека, что ревью уже проверило.
    accepted: BTreeSet<String>,
    /// Совпавшие файлы, что ревью уже видело.
    overlapped: BTreeSet<String>,
    handed: Option<Handed>,
    /// Коммит, которым кончилось принятое сервером. Тот же, что в `handed`, — всё отданное принято и записано.
    taken: Option<String>,
    /// Что вливается в основную ветку сейчас: записать это после обрыва могли и не успеть.
    going: Option<Range>,
    /// Вершина общей ветки, о слиянии которой записано: о ней второй раз не пишут.
    landed: Option<String>,
    /// Что прошло последним: код, который человеку уже показали, при продолжении заново не проверяют.
    passed: Vec<Proof>,
}

impl Handed {
    /// Адрес открытого pull request.
    fn url(&self) -> Option<&str> {
        match &self.request {
            Some(Request::Open(url)) => Some(url),
            _ => None,
        }
    }
}

impl Past {
    /// Круги, кроме того, чьи замечания ещё исправляют; последний без замечаний прежних не прячет.
    fn before(&self) -> &[Vec<Finding>] {
        &self.all[..self.all.len().saturating_sub(usize::from(!self.findings.is_empty()))]
    }
}

/// Запись доски: что в задаче принято без человека.
pub fn accepted_note(issue: &str) -> String {
    format!("accepted {issue}")
}

/// Запись доски: какие файлы задачи слиты с чужими правками без её агента.
pub fn overlap_note(issue: &str) -> String {
    format!("overlap {issue}")
}

/// Чего ревью ещё не видело: под чем запомнить и сами строки. Коммит в отметке нужен задаче,
/// открытой заново: та же строка от неё — уже другое изменение.
fn fresh(all: &[(String, String)], seen: &BTreeSet<String>) -> (Vec<String>, Vec<String>) {
    let new = all.iter().map(|(at, line)| (format!("{at} {line}"), line));
    let (marks, mut lines): (Vec<_>, Vec<_>) =
        new.filter(|(mark, _)| !seen.contains(mark)).map(|(mark, line)| (mark, line.clone())).unzip();
    lines.sort();
    lines.dedup();
    (marks, lines)
}

/// Отложенные приёмочные проверки, какие они сейчас.
struct Later {
    /// Задача и её проверки; задач без проверок здесь нет.
    checks: Vec<(String, Vec<Check>)>,
    mark: String,
}

/// Что делать с ревью.
enum Due {
    /// Всё видели, замечаний не осталось — или смотреть не велено.
    Nothing,
    /// Замечания прежние: с тех пор ничего не сделано, и платить за тот же ответ незачем.
    Same(Vec<Finding>),
    /// Кругов больше нет, а замечания остались: дальше решает человек.
    Spent(Vec<Finding>),
    Look(String),
}

impl Ending {
    pub fn run(&self, out: &dyn Outside) -> Result<Whole> {
        // Прогон, брошенный убитой очередью, ещё идёт в папке, которую lay сейчас уберёт.
        if self.end_orphan()? {
            out.say("остановлен полный прогон, оставшийся от прежней очереди");
        }
        // Флаг человек набрал сам, а о настройке мог забыть: молчание походило бы на ревью без замечаний.
        if !self.unseen && !self.review.enabled {
            out.say(words::REVIEW_OFF);
        }
        // Ревью выключили уже после приёма: сливать молча то, что никто не смотрел, нельзя.
        if self.unseen || !self.review.enabled {
            let (_, left) = fresh(&self.accepted, &self.past().accepted);
            if !left.is_empty() {
                out.say(&words::accepted_unseen(&left));
            }
        }
        // До прогона и ревью: они стоят времени и денег, а слияние всё равно не состоится.
        let now = match self.untouched(out) {
            Ok(now) => now,
            Err(flaw) => return stopped(flaw),
        };
        // Дальше — с только что согласованным: иначе эти фильтры молчали бы в прогоне и слиянии.
        let work = Work { agreed: now.git.map(Arc::new), ..self.work.clone() };
        let person = self.person.as_ref().zip(now.person);
        let person = person.map(|(p, sealed)| Personal { path: p.path.clone(), sealed, loaded: Vec::new() });
        let this = Self { work, person, ..self.clone() };
        let whole = this.whole(out);
        out.stage(None);
        let whole = whole?;
        if whole != Whole::Passed {
            return Ok(whole);
        }
        if let Err(e) = this.clear(out) {
            out.say(&words::left_there(&self.work.into, "сервере", &format!("{e:#}")));
        }
        if let (Some(from), Some(to)) = (&self.work.base, &self.also) {
            // На чём бы ни споткнулся перенос, исправление уже в ветке выпусков: сказать надо и об этом.
            if let Err(why) = this.carry((from, to), &|_| false, out).unwrap_or_else(|e| Err(format!("{e:#}"))) {
                return Ok(Whole::Half { from: from.clone(), to: to.clone(), why });
            }
            out.say(&words::urgent_landed(from, to));
        }
        Ok(Whole::Passed)
    }

    /// Перенос веток сам по себе, без спецификации: `carry` возьмёт отсюда, чем проверять и что отправлять. `name` — чей
    /// он: по нему называется папка прогона.
    pub fn bare(name: String, work: Work, flow: Flow, minutes: u32, logs: PathBuf) -> Self {
        Self {
            work,
            name,
            spec: None,
            full: true,
            tasks: Vec::new(),
            risky: Vec::new(),
            accepted: Vec::new(),
            overlapped: Vec::new(),
            accept_changes: false,
            flow,
            queue: Timestamp::UNIX_EPOCH,
            merged: Vec::new(),
            also: None,
            unseen: true,
            person: None,
            review: Rules::default(),
            minutes,
            remerges: crate::engine::MAX_REMERGES,
            later: Vec::new(),
            accept: PathBuf::new(),
            accept_limit: Duration::ZERO,
            logs,
            stop: Arc::default(),
        }
    }

    /// Вливает ветку `from` в `to` целиком: полный прогон и слияние, без задач и ревью — их ветка прошла раньше.
    /// `checked` — проверен ли уже этот коммит `to`: того, что слили руками, не проверял никто. Ошибка внутри — почему
    /// не вышло; ветки тогда на месте.
    pub fn carry(
        &self,
        (from, to): (&str, &str),
        checked: &dyn Fn(&str) -> bool,
        out: &dyn Outside,
    ) -> Result<Result<(), String>> {
        let work = Work { into: from.to_owned(), base: Some(to.to_owned()), ..self.work.clone() };
        // С именем того, кто переносит: у очереди и у выпуска версии прогоны идут в разных папках.
        let name = format!("{}-{from}-{to}", self.name);
        let logs = self.logs.join(rules::task_branch(&name));
        let flow = Flow { land: Land::Auto, ..self.flow.clone() };
        let (stop, person) = (self.stop.clone(), self.person.clone());
        let remerges = self.remerges;
        let plain = Self { stop, person, remerges, ..Self::bare(name, work, flow, self.minutes, logs) };
        if let Some(whole) = plain.gather(out)? {
            return Ok(Err(plain.failed(whole)));
        }
        if !plain.work.spent(&plain.work.tip()?)? {
            // Прогон, брошенный прерванным переносом, ещё идёт в папке, которую lay сейчас уберёт.
            plain.end_orphan()?;
            out.say(&words::carrying(from, to));
            return Ok(match plain.whole(out)? {
                Whole::Passed => Ok(()),
                other => Err(plain.failed(other)),
            });
        }
        let now = plain.work.commit(to)?;
        if checked(&now) {
            return Ok(Ok(()));
        }
        if let Err(why) = plain.verify(&now, plain.workbench(), out)? {
            return Ok(Err(why));
        }
        if self.flow.push != Push::None && plain.deliver(&now, to, out)? == Sent::Behind {
            out.say(&words::behind(to));
        }
        Ok(Ok(()))
    }

    /// Отправляет ветку, куда вливается готовое, и говорит, что вышло. Нашёлся ключ — зовёт человека: работа вольётся
    /// здесь и без отправки, но сама уже не уйдёт.
    fn deliver(&self, commit: &str, branch: &str, out: &dyn Outside) -> Result<Sent> {
        let sent = remote::deliver(&self.work, &self.flow, commit, branch, &|text| out.say(text))?;
        if let Sent::Held(found) = &sent {
            out.call(&words::held_call(branch, found));
        }
        Ok(sent)
    }

    /// Полный прогон на вершине основной ветки, ничего не вливая. Ошибка внутри — почему он не прошёл; `mend` — ветка,
    /// где это поправить.
    pub fn verify(&self, commit: &str, mend: &str, out: &dyn Outside) -> Result<Result<(), String>> {
        self.end_orphan()?;
        let whole = self.judge(&Tips { task: commit.to_owned(), into: commit.to_owned() }, out)?;
        let base = self.work.base.as_deref().unwrap_or_default();
        Ok(match whole {
            // Прогон выполнял код проекта, а дальше ветку отправят: адрес сервера — тоже настройка git.
            None => self.untouched(out).map(drop).map_err(|flaw| words::flaw(&flaw)),
            Some(Whole::Failed { code }) => Err(words::unfit(base, mend, code, &self.log().display().to_string())),
            Some(other) => Err(self.failed(other)),
        })
    }

    fn end_orphan(&self) -> Result<bool> {
        proc::end_orphan(&self.log(), &self.script().display().to_string())
    }

    /// Из двух переносимых веток та, где человек сводит и чинит: непроверенного в ветке выпусков быть не должно.
    fn workbench(&self) -> &str {
        let to = self.work.base.as_deref().unwrap_or_default();
        if self.flow.release.as_deref() == Some(to) { &self.work.into } else { to }
    }

    /// Почему ветка не перенесена, словами для человека.
    fn failed(&self, whole: Whole) -> String {
        let (from, to) = (self.work.into.as_str(), self.work.base.as_deref().unwrap_or_default());
        let log = self.log().display().to_string();
        match whole {
            Whole::Conflict { files, .. } => words::carry_conflict((from, to), self.workbench(), &files),
            Whole::Failed { code } => words::carry_failed((from, to), self.workbench(), code, &log),
            Whole::Late { minutes } => format!("{}. Вывод: {log}", words::late(minutes, "checks.final_minutes")),
            Whole::Git { what, .. } => what,
            other => format!("{other:?}"),
        }
    }

    /// Перенос ветки, а не конец спецификации: ни задач, ни того, кому их показывать.
    fn is_bare(&self) -> bool {
        self.tasks.is_empty()
    }

    /// Вершина общей ветки. Человек мог влить готовое сам и удалить её — тогда та, что ему отдали, а не отдавали —
    /// последняя, которую оставила очередь.
    fn tip(&self) -> Result<String> {
        let (into, base) = (&self.work.into, self.work.base.as_deref());
        if self.work.has(into).unwrap_or(true) {
            return self.work.tip();
        }
        let last = match self.past().handed {
            Some(handed) => vec![handed.range.1],
            None => self.work.latest(&self.merged)?,
        };
        for one in &last {
            let landed = base.is_some() && self.work.spent(one)?;
            ensure!(landed, words::shared_gone(into, base, one));
        }
        last.into_iter().next().map_or_else(|| self.work.tip(), Ok)
    }

    /// Забирает с сервера чужое: принятый pull request, новое в основной ветке и то, что в общую добавили с другого
    /// компьютера. `Some` — дальше без человека или агента нельзя. Сервер молчит — вливается то, что есть: о
    /// неотправленном скажет отправка.
    fn gather(&self, out: &dyn Outside) -> Result<Option<Whole>> {
        let Some(base) = self.work.base.as_deref().filter(|_| self.flow.online()) else { return Ok(None) };
        let Some(remote) = Remote::of(&self.work)? else { return Ok(None) };
        // Проверки выполняли код задач, а адрес сервера — тоже настройка git.
        if let Err(flaw) = self.untouched(out) {
            return stopped(flaw).map(Some);
        }
        let (into, server) = (self.work.into.as_str(), remote.name.as_str());
        let given = self.past().handed.filter(|_| self.flow.land == Land::Pr);
        let there = match remote.fetch(&[into, base]) {
            Ok(there) => there,
            Err(e) => {
                let why = format!("{e:#}");
                // Отданное принимает сервер: без его ответа прогон проверил бы то, что уже проверено.
                if let Some(handed) = given.filter(|_| self.seen()) {
                    return Ok(Some(Whole::Own { what: words::server_needed(server, &why), handed }));
                }
                out.say(&words::server_silent(server, &why));
                return Ok(None);
            }
        };
        if let Some(handed) = given.filter(|_| !self.work.has(into).unwrap_or(true)) {
            // Приняв pull request, ветку часто удаляют и здесь, а сверять его дальше не с чем.
            self.work.begin(into, &handed.range.1)?;
        }
        let sure = || self.untouched(out).map(drop);
        // Две одноимённые ветки у переноса сливать некому: своей работы, где это проверили бы, у него нет.
        let both = [base, into];
        for &branch in if self.is_bare() { &both[..] } else { &both[..1] } {
            let Some(tip) = there.get(branch) else { continue };
            match self.work.refresh(branch, tip, &sure) {
                Ok(Some(range)) => out.say(&words::refreshed(branch, server, &range)),
                Ok(None) => {}
                Err(flaw) => return halted(flaw, branch).map(Some),
            }
            let same = !self.is_bare() || self.work.holds(tip, &self.work.commit(branch)?)?;
            ensure!(same, words::parted(branch, server));
        }
        if self.is_bare() {
            return Ok(None);
        }
        if let Some(whole) = self.answered(&remote, &there, out)? {
            return Ok(Some(whole));
        }
        if let Some(whole) = self.others(&remote, there.get(into), out)? {
            return Ok(Some(whole));
        }
        let Some(tip) = there.get(base) else { return Ok(None) };
        if self.work.holds(tip, &self.work.commit(base)?)? {
            return Ok(None);
        }
        // Основная разошлась со своей копией на сервере: сойдутся они в общей ветке, и слитое проверит этот же прогон.
        ensure!(self.work.has(into)?, words::parted(base, server));
        self.take(tip, &format!("{server}/{base}"), out)
    }

    /// Добавляет в общую ветку коммит с сервера; `Some` — не вышло.
    fn take(&self, tip: &str, from: &str, out: &dyn Outside) -> Result<Option<Whole>> {
        let into = self.work.into.as_str();
        match self.work.take(tip, from, &|| self.untouched(out).map(drop)) {
            Ok(Ok(range)) => {
                range.iter().for_each(|range| out.say(&words::brought(into, from, range)));
                Ok(None)
            }
            Ok(Err(files)) => Ok(Some(Whole::Conflict { base: from.to_owned(), files })),
            Err(flaw) => halted(flaw, into).map(Some),
        }
    }

    /// Что в общую ветку на сервере добавили другие; `there` — её вершина там.
    fn others(&self, remote: &Remote, there: Option<&String>, out: &dyn Outside) -> Result<Option<Whole>> {
        let (into, server) = (self.work.into.as_str(), remote.name.as_str());
        let Some(tip) = there else {
            // Ветки там больше нет: память о ней не дала бы отправить её заново.
            return remote.forget(into).map(|()| None);
        };
        // Учтённое раньше не берут, даже если здесь этих коммитов уже нет: ветку переписал сам человек.
        if remote.seen(into)?.as_ref() == Some(tip) || !self.work.has(into)? {
            return Ok(None);
        }
        match remote.beside(into, tip, &self.work.tip()?)? {
            Beside::Apart => bail!(words::rewritten_apart(into, server)),
            Beside::More if !self.work.holds(tip, &self.work.commit(&self.base()?)?)? => {}
            Beside::More | Beside::Held => return remote.count(into, tip).map(|()| None),
        }
        let from = format!("{server}/{into}");
        // Человек согласился влить то, что видел, а это пришло после показа.
        let handed = self.past().handed.filter(|_| self.flow.land == Land::Ask && self.seen());
        if let Some(handed) = handed.filter(|handed| handed.there.as_ref() != Some(tip)) {
            let handed = Handed { there: Some(tip.clone()), ..handed };
            return Ok(Some(Whole::Own { what: words::own_more(into, &from), handed }));
        }
        let whole = self.take(tip, &from, out)?;
        if self.work.holds(tip, &self.work.tip()?)? {
            remote.count(into, tip)?;
        }
        Ok(whole)
    }

    /// Что стало с готовым, которое отдали серверу. Принятое одним общим коммитом да ещё с правками человека по коду
    /// веток выглядит конфликтом, и агент стал бы его разбирать. `there` — вершины веток на сервере.
    fn answered(&self, remote: &Remote, there: &BTreeMap<String, String>, out: &dyn Outside) -> Result<Option<Whole>> {
        let past = self.past();
        let Some(handed) = past.handed.clone().filter(|_| self.flow.land == Land::Pr) else { return Ok(None) };
        let (given, base, into) = (&handed.range.1, self.base()?, self.work.into.as_str());
        if past.taken.as_ref() == Some(given) {
            return Ok(None);
        }
        let own = |what: String| {
            // Ветки там больше нет, и человек узнаёт об этом сейчас: ещё раз спрашивать не о чем.
            if !there.contains_key(into) {
                remote.forget(into)?;
            }
            Ok(Some(Whole::Own { what, handed: Handed { request: None, ..handed.clone() } }))
        };
        // Принимает сервер: влитого только здесь он ещё не видел.
        let by_code = || there.get(&base).map_or(Ok(false), |on| self.work.spent_in(given, on));
        let url = handed.url().unwrap_or_default();
        let (weighed, head) = match handed.url().map_or(Fate::Unknown, |url| remote.fate(url)) {
            Fate::Accepted { into: other, .. } if other != base => {
                return own(words::request_elsewhere(url, &other, &base, into));
            }
            Fate::Accepted { head, merge, .. } => {
                // Иначе общую ветку сравнили бы с основной, где принятого ещё нет, и работа из неё пропала бы.
                let here = self.work.holds(&merge, &self.work.commit(&base)?)?;
                ensure!(here, words::accepted_apart(&base, &remote.name));
                (remote.weighed(into, given, &head, there.get(into))?, Some(head))
            }
            // Без `gh` о приёме говорит сам код.
            _ if by_code()? => {
                ensure!(self.work.spent(given)?, words::accepted_apart(&base, &remote.name));
                (vec![given.clone()], None)
            }
            Fate::Closed => return own(words::request_closed(url, into)),
            Fate::Waits => return Ok(None),
            Fate::Unknown if !there.contains_key(into) && remote.seen(into)?.is_some() => {
                return own(words::request_gone(&base, into, &remote.name, self.beyond(given)?));
            }
            Fate::Unknown => return Ok(None),
        };
        let whole = self.accept_there(past, handed, &weighed, out)?;
        // Принятая ветка учтена, продолжили её там перед этим или переписали. Раньше нельзя: после обрыва было бы не
        // узнать, что из неё убрали.
        if let Some(head) = head
            && self.work.knows(&head)?
        {
            remote.count(into, &head)?;
        }
        Ok(whole)
    }

    /// Есть ли в общей ветке и то, чего в отданном `given` не было.
    fn beyond(&self, given: &str) -> Result<bool> {
        Ok(!self.work.holds(&self.work.tip()?, given)?)
    }

    /// Сервер принял готовое, рассмотрев `weighed`: общая ветка продолжается от нынешней основной.
    fn accept_there(&self, past: Past, handed: Handed, weighed: &[String], out: &dyn Outside) -> Result<Option<Whole>> {
        let (base, into) = (self.base()?, self.work.into.as_str());
        let (now, tip) = (self.work.commit(&base)?, self.work.tip()?);
        let end = self.work.acceptance(weighed)?;
        let mut conflict = None;
        // Человек мог влить основную сам: тогда лишнего в общей уже нет.
        if !self.work.holds(&now, &tip)? {
            match self.work.conclude(&tip, &end, &|| self.untouched(out).map(drop)) {
                Ok(Ok(moved)) => ensure!(moved, words::just_moved(into)),
                Ok(Err(files)) => conflict = Some(Whole::Conflict { base: base.clone(), files }),
                Err(flaw) => return halted(flaw, into).map(Some),
            }
        }
        if handed.range.0 != now {
            out.landed(&base, (handed.range.0.clone(), now.clone()));
        }
        let handed = Handed { range: (now, end.clone()), request: None, ..handed };
        self.remember(&Past { handed: Some(handed), taken: Some(end.clone()), landed: Some(end), ..past })?;
        // Сделанное после приёма приняли бы вторым запросом, о котором никто не просил: о нём говорят сразу.
        let more = conflict.is_some() || !self.work.spent(&self.work.tip()?)?;
        out.say(&words::accepted_there(&base, more.then_some(into)));
        Ok(conflict)
    }

    fn base(&self) -> Result<String> {
        self.work.base.clone().context("нет основной ветки")
    }

    /// Влитая общая ветка на сервере больше не нужна. Удаляется только заведённая очередью, и только когда всё, что в
    /// ней есть, на сервере уже влито.
    fn clear(&self, out: &dyn Outside) -> Result<()> {
        let into = self.work.into.as_str();
        let Some(base) = self.work.base.as_deref().filter(|_| self.flow.online()) else { return Ok(()) };
        let Some(remote) = Remote::of(&self.work)? else { return Ok(()) };
        if remote.seen(into)?.is_none() {
            return Ok(());
        }
        let left = |why: &str| out.say(&words::left_there(into, &remote.name, why));
        let Some(at) = remote.fetch(&[into, base])?.remove(into) else { return remote.forget(into) };
        if !remote.made(into)? {
            left(words::NOT_OURS);
            return Ok(());
        }
        let on = remote.known(base)?;
        let landed = on.is_some_and(|on| self.work.spent_in(&at, &on).unwrap_or(false))
            || self.past().taken.is_some_and(|taken| self.work.holds(&at, &taken).unwrap_or(false));
        if !landed {
            let ours = self.work.holds(&at, &self.tip()?)?;
            left(&if ours { words::only_there(base, into, &remote.name) } else { words::NEW_THERE.to_owned() });
            return Ok(());
        }
        match remote.drop(into, &at)? {
            Sent::Done(_) => out.say(&words::dropped_there(into, &remote.name)),
            Sent::Refused(why) => left(&why),
            Sent::Behind | Sent::Rewritten | Sent::Held(_) => left(words::NEW_THERE),
        }
        Ok(())
    }

    /// Смотрел ли человек это готовое. Его собственные коммиты поверх — не новая работа очереди.
    fn seen(&self) -> bool {
        self.past().handed.is_some_and(|handed| handed.queue == self.queue && handed.merged == self.merged)
    }

    /// Прежнее согласие больше не действует: следующий прогон покажет готовое снова. `places` — и рискованные места.
    /// Отданное серверу ждёт его ответа и дальше.
    pub fn take_back(&self, places: bool) -> Result<()> {
        let past = self.past();
        let handed = past.handed.filter(|_| self.flow.land == Land::Pr);
        self.remember(&Past { handed, shown: past.shown.filter(|_| !places), ..past })
    }

    /// Готовое человеку отдали; `handed` — из `Whole::Own`.
    pub fn hand(&self, handed: Handed) -> Result<()> {
        self.remember(&Past { handed: Some(handed), ..self.past() })
    }

    /// Готовое, которое вливает не очередь: его сначала смотрит человек или принимает сервер. `None` — вливать.
    fn own(&self, tip: &str, tips: &Tips, out: &dyn Outside) -> Result<Option<Whole>> {
        let Some(base) = self.work.base.as_deref() else { return Ok(None) };
        let into = self.work.into.as_str();
        if self.flow.land == Land::Auto || tips.task == tips.into {
            return Ok(None);
        }
        let old = self.past().handed;
        let own = |what: String, at: &str, request: Option<Request>| {
            let range = (tips.into.clone(), at.to_owned());
            let (queue, merged) = (self.queue, self.merged.clone());
            let asked = old.as_ref().and_then(|old| old.asked.clone());
            Ok(Some(Whole::Own { what, handed: Handed { queue, merged, range, request, there: None, asked } }))
        };
        if self.flow.land == Land::Ask {
            if !self.seen() {
                return own(words::own_first(base, into, self.flow.online()), tip, None);
            }
            return self.all_committed().map(|()| None);
        }
        let known = old.as_ref().and_then(|old| old.request.clone());
        let Some(remote) = Remote::of(&self.work)?.map(|remote| remote.under(&self.flow)) else {
            return own(words::not_requested(into, words::NO_SERVER), tip, known);
        };
        // Ветка здесь и на сервере — одна и та же, вместе со свежей основной. Адрес сервера — тоже настройка git:
        // сверка стоит прямо перед отправкой.
        let sure = || self.untouched(out).map(drop);
        match self.work.forward(&Tips { task: tips.task.clone(), into: tip.to_owned() }, &sure) {
            Ok(moved) => ensure!(moved, words::just_moved(into)),
            Err(flaw) => return halted(flaw, into).map(Some),
        }
        // Без основной ветки на сервере принимать готовое некуда.
        if !remote.has(base).unwrap_or(true) {
            remote::deliver(&self.work, &self.flow, &tips.into, base, &|text| out.say(text))?;
        }
        let new = remote.seen(into)?.as_ref() != Some(&tips.task);
        let offered = match remote.share(&tips.task, into)? {
            Sent::Done(link) => link,
            Sent::Behind => return own(words::not_requested(into, words::OTHERS_THERE), &tips.task, known),
            Sent::Rewritten => return own(words::rewritten_apart(into, &remote.name), &tips.task, known),
            Sent::Refused(why) => return own(words::not_requested(into, &why), &tips.task, known),
            Sent::Held(found) => return own(words::held_request(into, &remote.name, &found), &tips.task, known),
        };
        if new {
            out.say(&words::sent(into, &remote.name));
        }
        let request = match known.clone() {
            Some(open @ Request::Open(_)) => open,
            known => {
                let title = self.spec.as_ref().map_or_else(|| self.name.clone(), |s| format!("{}: {}", s.id, s.title));
                let now = remote.request(base, into, &title, &words::request_text(&self.tasks), offered)?;
                // Адрес сервер называет один раз, когда ветка для него новая.
                match (now, known) {
                    (Request::Not(_), Some(known @ Request::Offered { .. })) => known,
                    (now, _) => now,
                }
            }
        };
        let again = known.as_ref() == Some(&request);
        own(words::requested(&request, base, into, again), &tips.task, Some(request))
    }

    /// Записывает, что общая ветка с вершиной `tip` дошла до основной. После остановки тот же конец спецификации идёт
    /// заново, а влито было один раз.
    fn record(&self, base: &str, range: Range, tip: &str, out: &dyn Outside) -> Result<()> {
        let past = self.past();
        // Слитого самим человеком очередь не начинала: в `going` его нет.
        let ours = past.going.as_ref().is_some_and(|(_, to)| to == tip);
        let agreed = self.seen() || past.shown.is_some() && !self.accept_changes;
        if ours && !agreed && self.flow.land == Land::Auto {
            let (into, base, to) = (self.work.into.clone(), base.to_owned(), tip.to_owned());
            out.decided(Case::Landed { into, base, to, tasks: self.ids() });
        }
        out.landed(base, range);
        self.remember(&Past { going: None, landed: Some(tip.to_owned()), ..self.past() })
    }

    fn ids(&self) -> Vec<String> {
        self.tasks.iter().map(|t| t.id.clone()).collect()
    }

    /// Человек правил прямо в общей ветке и мог забыть закоммитить: влилось бы без его правок.
    fn all_committed(&self) -> Result<()> {
        let into = self.work.into.as_str();
        let open = self.work.trees()?.into_iter().find(|t| t.branch.as_deref() == Some(into) && t.path.exists());
        if let Some(at) = open.map(|t| t.path) {
            let files = self.work.dirty(&at)?;
            ensure!(files.is_empty(), words::own_dirty(into, &at.display().to_string(), &files));
        }
        Ok(())
    }

    /// Не слилось то, что отдали серверу. Так выглядит и принятое с правками, а без `gh` о приёме знает только человек:
    /// его спрашивают один раз на каждую новую вершину основной ветки.
    fn doubt(&self, files: &str) -> Result<Option<Whole>> {
        let past = self.past();
        let given = past.handed.filter(|h| self.flow.land == Land::Pr && past.taken.as_ref() != Some(&h.range.1));
        let (Some(handed), base) = (given, self.base()?) else { return Ok(None) };
        let now = self.work.commit(&base)?;
        if handed.asked.as_ref() == Some(&now) {
            return Ok(None);
        }
        let waits = match (handed.url(), Remote::of(&self.work)?) {
            (Some(url), Some(remote)) => remote.fate(url) == Fate::Waits,
            _ => false,
        };
        let what = words::maybe_accepted(&base, &self.work.into, files, self.beyond(&handed.range.1)?);
        Ok((!waits).then_some(Whole::Own { what, handed: Handed { asked: Some(now), ..handed } }))
    }

    fn whole(&self, out: &dyn Outside) -> Result<Whole> {
        if self.flow.land == Land::Ask && self.seen() {
            // До прогона: иначе о забытых правках сказали бы через полчаса.
            self.all_committed()?;
        }
        // Показанное вливают по согласию, а оно было не о том, что докоммитили во время прогона.
        let past = self.past();
        let agreed = !self.is_bare() && self.flow.land != Land::Pr && (self.seen() || past.shown.is_some());
        let mut first = None;
        for _ in 0..=self.remerges {
            if let Some(whole) = self.gather(out)? {
                return Ok(whole);
            }
            let tip = self.tip()?;
            if agreed && first.get_or_insert_with(|| tip.clone()) != &tip {
                return Ok(Whole::Moved);
            }
            let tips = match self.work.joined(&tip)? {
                Ok(tips) => tips,
                Err(files) => {
                    if let Some(whole) = self.doubt(&files)? {
                        return Ok(whole);
                    }
                    let base = self.work.base.clone().unwrap_or_default();
                    return Ok(Whole::Conflict { base, files });
                }
            };
            if let Some(whole) = self.judge(&tips, out)? {
                return Ok(whole);
            }
            ensure!(!self.stop.load(Ordering::SeqCst), "остановлено до слияния");
            // Иначе ответ был бы о прежнем коде.
            if self.tip()? != tip {
                continue;
            }
            out.stage(Some(Stage::Merge));
            if let Some(whole) = self.unread(&tips, out)? {
                return Ok(whole);
            }
            if let Some(whole) = self.own(&tip, &tips, out)? {
                return Ok(whole);
            }
            match self.land(&tips, out)? {
                Ok(true) => return Ok(Whole::Passed),
                Ok(false) => {}
                Err(flaw) => return stopped(flaw),
            }
        }
        bail!("ветку {} всё время кто-то двигает", self.work.into)
    }

    /// Проверяет и смотрит коммит; `None` — замечаний нет, и выпуск версии проверять его заново не станет.
    fn judge(&self, tips: &Tips, out: &dyn Outside) -> Result<Option<Whole>> {
        let whole = self.examine(tips, out)?;
        if whole.is_none() && self.full {
            out.fit(&tips.task);
        }
        Ok(whole)
    }

    fn examine(&self, tips: &Tips, out: &dyn Outside) -> Result<Option<Whole>> {
        // До полного прогона: он бывает долгим, а об изменённых проверках спросят всё равно.
        let later = match self.postponed(out)? {
            Ok(later) => later,
            Err(whole) => return Ok(Some(whole)),
        };
        let proof = self.proof(&tips.task, out)?;
        let accept = match later.checks.is_empty() {
            true => None,
            false => Some(Proof { tree: self.work.tree(&tips.task)?, script: later.mark }),
        };
        let all: Vec<Proof> = proof.iter().chain(&accept).cloned().collect();
        let shown = if self.seen() { self.past().passed } else { Vec::new() };
        // Свежая копия коммита ничем от него не отличается: прошедшее дерево не проверяют снова.
        let left = |proof: &Proof, what: &str| {
            let done = out.proven(proof).map(|at| finish::again(what, &at));
            let done = done.or_else(|| shown.contains(proof).then(|| words::shown_passed(what)));
            done.iter().for_each(|said| out.say(said));
            done.is_none()
        };
        let proof = proof.filter(|p| left(p, "полный прогон"));
        let accept = accept.filter(|p| left(p, "приёмка эпика"));
        // Запись прошлого раза могла оборваться: и `--no-review` не вправе влить, потеряв замечание.
        self.put_off(self.past(), tips, out)?;
        let due = self.due(tips, out)?;
        // До прогона, даже когда ревью идёт после него: ответ уже известен, а прогон бывает долгим.
        if let Due::Spent(findings) = due {
            return Ok(Some(Whole::Defects { findings, last: true }));
        }
        if proof.is_none() && accept.is_none() && matches!(due, Due::Nothing) {
            return Ok(None);
        }
        let at = self.work.lay(&self.name, &tips.task, &|text| out.say(text))?;
        let whole = self.judge_in(&at, tips, (proof.as_ref(), accept.as_ref()), due, out);
        if let Err(e) = out.undock(&at).and_then(|_| self.work.lift(&at, &|text| out.say(text))) {
            out.say(&format!("папка полного прогона осталась: {e:#}"));
        }
        if matches!(whole, Ok(None)) && !self.is_bare() {
            self.remember(&Past { passed: all, ..self.past() })?;
        }
        whole
    }

    fn judge_in(
        &self,
        at: &Path,
        tips: &Tips,
        (proof, accept): (Option<&Proof>, Option<&Proof>),
        due: Due,
        out: &dyn Outside,
    ) -> Result<Option<Whole>> {
        // Ревью — раньше прогона: оно почти всегда что-то находит, а после исправления прогон нужен
        // заново. Замер по ленте, 22–24.12.2026: с замечаниями 18 ревью из 24, а прогон на 3–6 минут
        // по-настоящему упал один раз из 31. Отложены проверки — значит, и тесты ещё не шли ни разу
        // (`session.tests: later`): смотреть то, что не работает, рано.
        let (first, last) = if self.later.is_empty() { (due, Due::Nothing) } else { (Due::Nothing, due) };
        let seen = self.look(at, tips, first, out)?;
        if matches!(seen, Some(Whole::Defects { .. })) {
            return Ok(seen);
        }
        // Ревью не вышло — его повторят не сразу, а прогон понадобится всё равно.
        ensure!(!self.stop.load(Ordering::SeqCst), "остановлено до полного прогона");
        // Прежние тесты, разложенные для ревью, прогон принял бы за часть проекта: он идёт на коммите.
        if at.join(review::BEFORE).exists() {
            self.work.lay(&self.name, &tips.task, &|text| out.say(text))?;
        }
        if let Some(proof) = proof
            && let Some(whole) = self.check(proof, &tips.task, at, out)?
        {
            return Ok(Some(whole));
        }
        // После прогона, как и у задачи: он готовит папку, где проверкам работать.
        if let Some(proof) = accept
            && let Some(whole) = self.accept(proof, at, tips, out)?
        {
            return Ok(Some(whole));
        }
        match seen {
            Some(blind) => Ok(Some(blind)),
            None => self.look(at, tips, last, out),
        }
    }

    fn look(&self, at: &Path, tips: &Tips, due: Due, out: &dyn Outside) -> Result<Option<Whole>> {
        match due {
            Due::Nothing => Ok(None),
            Due::Same(findings) => Ok(Some(Whole::Defects { findings, last: false })),
            Due::Spent(findings) => Ok(Some(Whole::Defects { findings, last: true })),
            Due::Look(diff) => {
                ensure!(!self.stop.load(Ordering::SeqCst), "остановлено до ревью");
                self.review(at, tips, diff, out)
            }
        }
    }

    fn whole_file(&self, commit: &str) -> Result<Option<(String, String)>> {
        let script = self.work.project_file(commit, SCRIPT)?;
        script.map_or_else(|| self.work.project_file(commit, CHECK), |found| Ok(Some(found)))
    }

    /// Путь скрипта, которым проверяется целое.
    pub fn whole_path(&self) -> Result<String> {
        let found = self.whole_file(&self.work.tip()?)?;
        Ok(found.map_or_else(|| SCRIPT.to_owned(), |(path, _)| path))
    }

    /// Чем проверять целое; `None` — нечем или не нужно (`full`).
    fn proof(&self, commit: &str, out: &dyn Outside) -> Result<Option<Proof>> {
        if !self.full {
            return Ok(None);
        }
        if let Some((_, script)) = self.whole_file(commit)? {
            return Ok(Some(Proof { tree: self.work.tree(commit)?, script }));
        }
        out.say(&format!("целиком не проверено: в ветке {} нет ни {SCRIPT}, ни {CHECK}", self.work.into));
        Ok(None)
    }

    fn check(&self, proof: &Proof, commit: &str, at: &Path, out: &dyn Outside) -> Result<Option<Whole>> {
        fs::create_dir_all(&self.logs).with_context(|| format!("не создать {}", self.logs.display()))?;
        // Из самого коммита и вне папки прогона: там файл могли бы подменить.
        let script = self.script();
        fs::write(&script, &proof.script).context("не записать полный прогон")?;
        out.stage(Some(Stage::Run));
        out.say(if self.is_bare() {
            "запускаю полный прогон"
        } else {
            "все задачи влиты: запускаю полный прогон"
        });
        let cmd = Cmd {
            program: "sh".into(),
            args: vec![script.display().to_string()],
            only: Some(environ::added(&self.work.project)),
            env: Vec::new(),
            dir: at.to_owned(),
            timeout: finish::minutes(self.minutes),
        };
        let mut code = self.check_once(&cmd, out)?;
        // Больше 128 — процесс убили или он упал сам: повтор этого не лечит, а длится до двух часов.
        if code.is_some_and(|c| (1..=128).contains(&c)) {
            let end = finish::tail(&self.log(), CHECK_TAIL);
            // Прогон мог поменять файлы, а второй ответ должен быть о том же коммите.
            if self.work.clean_tree(at)?.as_ref() != Some(&proof.tree) {
                out.undock(at)?;
                self.work.lay(&self.name, commit, &|text| out.say(text))?;
            }
            out.say("запускаю полный прогон ещё раз на том же коммите: падение могло быть случайным");
            code = self.check_once(&cmd, out)?;
            if code == Some(0) {
                out.say("полный прогон нестабилен: упал и прошёл на том же коммите");
                out.flaky(&end);
            }
        }
        out.prove(proof, code == Some(0));
        Ok(match code {
            Some(0) => None,
            Some(code) => Some(Whole::Failed { code }),
            None => Some(Whole::Late { minutes: self.minutes }),
        })
    }

    /// Отложенные приёмочные проверки, если они те же, что были у задач; ошибка внутри — изменились.
    fn postponed(&self, out: &dyn Outside) -> Result<Result<Later, Whole>> {
        let (mut checks, mut now) = (Vec::new(), Vec::new());
        let (mut names, mut all) = (Vec::new(), Prints::new());
        for (issue, sealed) in &self.later {
            let own = accept::list(&self.accept, &self.work.project, issue)?;
            let prints = accept::prints(&own);
            names.extend(accept::differ(sealed, &prints).into_iter().map(|name| format!("{issue}: {name}")));
            all.extend(prints.iter().map(|(name, print)| (format!("{issue}: {name}"), print.clone())));
            now.push((issue, prints));
            if !own.is_empty() {
                checks.push((issue.clone(), own));
            }
        }
        let mark = format!("{LATER_MARK}{}", accept::mark(&all));
        if !names.is_empty() {
            if self.past().checks.as_ref() != Some(&mark) {
                return Ok(Err(Whole::Git { what: words::later_changed(&names), mark }));
            }
            for (issue, prints) in now {
                out.postponed(issue, &prints)?;
            }
        }
        Ok(Ok(Later { checks, mark }))
    }

    /// Приёмочные проверки всех задач на готовом целом. Проходят все: каждая не прошедшая
    /// открывает свою задачу, и узнать о них лучше за один прогон.
    fn accept(&self, proof: &Proof, at: &Path, tips: &Tips, out: &dyn Outside) -> Result<Option<Whole>> {
        out.stage(Some(Stage::Run));
        // Ещё раз: полный прогон выполнял код задач, а он мог дотянуться и до проверок.
        let later = match self.postponed(out)? {
            Ok(later) => later,
            Err(whole) => return Ok(Some(whole)),
        };
        let since = Instant::now();
        let untouched = || {
            if self.stop.load(Ordering::SeqCst) {
                return Err(Flaw::Failed { error: "остановлено посреди приёмки".into() });
            }
            self.untouched(out).map(drop)
        };
        let (mut tasks, mut broken) = (Vec::new(), Vec::new());
        let (mut count, mut failed) = (0, 0);
        for (issue, checks) in &later.checks {
            let logs = self.logs.join(rules::task_branch(issue));
            fs::create_dir_all(&logs).with_context(|| format!("не создать {}", logs.display()))?;
            // Веток задач уже нет: вместо них коммиты, и `git diff` между ними показывает весь эпик.
            let env = [("BDV_INTO", &tips.into), ("BDV_TASK", &tips.task)];
            let place = Accepting {
                project: &self.work.project,
                at,
                work: Some(&self.work),
                env: env.map(|(name, commit)| (name.to_owned(), commit.clone())).to_vec(),
                logs: &logs,
                limit: self.accept_limit,
                untouched: &untouched,
            };
            let Accepted { missing, broken: bad } = match place.run(checks) {
                Ok(accepted) => accepted,
                Err(flaw) => return stopped(flaw).map(Some),
            };
            count += checks.len();
            failed += missing.len() + bad.len();
            if !missing.is_empty() {
                tasks.push((issue.clone(), missing.join("\n")));
            }
            broken.extend(bad.iter().map(|what| format!("{issue}: {what}")));
        }
        out.say(&words::acceptance("приёмка эпика", count, failed, since.elapsed()));
        out.prove(proof, failed == 0);
        Ok(if !broken.is_empty() {
            Some(Whole::Broken { what: broken.join("\n") })
        } else {
            (!tasks.is_empty()).then_some(Whole::Missing { tasks })
        })
    }

    fn check_once(&self, cmd: &Cmd, out: &dyn Outside) -> Result<Option<i32>> {
        let since = Instant::now();
        let code = proc::stoppable(cmd, &self.log(), &self.stop)?;
        let verdict = match code {
            Some(0) => "прошёл".into(),
            Some(code) => format!("не прошёл, код {code}"),
            None => words::late(finish::whole_minutes(cmd.timeout), "checks.final_minutes"),
        };
        out.say(&format!("полный прогон {verdict}, {} мин", since.elapsed().as_secs().div_ceil(60)));
        Ok(code)
    }

    /// Говорит, что в этой работе прошло только со второго раза: сейчас она уйдёт в основную ветку.
    fn say_flaky(&self, out: &dyn Outside) {
        let ours = |f: &Flaky| f.issue == self.name || self.tasks.iter().any(|t| t.id == f.issue);
        let lines: BTreeSet<_> =
            out.flakes().iter().filter(|f| ours(f)).map(|f| words::unstable(&f.issue, &f.tail)).collect();
        if !lines.is_empty() {
            let lines: Vec<_> = lines.into_iter().collect();
            out.say(&format!("прошло только со второго раза: {}", lines.join("; ")));
        }
    }

    /// Диапазоны задач, принятое в которых ревью ещё не видело. Запись без диапазона — от прежней
    /// версии программы: по ней брать нечего.
    fn accepted_ranges(&self, past: &Past) -> Vec<Range> {
        let new = self.accepted.iter().filter(|(at, line)| !past.accepted.contains(&format!("{at} {line}")));
        let all: BTreeSet<_> = new.filter_map(|(at, _)| at.split_once("..")).collect();
        all.into_iter().map(|(from, to)| (from.to_owned(), to.to_owned())).collect()
    }

    /// Всё сразу смотрят один раз, а потом — только то, что сделано после.
    fn due(&self, tips: &Tips, out: &dyn Outside) -> Result<Due> {
        // После показа код меняет только сам человек: платить за ревью его правок незачем.
        if self.unseen || !self.review.enabled || self.seen() {
            return Ok(Due::Nothing);
        }
        let past = self.past();
        // Решает код, а не список задач: задачу могли открыть заново и сделать иначе.
        let diff = self.work.diff(tips, past.commit.as_deref(), &self.accepted_ranges(&past))?;
        let same = diff.is_empty() && self.tasks.iter().all(|t| past.tasks.contains(&t.id));
        // Круг без замечаний ничего не тратит: сделанное после него (упал прогон) ещё раз посмотрят.
        if !past.findings.is_empty() && past.rounds >= self.limit() {
            if !same {
                out.say(words::ROUNDS_SPENT);
            }
            return Ok(Due::Spent(past.findings));
        }
        Ok(if !diff.is_empty() {
            Due::Look(diff)
        } else if past.findings.is_empty() {
            Due::Nothing
        } else if same {
            Due::Same(past.findings)
        } else {
            // Замечание отклонили, ничего не меняя: доводы — в комментариях новой задачи.
            Due::Look(diff)
        })
    }

    fn review(&self, copy: &Path, tips: &Tips, diff: String, out: &dyn Outside) -> Result<Option<Whole>> {
        let mut past = self.past();
        let mut tasks: Vec<&Issue> = self.tasks.iter().filter(|t| !past.tasks.contains(&t.id)).collect();
        if tasks.is_empty() {
            // Новый код — у задачи, открытой заново: которая это, по коду не видно.
            tasks = self.tasks.iter().collect();
        }
        let fixes = past.commit.is_some().then_some(past.findings.as_slice());
        out.say(&match fixes {
            None => format!("ревью всей работы сразу, задач: {}", tasks.len()),
            Some(_) => "ревью: только то, что изменилось после прошлого".to_owned(),
        });
        let since = Instant::now();
        let (marks, accepted) = fresh(&self.accepted, &past.accepted);
        let (overlaps, overlapped) = fresh(&self.overlapped, &past.overlapped);
        if !accepted.is_empty() {
            let ranges = self.accepted_ranges(&past);
            self.work.lay_before(tips, past.commit.as_deref(), &ranges, &copy.join(review::BEFORE))?;
        }
        // Прежние замечания нужны, когда их файл снова менялся: остальное ревью уже не смотрит.
        let touched = self.work.touched(tips, past.commit.as_deref())?;
        let again = |f: &&Finding| touched.iter().any(|path| path == file(&f.place));
        let mut earlier: Vec<Finding> = past.before().iter().flatten().filter(again).cloned().collect();
        // Отложенное рядом с серьёзным не лежит ни там, ни в `fixes`: названное снова, оно стало бы второй задачей.
        for f in past.put_off.iter().filter(again) {
            if !earlier.contains(f) {
                earlier.push(f.clone());
            }
        }
        let look = Look {
            copy,
            rules: &self.review,
            diff,
            spec: self.spec.as_ref(),
            tasks: &tasks,
            fixes,
            earlier: &earlier,
            accepted: &accepted,
            overlapped: &overlapped,
        };
        out.stage(Some(Stage::Review));
        let seen = match out.review(&look) {
            Ok(seen) => seen,
            Err(blind) => return Ok(Some(Whole::Blind(blind))),
        };
        let (scope, found): (Vec<_>, Vec<_>) =
            seen.found.findings.into_iter().partition(|f| f.kind == review::Kind::Scope);
        let (ours, others): (Vec<_>, Vec<_>) = found.into_iter().partition(|f| f.ours);
        past.tasks.extend(tasks.iter().map(|t| t.id.clone()));
        past.commit = Some(tips.task.clone());
        past.accepted.extend(marks);
        past.overlapped.extend(overlaps);
        past.findings = ours.clone();
        if !ours.is_empty() {
            past.all.push(ours.clone());
        }
        past.rounds += 1;
        let round = past.rounds;
        let last = past.rounds >= self.limit();
        past.read.extend(seen.found.read);
        self.remember(&past)?;
        let secs = since.elapsed().as_secs();
        out.say(&words::reviewed(round, ours.len(), seen.cost, secs));
        // Бывшее и до этой работы — не лишнее в ней.
        let scope: Vec<_> = scope.into_iter().filter(|f| f.ours).collect();
        if !scope.is_empty() {
            let place = |f: &Finding| Place { place: f.place.clone(), why: format!("{}: {}", words::BEYOND, f.what) };
            out.beyond(&scope.iter().map(place).collect::<Vec<_>>(), (tips.into.clone(), tips.task.clone()));
            for f in &scope {
                out.say(&f.text());
            }
        }
        for f in &others {
            match out.found(f) {
                Ok(id) => out.say(&format!("был и до этой работы, отложен в {id}: {}", f.text())),
                Err(e) => out.say(&format!("был и до этой работы, но задача о нём не создана ({e:#}): {}", f.text())),
            }
        }
        let findings = self.put_off(past, tips, out)?.findings;
        Ok((!findings.is_empty()).then_some(Whole::Defects { findings, last }))
    }

    /// Мелкие замечания последнего круга становятся отложенными задачами и слияния больше не держат. Возвращает
    /// память о ревью без них; не записалось хоть одно — ошибка, и слияние ждёт.
    fn put_off(&self, mut past: Past, tips: &Tips, out: &dyn Outside) -> Result<Past> {
        let (_, minor) = review::holding(past.findings.clone(), past.rounds >= self.limit());
        if minor.is_empty() {
            return Ok(past);
        }
        let (mut places, mut failed) = (Vec::new(), None);
        for f in minor {
            let mark = put_off_mark(past.commit.as_deref().unwrap_or_default(), &f);
            match out.put_off(&f, &mark) {
                Ok(id) => {
                    out.say(&words::put_off(&id, &f.text()));
                    places.push(Place { place: f.place.clone(), why: words::put_off(&id, &f.what) });
                    past.findings.retain(|left| *left != f);
                    past.put_off.push(f);
                }
                Err(e) => failed = failed.or(Some(e)),
            }
        }
        if !places.is_empty() {
            // Раньше памяти: оборвись здесь, повтор найдёт те же задачи и назовёт их в итоге снова.
            out.beyond(&places, (tips.into.clone(), tips.task.clone()));
            self.remember(&past)?;
        }
        match failed {
            Some(e) => bail!(words::not_put_off(&past.findings, &format!("{e:#}"))),
            None => Ok(past),
        }
    }

    /// Рискованные места, которые человек ещё не читал. Вливать некуда или так велит
    /// `queue.accept_changes` — о них только сказано.
    fn unread(&self, tips: &Tips, out: &dyn Outside) -> Result<Option<Whole>> {
        if self.is_bare() || self.seen() {
            return Ok(None);
        }
        let (places, code) = self.places(tips)?;
        if places.is_empty() {
            return Ok(None);
        }
        // Согласие — на то, что показали: другой код в тех же местах показывают снова.
        if self.past().shown.as_ref() == Some(&code) {
            return Ok(None);
        }
        out.look(&places, (tips.into.clone(), tips.task.clone()));
        if self.work.base.is_some() && self.accept_changes && self.flow.land == Land::Auto {
            let places = places.iter().map(|p| format!("{} — {}", p.place, p.why)).collect();
            let (into, to) = (self.work.into.clone(), tips.task.clone());
            out.decided(Case::Risky { into, to, places, tasks: self.ids() });
        }
        // Двух остановок подряд не нужно: готовое человек и так посмотрит целиком.
        if self.work.base.is_some() && !self.accept_changes && self.flow.land == Land::Auto {
            return Ok(Some(Whole::Read { places, code, range: (tips.into.clone(), tips.task.clone()) }));
        }
        out.say(&words::read_places(&places));
        self.shown(code)?;
        Ok(None)
    }

    /// Рискованные места и какой в них код.
    fn places(&self, tips: &Tips) -> Result<(Vec<Place>, String)> {
        let paths = self.work.risky(tips)?.into_iter().map(|place| Place { place, why: words::RISKY_PATH.into() });
        // Совет ревью точнее метки, а метка — пути: об одном файле говорим один раз.
        let mut places = self.past().read;
        for p in self.risky.iter().cloned().chain(paths) {
            if !places.iter().any(|known| file(&known.place) == file(&p.place)) {
                places.push(p);
            }
        }
        let mut code = String::new();
        for p in &places {
            code += &self.work.entry(&tips.task, file(&p.place))?;
        }
        Ok((places, code))
    }

    /// Влил бы следующий прогон без нового показа: готовое человеку уже отдавали. Тогда очередь, на чём бы ни
    /// остановилась, ждёт «Влить», а не «Продолжить»: в общую ветку могли докоммитить.
    pub fn awaits(&self) -> Result<Option<(Range, digest::Rule)>> {
        let Some(base) = self.work.base.as_deref().filter(|_| !self.is_bare()) else { return Ok(None) };
        let into = self.work.commit(base)?;
        let tip = match self.past().handed {
            _ if self.work.has(&self.work.into)? => self.work.tip()?,
            Some(handed) => handed.range.1,
            None => return Ok(None),
        };
        // Влитое уже не ждёт: дальше только закрыть или перенести в рабочую ветку.
        if self.work.spent(&tip)? {
            return Ok(None);
        }
        let rule = match self.flow.land {
            Land::Pr => None,
            Land::Ask => self.seen().then_some(digest::Rule::Ask),
            Land::Auto if self.accept_changes => None,
            Land::Auto => {
                let waits = match self.work.joined(&tip)? {
                    Ok(tips) => {
                        let (places, code) = self.places(&tips)?;
                        !places.is_empty() && (self.seen() || self.past().shown == Some(code))
                    }
                    Err(_) => self.seen(),
                };
                waits.then_some(digest::Rule::Risky)
            }
        };
        Ok(rule.map(|rule| ((into, tip), rule)))
    }

    /// Человеку показали эти настройки git, личный файл или приёмочные проверки: очередь продолжат — значит, он согласен.
    pub fn settled(&self, mark: String) -> Result<()> {
        let past = self.past();
        self.remember(&if mark.starts_with(config::MARK) {
            Past { person: Some(mark), ..past }
        } else if mark.starts_with(LATER_MARK) {
            Past { checks: Some(mark), ..past }
        } else {
            Past { git: Some(mark), ..past }
        })
    }

    fn untouched(&self, out: &dyn Outside) -> Result<Agreed, Flaw> {
        let past = self.past();
        let agreed = |mark: &str| [&past.git, &past.person].iter().any(|a| a.as_deref() == Some(mark));
        let git = self.work.agreed.as_ref();
        let git = git.map(|sealed| finish::same_git(&self.work.project, Some(&self.work), sealed, &agreed, out));
        let git = git.transpose()?;
        let person = self.person.as_ref().map(|person| finish::same_person(person, &agreed, out)).transpose()?;
        Ok(Agreed { git, person })
    }

    /// Что прежние круги говорили о файлах этих замечаний, круг за кругом.
    pub fn earlier(&self, findings: &[Finding]) -> Vec<Vec<Finding>> {
        let same = |f: &&Finding| findings.iter().any(|now| file(&now.place) == file(&f.place));
        let past = self.past();
        let rounds = past.before().iter().map(|round| round.iter().filter(same).cloned().collect::<Vec<_>>());
        rounds.filter(|round| !round.is_empty()).collect()
    }

    /// Человеку показали рискованные места с этим кодом.
    pub fn shown(&self, code: String) -> Result<()> {
        self.remember(&Past { shown: Some(code), ..self.past() })
    }

    /// Вливает проверенный коммит в основную ветку. `false` — её сдвинули: проверить заново.
    /// Ошибка внутри — изменились настройки git.
    fn land(&self, tips: &Tips, out: &dyn Outside) -> Result<Result<bool, Flaw>> {
        let Some(base) = &self.work.base else { return Ok(Ok(true)) };
        if tips.into != tips.task {
            self.say_flaky(out);
            if !self.is_bare() {
                // До отправки и слияния: оборвись они, эта работа не попала бы ни в сводку, ни в текст тега.
                let going = Some((tips.into.clone(), tips.task.clone()));
                self.remember(&Past { going, ..self.past() })?;
            }
        }
        // Принимает сервер — основную ветку на нём двигает только он.
        if self.flow.push != Push::None && self.flow.land != Land::Pr {
            // Адрес сервера — тоже настройка git: сверка прямо перед отправкой.
            match self.untouched(out) {
                Ok(_) => {}
                Err(flaw @ (Flaw::GitChanged { .. } | Flaw::PersonChanged { .. })) => return Ok(Err(flaw)),
                Err(flaw) => bail!(words::flaw(&flaw)),
            }
            // Сначала сервер: чужое там найдётся раньше, чем своя ветка уйдёт вперёд.
            if self.deliver(&tips.task, base, out)? == Sent::Behind {
                return Ok(Ok(false));
            }
        }
        let seen = RefCell::new(None);
        let sure = || self.untouched(out).map(|now| *seen.borrow_mut() = now.git);
        match self.work.land(base, tips, &sure) {
            Ok(true) if tips.into != tips.task => {
                let range = (tips.into.clone(), tips.task.clone());
                if let Some(seen) = seen.take() {
                    let base = Work { into: base.clone(), ..self.work.clone() };
                    finish::absorb(&base, seen, std::slice::from_ref(&range), out);
                }
                // Перенос ветки — не новая работа: в сводке и в тексте тега она уже есть.
                if !self.is_bare() {
                    self.record(base, range, &tips.task, out)?;
                }
                out.say(&format!("влито в {base}: {}..{}", &tips.into[..8], &tips.task[..8]));
                Ok(Ok(true))
            }
            // Влила не эта попытка: слил сам человек, или прежняя оборвалась, едва сервер всё принял.
            Ok(true) => {
                let past = self.past();
                let given = past.handed.map(|handed| handed.range);
                let told = |to: &str| past.landed.as_ref().is_some_and(|at| self.work.holds(to, at).unwrap_or(false));
                let went = |to: &str| !told(to) && self.work.spent_in(to, &tips.into).unwrap_or(false);
                let went = [past.going, given].into_iter().flatten().find(|(_, to)| went(to));
                if let Some((from, to)) = went.filter(|(from, _)| *from != tips.into) {
                    self.record(base, (from, tips.into.clone()), &to, out)?;
                }
                Ok(Ok(true))
            }
            Ok(false) => Ok(Ok(false)),
            Err(flaw @ (Flaw::GitChanged { .. } | Flaw::PersonChanged { .. })) => Ok(Err(flaw)),
            Err(Flaw::UserFiles) => bail!("{}", words::base_busy(base)),
            Err(flaw) => bail!("не влить в {base}: {}", words::flaw(&flaw)),
        }
    }

    /// Всё закончено: следующая работа под этим именем будет другой. Влитая ветка больше не нужна.
    pub fn tidy(&self) -> Result<()> {
        let _ = fs::remove_file(self.memory());
        let _ = fs::remove_file(self.logs.join(GIVEN));
        self.work.drop_shared()
    }

    /// Убрано ли уже за этой работой: ни ветки, ни памяти о ней.
    pub fn is_tidied(&self) -> Result<bool> {
        Ok(!self.memory().exists() && !self.work.has(&self.work.into)?)
    }

    pub fn log(&self) -> PathBuf {
        self.logs.join("final.log")
    }

    fn script(&self) -> PathBuf {
        self.logs.join("final.sh")
    }

    fn memory(&self) -> PathBuf {
        self.logs.join(MEMORY)
    }

    fn past(&self) -> Past {
        past(&self.logs, &self.review)
    }

    /// Сколько кругов ревью уже было.
    pub fn rounds(&self) -> u32 {
        self.past().rounds
    }

    /// До какого круга дойдёт ревью без нового слова человека.
    fn limit(&self) -> u32 {
        limit(&self.logs, &self.review)
    }

    fn remember(&self, past: &Past) -> Result<()> {
        fs::create_dir_all(&self.logs).with_context(|| format!("не создать {}", self.logs.display()))?;
        // Оборванная запись стёрла бы замечания, а с ними и то, что уже отложено.
        let part = self.memory().with_extension("part");
        fs::write(&part, serde_json::to_vec(past)?)
            .and_then(|()| fs::rename(&part, self.memory()))
            .context("не записать, что видело ревью")
    }
}

/// Отметка задачи о замечании ревью, смотревшего `commit`: у повтора она та же, у другой работы — другая.
fn put_off_mark(commit: &str, f: &Finding) -> String {
    let hash = format!("{:x}", Sha256::digest([commit, &f.place, &f.what, &f.example].join("\0")));
    format!("Отметка замечания: {}.", &hash[..16])
}

/// Что ревью помнит о работе с журналами в `logs`. Не прочиталось — как будто не смотрели.
fn past(logs: &Path, rules: &Rules) -> Past {
    let past: Option<Past> = fs::read(logs.join(MEMORY)).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let mut past = past.unwrap_or_default();
    // До bdvr-8ew помнили только последний круг.
    if past.all.is_empty() && !past.findings.is_empty() {
        past.all.push(past.findings.clone());
    }
    // До bdvr-rounds последний круг с замечаниями обнулял счёт: ноль рядом с ними и значит, что круги кончились.
    if past.rounds == 0 && !past.findings.is_empty() {
        past.rounds = rules.rounds.max(u32::try_from(past.all.len()).unwrap_or(u32::MAX));
    }
    past
}

fn limit(logs: &Path, rules: &Rules) -> u32 {
    let given: Option<u32> = fs::read_to_string(logs.join(GIVEN)).ok().and_then(|text| text.trim().parse().ok());
    given.unwrap_or_default().max(rules.rounds)
}

/// Человек даёт ещё `more` кругов ревью работе с журналами в `logs`; отдаёт, до какого круга оно теперь дойдёт.
pub fn give_rounds(logs: &Path, rules: &Rules, more: u32) -> Result<u32> {
    let until = past(logs, rules).rounds.max(limit(logs, rules)).saturating_add(more);
    fs::create_dir_all(logs).with_context(|| format!("не создать {}", logs.display()))?;
    fs::write(logs.join(GIVEN), until.to_string()).context("не записать, сколько дано кругов ревью")?;
    Ok(until)
}

/// То же, что `stopped`, для шага, который двигал ветку: её могли держать открытой с незакоммиченным.
fn halted(flaw: Flaw, branch: &str) -> Result<Whole> {
    match flaw {
        Flaw::UserFiles => bail!("{}", words::base_busy(branch)),
        flaw => stopped(flaw),
    }
}

fn stopped(flaw: Flaw) -> Result<Whole> {
    let what = words::flaw(&flaw);
    match flaw {
        Flaw::GitChanged { mark, .. } | Flaw::PersonChanged { mark, .. } => Ok(Whole::Git { what, mark }),
        _ => bail!(what),
    }
}

/// Файл места `файл:строка`.
pub fn file(place: &str) -> &str {
    let line = place.rsplit_once(':').filter(|(_, n)| n.starts_with(|c: char| c.is_ascii_digit()));
    line.map_or(place, |(file, _)| file)
}

/// Когда повторить ревью, которому помешал лимит или сбой: `tries` — сколько раз уже не вышло.
pub fn again(error: &str, tries: usize, now: Timestamp) -> Timestamp {
    // Лимит сам называет время сброса.
    if let Some(at) = error.split_once("resets ").and_then(|(_, t)| pace::reset(t, now)) {
        return at + SignedDuration::from_mins(1);
    }
    now + SignedDuration::from_mins(AGAIN[tries.min(AGAIN.len() - 1)])
}
