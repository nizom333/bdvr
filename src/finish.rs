//! Что происходит с работой, когда агент закончил: проверить, влить, закрыть задачу, убрать.
//! Модель здесь не нужна, поэтому агенту возвращается только то, что он должен исправить.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::accept::{self, Answer, Check, Prints};
use crate::board::Flaky;
use crate::config::{Personal, Stamp};
use crate::decided::Case;
use crate::dotdir;
use crate::ending::SCRIPT;
use crate::environ;
use crate::flow::{Flow, Push};
use crate::gate::Gate;
use crate::guard;
use crate::kinds::{Before, Touched};
use crate::places;
use crate::proc::{self, Cmd};
use crate::remote::{self, Sent};
use crate::review::{Blind, Finding, Look, Place, Seen};
use crate::rules;
use crate::settings::{self, Checks};
use crate::spans::Stage;
use crate::words;
use crate::work::{self, Cut, Range, Tips, Work};

/// Проверка проекта перед слиянием: её пишет человек.
pub const CHECK: &str = ".bdvr/check";

/// Сроки проверок одной задачи; умолчание — настройки `checks.*`, которых не меняли.
#[derive(Debug, Clone, Copy)]
pub struct Times {
    /// `CHECK`.
    pub check: Duration,
    /// Одна приёмочная проверка.
    pub accept: Duration,
}

impl From<Checks> for Times {
    fn from(c: Checks) -> Self {
        Self { check: minutes(c.task_minutes), accept: minutes(c.accept_minutes) }
    }
}

impl Default for Times {
    fn default() -> Self {
        Checks::default().into()
    }
}

pub fn minutes(n: u32) -> Duration {
    Duration::from_secs(u64::from(n) * 60)
}

pub(crate) fn whole_minutes(time: Duration) -> u32 {
    u32::try_from(time.as_secs() / 60).unwrap_or(u32::MAX)
}

fn unknown_is_free() -> bool {
    true
}

fn usual_minutes() -> u32 {
    settings::TASK_MINUTES
}

/// Сколько последних строк вывода видит агент: ошибка в конце, а остальное он оплатил бы.
pub(crate) const CHECK_TAIL: usize = 40;
const ACCEPT_TAIL: usize = 15;

/// Сколько раз начинать заново, если общую ветку сдвинули, пока шла проверка.
const RACES: usize = 3;

/// Что не дало влить работу.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "flaw", rename_all = "snake_case")]
pub enum Flaw {
    Uncommitted {
        files: String,
    },
    /// Общая ветка влита в работу с конфликтами; слияние оставлено в рабочей копии.
    Conflict {
        files: String,
    },
    /// В работу влит новый код общей ветки, и он менял те же файлы.
    NewCode {
        #[serde(default)]
        files: String,
    },
    /// Пока шла проверка, работа изменилась: проверено не то.
    Moved {
        files: String,
    },
    /// Тестов станет меньше или изменятся настройки проверок. Бывает нужно, но решать это не тому,
    /// кого они проверяют: за два месяца в ai-getaway тесты удаляли 2 коммита из 767.
    TestsCut {
        tests: Vec<String>,
        /// Все строки может принять и очередь (`Cut::free`): только такую работу есть смысл
        /// проверять заново, когда ей это разрешили. Запись прежней версии этого не говорит: её
        /// проверяют один раз, и ответ становится известен.
        #[serde(default = "unknown_is_free")]
        free: bool,
    },
    /// Не прошла проверка проекта; `code: None` — не уложилась в срок.
    Check {
        code: Option<i32>,
        tail: String,
        /// Срок, в который её ждали: называется, когда она в него не уложилась.
        #[serde(default = "usual_minutes")]
        minutes: u32,
        /// Файлы, которые меняли и задача, и влитый перед проверкой код общей ветки.
        #[serde(default)]
        both: String,
    },
    /// Нет поведения, которое обещает задача.
    Accept {
        what: String,
        /// Как у `Check`.
        #[serde(default)]
        both: String,
    },
    /// Задача меняет проверку проекта: проверяемый не правит проверку себе.
    CheckChanged,
    /// Общая ветка открыта у человека, и его незакоммиченные файлы мешают.
    UserFiles,
    /// Приёмочные проверки не те, что были при запуске сессии; `mark` — каковы они теперь.
    ChecksChanged {
        names: Vec<String>,
        mark: String,
    },
    /// Хуки или настройки git не те, с которыми согласился человек: git выполняет их у него, а в
    /// diff их нет. `mark` — каковы они теперь.
    GitChanged {
        names: Vec<String>,
        mark: String,
        /// Какие ключи изменились в файле настроек.
        #[serde(default)]
        keys: BTreeMap<String, Vec<String>>,
    },
    /// Личный файл настроек не тот, с которым согласился человек: он вне git, а выключить им можно и
    /// ревью. `mark` — каков он теперь.
    PersonChanged {
        what: String,
        mark: String,
    },
    /// Сломана сама приёмочная проверка.
    AcceptBroken {
        what: String,
    },
    /// Остановка: пустить работу к шагу `before` разрешает человек. `mark` — коммит, на который это
    /// разрешение: новый коммит задачи спросит снова, а чужие — нет.
    Held {
        mark: String,
        #[serde(default)]
        before: Before,
    },
    /// Проверка безопасности коммитов сессии не ответила в срок: вливать без неё решает человек.
    Unreviewed,
    /// Не смог git, bd или диск.
    Failed {
        error: String,
    },
}

impl Flaw {
    /// Дописывает к непрошедшей проверке совпавшие файлы: агент их не проверял.
    fn over(mut self, files: &str) -> Self {
        if let Self::Check { both, .. } | Self::Accept { both, .. } = &mut self {
            *both = files.to_owned();
        }
        self
    }

    /// Исправит ли это агент; остальное решает человек.
    pub fn for_agent(&self) -> bool {
        // Код выше 128 — проверку оборвал сигнал: память, сбой, kill. Кода агента это не судит.
        if let Self::Check { code: Some(code), .. } = self {
            return *code <= 128;
        }
        !matches!(
            self,
            Self::TestsCut { .. }
                | Self::CheckChanged
                | Self::UserFiles
                | Self::ChecksChanged { .. }
                | Self::GitChanged { .. }
                | Self::PersonChanged { .. }
                | Self::AcceptBroken { .. }
                | Self::Held { .. }
                | Self::Unreviewed
                | Self::Failed { .. }
        )
    }
}

impl From<anyhow::Error> for Flaw {
    fn from(e: anyhow::Error) -> Self {
        Self::Failed { error: format!("{e:#}") }
    }
}

const SHOWN: &str = "settings.json";
/// Совпавшие файлы, которые очередь проверяет сама: повторное слияние их уже не найдёт, а они
/// нужны и агенту после провала, и ревью.
const OVERLAP: &str = "overlap";

/// Коммиты влитой задачи и итог её проверок — в папке проверок, для отчёта.
pub const COMMITS: &str = "commits";
pub const CHECKS: &str = "checks";
const TOUCHED: &str = "touched";
/// Итог проверок слияния, которое вот-вот пройдёт: первой строкой — вершина задачи.
const GOING_CHECKS: &str = "checks.going";
/// Где стояла папка проекта до первой сессии: без общей ветки коммиты задачи считаются отсюда.
const FROM: &str = "from";

/// Файлы и коммиты влитой работы — для отчёта и записки следующей задаче: рабочая копия и ветка
/// уйдут. `logs` — папка проверок задачи.
pub fn record_work(work: &Work, logs: &Path, range: &Range) {
    let tips = Tips { into: range.0.clone(), task: range.1.clone() };
    let files = work.by_size(&tips).ok();
    record(logs, files, work.commits(&tips).ok());
}

/// Не записалось — отчёт обойдётся без этого.
fn record(logs: &Path, files: Option<Vec<String>>, commits: Option<String>) {
    if let Some(files) = files {
        let _ = fs::write(logs.join(TOUCHED), files.join("\n"));
    }
    if let Some(commits) = commits {
        let _ = fs::write(logs.join(COMMITS), commits);
    }
}

/// Слияние с вершиной задачи `tip` прошло, а итог его проверок записать не успели. Отложенный для
/// другой вершины — о несостоявшемся слиянии, и в отчёт не идёт.
pub fn sum_landed(logs: &Path, tip: &str) {
    let going = fs::read_to_string(logs.join(GOING_CHECKS)).unwrap_or_default();
    if let Some((_, text)) = going.split_once('\n').filter(|(of, _)| *of == tip) {
        let _ = fs::write(logs.join(CHECKS), text);
    }
}

fn summary(checked: Option<String>, acceptance: Option<String>) -> String {
    let lines: Vec<String> = checked.into_iter().chain(acceptance).collect();
    if lines.is_empty() { words::NO_CHECKS.to_owned() } else { lines.join("\n") }
}

/// Задача закрыта. Откроют снова — это будет другая работа: согласия на настройки
/// спрашиваются заново. `logs` — папка проверок задачи.
pub fn forget(logs: &Path) {
    let _ = fs::remove_file(logs.join(SHOWN));
    let _ = fs::remove_file(logs.join(OVERLAP));
}

/// Назван ли в строке этот номер задачи, а не более длинный: `shop-1` — не `shop-10` и не `shop-1.2`.
fn names_task(line: &str, issue: &str) -> bool {
    let own = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    line.match_indices(issue).any(|(i, _)| {
        let mut after = line[i + issue.len()..].chars();
        let longer = match after.next() {
            Some('.') => after.next().is_some_and(own),
            next => next.is_some_and(own),
        };
        !longer && !line[..i].chars().next_back().is_some_and(|c| own(c) || c == '.')
    })
}

/// Перед первой сессией новой работы: записанное о прежней — не о ней. Не в `forget`: после закрытия
/// это ещё читают отчёт и записка. `alone` — папка проекта, когда общей ветки нет.
pub fn anew(logs: &Path, alone: Option<&Path>) -> Result<()> {
    for name in [TOUCHED, COMMITS, CHECKS, GOING_CHECKS, FROM] {
        let _ = fs::remove_file(logs.join(name));
    }
    let Some(project) = alone else { return Ok(()) };
    // В репозитории без коммитов отсчитывать не от чего.
    let head = places::git(project, &["rev-parse", "-q", "--verify", "HEAD"]);
    if let Some(head) = head.first() {
        fs::create_dir_all(logs)
            .and_then(|()| fs::write(logs.join(FROM), head))
            .context("не записать начало работы")?;
    }
    Ok(())
}

/// Что именно проверяли: дерево кода и содержимое файла команды. Прошедшее второй раз не запускают.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proof {
    pub tree: String,
    pub script: String,
}

/// Строка о повторе, которого не было: `what` — «проверка проекта» или «полный прогон».
pub(crate) fn again(what: &str, at: &str) -> String {
    format!("{what}: то же дерево уже проверено в {at}, повтор не нужен")
}

/// Всё, что вне git и проверок.
pub trait Outside {
    /// Сказать человеку, чем закончился шаг.
    fn say(&self, text: &str);
    /// Позвать его уведомлением: сказанное само не решится, хотя работа идёт дальше.
    fn call(&self, _why: &str) {}
    fn close(&self, issue: &str) -> Result<()>;
    /// Ждёт ли шаг `_before` слова человека сейчас: метку и правила меняют и у идущей очереди.
    /// `touched` — что задача изменила; спрашивают, только когда от этого зависит ответ.
    fn stops(&self, _issue: &str, _before: Before, _touched: &dyn Fn() -> Result<Touched>) -> Result<bool> {
        Ok(false)
    }
    /// Номера остальных задач: по ним узнают чужие коммиты.
    fn neighbours(&self, _issue: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    /// Убрать Docker рабочей копии; возвращает имена убранного.
    fn undock(&self, copy: &Path) -> Result<Vec<String>>;
    /// Показать всё сделанное тому, кто этого не писал.
    fn review(&self, look: &Look) -> Result<Seen, Blind>;
    /// Завести задачу о дефекте, который был и до этой работы; возвращает её ID.
    fn found(&self, finding: &Finding) -> Result<String>;
    /// Завести отложенную задачу о мелком замечании последнего круга; возвращает её ID. Повтор с той же отметкой
    /// `mark` возвращает уже заведённую. Ошибка держит слияние: иначе замечание пропало бы.
    fn put_off(&self, _finding: &Finding, _mark: &str) -> Result<String> {
        bail!("мелкие замечания ревью записывать некуда")
    }
    /// В какой задаче это уже прошло. Не прошедшее не вспоминают.
    fn proven(&self, proof: &Proof) -> Option<String>;
    /// Записать, чем кончился запуск.
    fn prove(&self, proof: &Proof, passed: bool);
    /// Проверка упала и прошла на том же коде; `tail` — конец вывода падения.
    fn flaky(&self, tail: &str);
    /// Все такие падения, от старых к новым.
    fn flakes(&self) -> Vec<Flaky>;
    /// Человек согласился с новыми проверками: впредь сверять с этими отпечатками.
    fn reseal(&self, prints: &Prints);
    /// Приёмочные проверки задачи отложены до конца эпика: до него их отпечатки хранят. Не
    /// записалось — ошибка: незапущенных проверок никто не хватился бы.
    fn postponed(&self, _issue: &str, _prints: &Prints) -> Result<()> {
        bail!("отпечатки отложенных проверок хранить негде")
    }
    /// Проверка прошла и начато слияние (`false` — общую ветку передвинули, проверяем снова).
    fn merging(&self, _on: bool) {}
    /// Идут приёмочные проверки задачи.
    fn accepting(&self) {}
    /// Чем занят конец эпика или группы; `None` — ничем.
    fn stage(&self, _stage: Option<Stage>) {}
    /// То же о хуках и настройках git: этот отпечаток — один на проект.
    fn reseal_git(&self, prints: &Prints);
    /// То же о личном файле настроек, тоже один на проект.
    fn reseal_person(&self, stamp: &Stamp);
    /// Человек согласился с тем, что прочли `run` или `resume` (`Personal::loaded`).
    fn heeded_person(&self, loaded: &Stamp);
    /// Очередь влила это в общую ветку.
    fn forwarded(&self, range: Range);
    /// Проверки прошли, и сейчас общая ветка сдвинется на эту работу. Очередь могут убить раньше, чем она запишет слияние, и
    /// повтор узнает своё только отсюда: журнал самой ветки может переписать и агент.
    fn forwarding(&self, _range: &Range) {}
    /// Слияние с этим концом, которое очередь начала, а записать не успела.
    fn unrecorded(&self, _to: &str) -> Option<Range> {
        None
    }
    /// Всё, что она влила раньше, от старого к новому.
    fn ranges(&self) -> Vec<Range>;
    /// Работа целиком влита в основную ветку `base`. Прошла ли она там полный прогон, говорит `fit`: влить мог и сервер.
    fn landed(&self, _base: &str, _range: Range) {}
    /// Это очередь решила без человека.
    fn decided(&self, _case: Case) {}
    /// Этот коммит прошёл полный прогон.
    fn fit(&self, _commit: &str) {}
    /// Эти изменения задачи очередь приняла без человека: их посмотрит ревью всей работы. `at` —
    /// диапазон коммитов задачи `от..до`.
    fn accepted(&self, _lines: &[String], _at: &str) -> Result<()> {
        Ok(())
    }
    /// Эти файлы меняли и задача, и общая ветка, а слитое проверила только очередь: ревью всей
    /// работы посмотрит, не противоречат ли правки друг другу. `at` — диапазон коммитов задачи.
    fn overlapped(&self, _files: &str, _at: &str) -> Result<()> {
        Ok(())
    }
    /// Эти места в `range` человека просят прочесть.
    fn look(&self, _places: &[Place], _range: Range) {}
    /// Здесь в `range` сделано сверх задачи: человеку показывают в итоге, работу это не держит.
    fn beyond(&self, _places: &[Place], _range: Range) {}
}

/// Чем кончилась проверка, начатая до разрешения вливать.
pub struct Ahead(Result<Judged, Flaw>);

/// Код, прошедший проверку проекта.
struct Judged {
    tips: Tips,
    /// Файлы, совпавшие с общей веткой.
    overlap: String,
    /// Что принято без человека.
    accepted: Vec<String>,
    /// Итог проверки проекта для отчёта; `None` — проверки у проекта нет.
    checked: Option<String>,
}

/// Строка, ждущая человека, и может ли её принять очередь (`Cut::free`).
type Held = (String, bool);

/// Работа одной задачи, которую пора довести до конца.
#[derive(Debug, Clone)]
pub struct Finish {
    pub project: PathBuf,
    /// `None` — общей ветки нет, задачу делали прямо в папке проекта.
    pub work: Option<Work>,
    pub issue: String,
    /// Папка приёмочных проверок всех проектов.
    pub accept: PathBuf,
    /// Куда писать полный вывод шагов.
    pub logs: PathBuf,
    /// На что человек уже согласился: удалённые и пропущенные тесты, изменённые настройки проверок.
    pub agreed: Vec<String>,
    /// `queue.accept_changes`, и ревью всей работы будет: убранные тесты и скиллы очереди человека
    /// не ждут.
    pub accept_changes: bool,
    /// Сессии запретили запускать тесты (`session.tests: later`): об этом говорит лента.
    pub tests_later: bool,
    /// Приёмочные проверки пройдут один раз, в конце эпика: здесь только сверяются отпечатки.
    pub accept_later: bool,
    /// Отпечатки приёмочных проверок на момент запуска сессии; `None` — их не запоминали.
    pub sealed: Option<Prints>,
    /// Хуки и настройки git, с которыми согласился человек (`work::git_prints`), одни на проект.
    pub git: Option<Prints>,
    /// Личный файл настроек, с которым согласился человек; `None` — не сверять.
    pub person: Option<Personal>,
    pub times: Times,
    /// Порядок веток: при `git.push: all` общая уходит на сервер вместе с каждой задачей.
    pub flow: Flow,
    /// Закрыта — проверить проект сейчас, а остальное, когда разрешат.
    pub gate: Arc<Gate>,
    /// Код писал человек, и здесь название задачи: незакоммиченное очередь коммитит с ним сама.
    pub by_person: Option<String>,
}

impl Finish {
    /// Доводит работу до закрытой задачи. Повтор после сбоя безопасен: влитое вливается снова
    /// без следа.
    /// `ahead` — что проверено, пока ждали разрешения вливать.
    pub fn run(&self, ahead: Option<Ahead>, out: &dyn Outside) -> Result<(), Flaw> {
        let stirred = self.gate.wait().ok_or_else(dropped)?;
        self.logs_ready()?;
        // До первой команды git: настройки репозитория решают, что ещё она выполнит.
        let now = self.untouched(out)?;
        let Some(work) = &self.work else {
            let hold = |before| {
                let head = places::git(&self.project, &["rev-parse", "HEAD"]).join("");
                let same = |seen: &str| self.only_others(seen, &head, out);
                self.hold(before, &head, &same, &|| self.touched_alone(&head), out)
            };
            hold(Before::Check)?;
            hold(Before::Accept)?;
            let accepted = self.accept(&self.project, None, out)?;
            hold(Before::Merge)?;
            self.record_alone();
            self.sum_up(&summary(None, accepted));
            return Ok(out.close(&self.issue)?);
        };
        let work = &Work { agreed: now.map(Arc::new), ..work.clone() };
        if let Some(title) = &self.by_person {
            work.commit_all(&self.issue, title)?;
        }
        let early = ahead.map_or(Ok(None), |a| self.still(work, a, stirred, out))?;
        self.merge(work, early, out)?;
        out.close(&self.issue)?;
        if self.tests_later {
            let tip = work.tip()?;
            let has = |file| work.project_file(&tip, file).map(|found| found.is_some());
            out.say(&words::tests_later(has(SCRIPT)? || has(CHECK)?));
        }
        if self.accept_later {
            let count = accept::list(&self.accept, &self.project, &self.issue)?.len();
            if count > 0 {
                out.say(&words::accept_later(count));
            }
        }
        forget(&self.logs);
        // Работа влита и задача закрыта: оставшийся мусор — не повод звать человека.
        match out.undock(&work.dir(&self.issue)) {
            Ok(names) if names.is_empty() => {}
            Ok(names) => out.say(&format!("убран Docker задачи: {}", names.join(", "))),
            Err(e) => out.say(&format!("Docker задачи не убран: {e:#}")),
        }
        if let Err(e) = work.tidy(&self.issue, &|text| out.say(text)) {
            out.say(&format!("рабочая копия осталась: {e:#}"));
        }
        if self.flow.push == Push::All
            && let Err(e) = self.deliver(work, out)
        {
            out.say(&words::unsent(&work.into, &format!("{e:#}")));
        }
        Ok(())
    }

    /// Отправляет общую ветку. Чужое в ней забирает конец спецификации: там слитое и проверят.
    fn deliver(&self, work: &Work, out: &dyn Outside) -> Result<()> {
        // Проверки выполняли код задачи, а адрес сервера — тоже настройка git.
        self.untouched(out).map_err(|flaw| anyhow!(words::flaw(&flaw)))?;
        if let Sent::Held(found) = remote::share(work, &self.flow, &|text| out.say(text))? {
            out.call(&words::held_call(&work.into, &found));
        }
        Ok(())
    }

    fn logs_ready(&self) -> Result<()> {
        fs::create_dir_all(&self.logs).with_context(|| format!("не создать {}", self.logs.display()))
    }

    /// Есть ли что проверять, не дожидаясь разрешения: приёмочные проверки ждут его всегда.
    pub fn starts_early(&self) -> bool {
        let script = |w: &Work| w.project_file(&w.tip()?, CHECK);
        self.work.as_ref().is_some_and(|w| script(w).is_ok_and(|s| s.is_some()))
    }

    /// Проверяет проект, пока вливать ещё нельзя. Ответ — для `run`: провал ждёт разрешения вместе
    /// с успехом, потому что его причину агент мог уже исправить.
    pub fn ahead(&self, out: &dyn Outside) -> Option<Ahead> {
        let work = self.work.as_ref().filter(|_| self.gate.is_shut())?;
        let judge = || {
            self.logs_ready()?;
            let now = self.untouched(out)?;
            self.judge(&Work { agreed: now.map(Arc::new), ..work.clone() }, out)
        };
        Some(Ahead(judge()))
    }

    /// Проверяет проект на том, что человек сохранил в рабочей копии, не коммитя и не вливая: прошёл ли он и
    /// конец вывода. `None` вместо ответа — проверять нечем. Приёмочных здесь нет: они убирают из копии
    /// незакоммиченное.
    pub fn trial(&self, stop: &std::sync::atomic::AtomicBool, out: &dyn Outside) -> Result<(Option<bool>, String)> {
        let Some(work) = &self.work else { return Ok((None, String::new())) };
        self.logs_ready()?;
        // Проверка выполняет код из копии, а настройки git решают, что запустит он сам.
        let now = self.untouched(out).map_err(|flaw| anyhow!(words::flaw(&flaw)))?;
        let work = Work { agreed: now.map(Arc::new), ..work.clone() };
        let Some((_, script)) = work.project_file(&work.tip()?, CHECK)? else { return Ok((None, String::new())) };
        let (file, log) = (self.logs.join("try.sh"), self.logs.join("try.log"));
        // От очереди, которую убили посреди такой проверки.
        proc::end_orphan(&log, &file.display().to_string())?;
        fs::write(&file, script).context("не записать проверку проекта")?;
        let code = proc::stoppable(&self.check_cmd(&work, &file, &work.dir(&self.issue)), &log, stop)?;
        Ok(match code {
            Some(0) => (Some(true), String::new()),
            Some(_) => (Some(false), tail(&log, CHECK_TAIL)),
            None => (Some(false), words::late(whole_minutes(self.times.check), "checks.task_minutes")),
        })
    }

    /// Годится ли проверенное заранее. `None` — проверять с начала: агент за это время изменил
    /// работу, или общая ветка ушла вперёд.
    fn still(&self, work: &Work, ahead: Ahead, stirred: bool, out: &dyn Outside) -> Result<Option<Judged>, Flaw> {
        let judged = ahead.0;
        // До кода проверка не дошла: терять нечего.
        let Some(seen) = self.gate.seen() else { return Ok(None) };
        let tips = work.tips(&self.issue)?;
        let old = match &judged {
            // Агент мог и убрать лишнее, не сделав коммита.
            Err(Flaw::Uncommitted { .. } | Flaw::Conflict { .. }) => stirred,
            _ if stirred => work.moved(&self.issue, &seen)?,
            // Не разбуженная сессия файлов не меняла: их оставила сама проверка, и скажет об этом `Moved`.
            _ => tips.task != seen,
        };
        if old {
            if let Err(Flaw::NewCode { files }) = &judged {
                // Влито, и второй раз слияние об этих файлах не скажет: пусть о них знает ревью.
                self.keep_overlap(files.split(", "))?;
            }
            out.say(words::CHECK_OUTDATED);
            return Ok(None);
        }
        Ok(Some(judged?).filter(|j| j.tips.into == tips.into))
    }

    /// Всё, что решается по коду работы, вместе с проверкой проекта.
    fn judge(&self, work: &Work, out: &dyn Outside) -> Result<Judged, Flaw> {
        let settled = work.settle(&self.issue);
        // И после отказа: слияние двигает ветку раньше, чем возвращает работу.
        self.gate.saw(&work.tips(&self.issue)?.task);
        let (tips, both) = settled?;
        let overlap = self.overlap(work, &tips, &both, out)?;
        let (cut, accepted, unread) = self.unagreed(work, &tips)?;
        unread.iter().for_each(|line| out.say(line));
        if !cut.is_empty() {
            let (tests, free): (Vec<_>, Vec<_>) = cut.into_iter().unzip();
            return Err(Flaw::TestsCut { tests, free: free.iter().all(|f| *f) });
        }
        // Список переменных и настройки проекта — тоже часть проверок: своей строкой задача
        // выдала бы себе токен или выключила бы их.
        if work.rewrites(&tips, &[CHECK, SCRIPT, environ::FILE, settings::PROJECT])? {
            return Err(Flaw::CheckChanged);
        }
        // Настройки читаются с диска, а не из git: `.BDV/config.json` ляжет в ту же папку, а ссылка
        // на месте самой папки заслонила бы настройки из другой.
        let folders = [dotdir::DIR, dotdir::OLD].map(str::to_owned);
        for path in dotdir::names(settings::PROJECT).iter().chain(&folders) {
            if work.touches(&tips, path)? {
                return Err(Flaw::CheckChanged);
            }
        }
        // Последним перед запуском: смотреть работу, которую отсюда вернут агенту, человеку незачем.
        self.hold_tips(Before::Check, work, &tips, out)?;
        let mut checked = None;
        if let Some((_, script)) = work.project_file(&tips.into, CHECK)? {
            let at = work.dir(&self.issue);
            checked = Some(self.check(work, &script, &tips, &at, out).map_err(|f| f.over(&overlap))?);
        }
        Ok(Judged { tips, overlap, accepted, checked })
    }

    fn merge(&self, work: &Work, mut early: Option<Judged>, out: &dyn Outside) -> Result<(), Flaw> {
        let copy = work.dir(&self.issue);
        let mut told = Vec::new();
        for race in 1..=RACES {
            let judged = early.take().map_or_else(|| self.judge(work, out), Ok)?;
            let Judged { tips, overlap, accepted, checked } = judged;
            self.hold_tips(Before::Accept, work, &tips, out)?;
            // Только с разрешения: приёмка убирает за собой правки в копии, а с ними убрала бы и
            // начатое проснувшимся агентом.
            let acceptance = self.accept(&copy, Some(work), out).map_err(|f| f.over(&overlap))?;
            // Проверки выполняют код задачи: он мог дотянуться до хуков уже после сверки.
            self.untouched(out)?;
            // Проверки шли минуты: вливается только то, что они видели.
            let files = work.dirty(&copy)?;
            if !files.is_empty() || work.tips(&self.issue)?.task != tips.task {
                return Err(Flaw::Moved { files });
            }
            let agreed = self.hold_tips(Before::Merge, work, &tips, out)?;
            // До слияния: после обрыва сразу за ним этих строк было бы уже не узнать.
            let fresh: Vec<String> = accepted.into_iter().filter(|line| !told.contains(line)).collect();
            if !fresh.is_empty() {
                out.accepted(&fresh, &format!("{}..{}", tips.into, tips.task))?;
                fresh.iter().for_each(|line| out.say(&words::accepted_change(line)));
                out.decided(Case::Accepted { into: work.into.clone(), lines: fresh.clone() });
                told.extend(fresh);
            }
            if !overlap.is_empty() {
                out.overlapped(&overlap, &format!("{}..{}", tips.into, tips.task))?;
            }
            let range = (tips.into.clone(), tips.task.clone());
            let seen = RefCell::new(None);
            // Ещё раз — перед самой командой: настройки мог сменить и кто-то со стороны.
            let sure = || self.untouched(out).map(|now| *seen.borrow_mut() = now);
            out.merging(true);
            let moves = range.0 != range.1;
            let sum = summary(checked, acceptance);
            if moves {
                // До сдвига: после обрыва сразу за ним проверки помнить будет некому.
                let _ = fs::write(self.logs.join(GOING_CHECKS), format!("{}\n{sum}", range.1));
                out.forwarding(&range);
            }
            if work.forward(&tips, &sure)? {
                // Общая ветка уже стояла на этой работе — это может быть повтор после обрыва.
                // Повтор после обрыва разницы уже не видит: её помнит незаконченная запись.
                let landed = if moves { Some(range.clone()) } else { out.unrecorded(&tips.task) };
                // Отчёт — раньше `forwarded`: по той записи после обрыва судят, что записано всё.
                if let Some(landed) = &landed {
                    record_work(work, &self.logs, landed);
                }
                self.sum_up(&sum);
                if let Some(landed) = landed {
                    // Своей работы после обрыва уже не видно, и остановки не было: о согласии говорит прежняя отметка.
                    let agreed = agreed || !moves && self.agreed.iter().any(|a| Before::Merge.agreed(a).is_some());
                    // Раньше `forwarded`, как и отчёт.
                    if !agreed && self.by_person.is_none() {
                        out.decided(Case::Merged { into: work.into.clone(), to: landed.1.clone() });
                    }
                    out.forwarded(landed);
                }
                if moves {
                    out.say(&format!("влита в {}: {}..{}", work.into, &range.0[..8], &range.1[..8]));
                }
                if let Some(seen) = seen.take() {
                    absorb(work, seen, &out.ranges(), out);
                }
                return Ok(());
            }
            // Назад к проверке — только перед новой попыткой: после последней задача встала на слиянии.
            if race < RACES {
                out.merging(false);
            }
        }
        Err(Flaw::Failed { error: format!("ветку {} всё время кто-то двигает", work.into) })
    }

    fn hold_tips(&self, before: Before, work: &Work, tips: &Tips, out: &dyn Outside) -> Result<bool, Flaw> {
        // Ничего своего у задачи нет, или оно влито до обрыва: смотреть нечего.
        if tips.task == tips.into {
            return Ok(false);
        }
        self.hold(before, &tips.task, &|seen| work.only_caught_up(seen, tips), &|| work.shape(tips), out)
    }

    /// Встаёт перед шагом, если этого просит режим или вид задачи и согласия на эту работу нет. `same` — та же
    /// ли работа, что в коммите, на который согласились: его номер меняют и чужие коммиты. `true` — человек согласился.
    fn hold(
        &self,
        before: Before,
        mark: &str,
        same: &dyn Fn(&str) -> Result<bool>,
        touched: &dyn Fn() -> Result<Touched>,
        out: &dyn Outside,
    ) -> Result<bool, Flaw> {
        if !out.stops(&self.issue, before, touched)? {
            return Ok(false);
        }
        let commits = self.agreed.iter().filter_map(|a| before.agreed(a));
        for seen in commits.filter(|seen| seen.len() == mark.len()) {
            if seen == mark || same(seen)? {
                return Ok(true);
            }
        }
        if before == Before::Accept {
            // Путь задачи показывает, где она встала, по последней отметке.
            out.accepting();
        }
        Err(Flaw::Held { mark: mark.to_owned(), before })
    }

    /// Все ли коммиты в папке проекта после `seen` — чужие: без общей ветки туда коммитят и соседи. Чужой
    /// называет в заголовке другую задачу; неподписанный может быть и своим, о нём спросим снова.
    fn only_others(&self, seen: &str, head: &str, out: &dyn Outside) -> Result<bool> {
        let git = |args: &[&str]| places::git(&self.project, args);
        if git(&["merge-base", seen, head]) != [seen] {
            return Ok(false);
        }
        let said = git(&["log", "--format=%x1e%B", &format!("{seen}..{head}")]).join("\n");
        let others = out.neighbours(&self.issue)?;
        let foreign = |text: &str| {
            let title = text.lines().next().unwrap_or_default();
            !names_task(text, &self.issue) && others.iter().any(|id| names_task(title, id))
        };
        // Git не ответил — спросим снова.
        Ok(!said.is_empty() && said.split('\x1e').skip(1).all(foreign))
    }

    /// Все файлы этой задачи, совпавшие с общей веткой; `both` — из слияния, что прошло сейчас.
    /// Без проверок в очереди их проверит только агент.
    fn overlap(&self, work: &Work, tips: &Tips, both: &[String], out: &dyn Outside) -> Result<String, Flaw> {
        let file = self.logs.join(OVERLAP);
        let kept = fs::read_to_string(&file).unwrap_or_default();
        let mut all: BTreeSet<&str> = kept.lines().collect();
        if !both.is_empty() {
            let checked = work.rewrites(tips, &[CHECK])?
                || work.project_file(&tips.into, CHECK)?.is_some()
                || !self.accept_later && !accept::list(&self.accept, &self.project, &self.issue)?.is_empty();
            if !checked {
                return Err(Flaw::NewCode { files: both.join(", ") });
            }
            out.say(&words::overlapped(&both.join(", ")));
            all.extend(both.iter().map(String::as_str));
            self.keep_overlap(both.iter().map(String::as_str))?;
        }
        Ok(all.into_iter().collect::<Vec<_>>().join(", "))
    }

    fn keep_overlap<'a>(&self, files: impl Iterator<Item = &'a str>) -> Result<()> {
        let file = self.logs.join(OVERLAP);
        let kept = fs::read_to_string(&file).unwrap_or_default();
        let all: BTreeSet<String> = kept.lines().map(str::to_owned).chain(files.map(str::to_owned)).collect();
        fs::write(&file, all.into_iter().collect::<Vec<_>>().join("\n")).context("не записать совпавшие файлы")
    }

    /// Сверяет хуки и настройки git с согласованными; отдаёт, каковы они сейчас.
    fn untouched(&self, out: &dyn Outside) -> Result<Option<Prints>, Flaw> {
        let agreed = |mark: &str| self.agreed.iter().any(|a| a == mark);
        let git = self.git.as_ref();
        let git = git.map(|sealed| same_git(&self.project, self.work.as_ref(), sealed, &agreed, out)).transpose()?;
        if let Some(person) = &self.person {
            same_person(person, &agreed, out)?;
        }
        Ok(git)
    }

    /// Проверка проекта, взятая из общей ветки: в своей агент мог бы её ослабить.
    /// Итог проверок прошедшей задачи — в отчёт. Не записался — отчёт обойдётся без него.
    /// Без общей ветки сделанное задачей — всё, что легло в папку проекта с начала её первой сессии.
    fn record_alone(&self) {
        let Ok(from) = fs::read_to_string(self.logs.join(FROM)) else { return };
        let git = |args: &[&str]| places::git(&self.project, args).join("\n");
        let range = format!("{from}..HEAD");
        let files = work::largest(&git(&["diff", "-z", "-M", "--numstat", &range])).ok();
        record(&self.logs, files, Some(git(&["log", "--oneline", "--no-decorate", "--no-merges", &range])));
    }

    /// Что задача изменила к этой минуте, вместе с незакоммиченным.
    pub fn so_far(&self) -> Result<Touched> {
        if let Some(work) = &self.work {
            return work.so_far(&self.issue);
        }
        if places::git(&self.project, &["rev-parse", "HEAD"]).is_empty() {
            return self.touched_alone("");
        }
        // В эту папку пишет агент: фильтр, на который человек не соглашался, git здесь не выполнит.
        let agreed = Some(Arc::new(self.git.clone().unwrap_or_default()));
        let work = Work { agreed, ..Work::at(&self.project) };
        let mut touched = self.touched_alone(&work.snapshot(&self.project)?)?;
        touched.paths.extend(work.new_files(&self.project)?);
        Ok(touched)
    }

    /// Что задача изменила без общей ветки; `head` пуст в папке без git — там судят только по самой задаче.
    fn touched_alone(&self, head: &str) -> Result<Touched> {
        if head.is_empty() {
            // Начало записано — значит git здесь есть и сейчас не ответил: молча влить нельзя.
            ensure!(!self.logs.join(FROM).exists(), "git не назвал коммит в папке проекта");
            return Ok(Touched::default());
        }
        match fs::read_to_string(self.logs.join(FROM)) {
            Ok(from) => Work::at(&self.project).shape(&Tips { into: from.trim().to_owned(), task: head.to_owned() }),
            // Репозиторий начинался пустым: всё в нём — работа очереди.
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let args = ["-c", "core.quotePath=false", "ls-tree", "-r", "--full-tree", "--name-only", head];
                let paths = places::git(&self.project, &args);
                ensure!(!paths.is_empty(), "git не назвал файлы проекта");
                Ok(Touched { paths, checks: false })
            }
            Err(e) => Err(e).context("не прочитать, с чего начата работа"),
        }
    }

    fn sum_up(&self, text: &str) {
        let _ = fs::write(self.logs.join(CHECKS), text);
    }

    /// Отдаёт строку о прошедшей проверке.
    fn check(&self, work: &Work, script: &str, tips: &Tips, at: &Path, out: &dyn Outside) -> Result<String, Flaw> {
        let tree = work.clean_tree(at)?;
        // Скрипт, читающий BDV_TASK или BDV_INTO, при том же тексте проверяет разное: полный
        // прогон этих переменных не получает. Такую проверку не записываем и не вспоминаем.
        let proof = tree.clone().filter(|_| !script.contains("BDV_"));
        let proof = proof.map(|tree| Proof { tree, script: script.to_owned() });
        if let Some(done) = proof.as_ref().and_then(|p| out.proven(p)) {
            let line = again("проверка проекта", &done);
            out.say(&line);
            return Ok(line);
        }
        // Вне рабочей копии: там файл подменили бы, пока он выполняется.
        let file = self.logs.join("check.sh");
        fs::write(&file, script).context("не записать проверку проекта")?;
        let log = self.logs.join("check.log");
        let (mut code, mut line) = self.check_once(work, &file, &log, at, out)?;
        // Дерево стало другим, пока шла проверка, — неизвестно, что именно она видела.
        let same = || work.clean_tree(at).map(|now| now.is_some() && now == tree);
        if code.is_some_and(|c| (1..=128).contains(&c)) && same()? {
            let failed = fs::read(&log).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            // Названный файл правила сама задача: второй запуск ничего не решит, а длится до 20 минут.
            if !work.by_size(tips)?.iter().any(|f| names(&failed, f)) {
                let end = tail(&log, CHECK_TAIL);
                out.say("запускаю проверку проекта ещё раз на том же коде");
                (code, line) = self.check_once(work, &file, &log, at, out)?;
                if code == Some(0) && same()? {
                    out.say("проверка нестабильна: упала и прошла на том же коде");
                    line.push_str(" (со второго запуска)");
                    out.flaky(&end);
                }
            }
        }
        if let Some(proof) = proof
            && same()?
        {
            out.prove(&proof, code == Some(0));
        }
        let minutes = whole_minutes(self.times.check);
        if code == Some(0) {
            Ok(line)
        } else {
            Err(Flaw::Check { code, tail: tail(&log, CHECK_TAIL), minutes, both: String::new() })
        }
    }

    fn check_cmd(&self, work: &Work, file: &Path, at: &Path) -> Cmd {
        check_cmd(&self.project, file, at, self.env(Some(&work.into)), self.times.check)
    }

    fn check_once(
        &self,
        work: &Work,
        file: &Path,
        log: &Path,
        at: &Path,
        out: &dyn Outside,
    ) -> Result<(Option<i32>, String), Flaw> {
        let since = Instant::now();
        let code = proc::stoppable(&self.check_cmd(work, file, at), log, self.gate.stop())?;
        let how = code.map_or_else(
            || words::late(whole_minutes(self.times.check), "checks.task_minutes"),
            |code| verdict(Some(code)),
        );
        let line = format!("проверка проекта: {how}, {} с", since.elapsed().as_secs());
        out.say(&line);
        Ok((code, line))
    }

    /// `work` — `at` это копия задачи, а не папка человека: оставленное в ней проверкой убирается.
    fn accept(&self, at: &Path, work: Option<&Work>, out: &dyn Outside) -> Result<Option<String>, Flaw> {
        let checks = accept::list(&self.accept, &self.project, &self.issue)?;
        // До пустоты списка: удалённые все до одной — тоже правка.
        if let Some(sealed) = &self.sealed {
            let now = accept::prints(&checks);
            let names = accept::differ(sealed, &now);
            if !names.is_empty() {
                let mark = accept::mark(&now);
                if !self.agreed.contains(&mark) {
                    return Err(Flaw::ChecksChanged { names, mark });
                }
                out.reseal(&now);
            }
        }
        if self.accept_later {
            let forged: Vec<_> =
                checks.iter().filter(|c| c.changed()).map(|c| words::accept_changed(&c.name)).collect();
            if !forged.is_empty() {
                return Err(Flaw::AcceptBroken { what: forged.join("\n") });
            }
            // До слияния: влитую и закрытую после обрыва задачу иначе не проверил бы никто.
            out.postponed(&self.issue, &accept::prints(&checks))?;
            return Ok((!checks.is_empty()).then(|| words::accept_later(checks.len())));
        }
        if checks.is_empty() {
            return Ok(None);
        }
        let since = Instant::now();
        let place = Accepting {
            project: &self.project,
            at,
            work,
            env: self.env(work.map(|w| w.into.as_str())),
            logs: &self.logs,
            limit: self.times.accept,
            untouched: &|| self.untouched(out).map(drop),
        };
        // Обратной отметки нет: путь задачи берёт последнюю, и вставшая на приёмке или после неё
        // стояла бы на «проверке».
        out.accepting();
        let Accepted { missing, broken } = place.run(&checks)?;
        let line = words::acceptance("приёмка", checks.len(), missing.len() + broken.len(), since.elapsed());
        out.say(&line);
        if !broken.is_empty() {
            return Err(Flaw::AcceptBroken { what: broken.join("\n") });
        }
        if missing.is_empty() {
            Ok(Some(line))
        } else {
            Err(Flaw::Accept { what: missing.join("\n"), both: String::new() })
        }
    }

    /// Файлы влитой работы, самые изменённые первыми.
    pub fn touched(&self) -> PathBuf {
        self.logs.join(TOUCHED)
    }

    fn shown(&self) -> PathBuf {
        self.logs.join(SHOWN)
    }

    /// Урезанные тесты и изменённые настройки, на которые человек ещё не согласился: ждущие его и
    /// принятые очередью.
    #[allow(clippy::type_complexity)]
    fn unagreed(&self, work: &Work, tips: &Tips) -> Result<(Vec<Held>, Vec<String>, BTreeSet<String>)> {
        // Строка о настройках не меняется от правки к правке, поэтому рядом записано, какое
        // содержимое показано человеку, которое по счёту согласие на строку к нему относится и
        // получено ли оно. Не прочиталось — спросить заново.
        let mut shown: BTreeMap<String, (String, usize, bool)> =
            fs::read(self.shown()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut known = self.agreed.clone();
        let (mut left, mut accepted) = (Vec::new(), Vec::new());
        let (cut, unread) = work.cut_tests(tips)?;
        for Cut { line, settings, free } in cut {
            let take = self.accept_changes && free;
            if let Some(path) = settings {
                let now = work.entry(&tips.task, &path)?;
                let said = self.agreed.iter().filter(|a| **a == line).count();
                let seen = shown.entry(line.clone()).or_insert_with(|| (now.clone(), said + 1, false));
                if seen.0 != now {
                    *seen = (now, said + 1, false);
                }
                // Перед новой сессией очередь забывает согласия: прежний номер уже не набрать, а
                // одобренное содержимое остаётся одобренным.
                seen.1 = seen.1.min(said + 1);
                seen.2 |= said >= seen.1;
                if seen.2 {
                    continue;
                }
            // Согласие — на эти тесты, а не на любые следующие.
            } else if let Some(i) = known.iter().position(|k| *k == line) {
                known.remove(i);
                continue;
            }
            if take {
                accepted.push(line);
            } else {
                left.push((line, free));
            }
        }
        if !shown.is_empty() {
            let body = serde_json::to_vec(&shown).context("не записать показанные настройки")?;
            fs::write(self.shown(), body).context("не записать показанные настройки")?;
        }
        Ok((left, accepted, unread))
    }

    /// Имена переменных — от bdv: их знают уже написанные проверки.
    fn env(&self, into: Option<&str>) -> Vec<(String, String)> {
        let into = into.map(|b| ("BDV_INTO".to_owned(), b.to_owned()));
        into.into_iter().chain([("BDV_TASK".to_owned(), rules::task_branch(&self.issue))]).collect()
    }
}

/// Как запускается проверка проекта: у очереди и по нажатию в окне одинаково.
pub(crate) fn check_cmd(project: &Path, file: &Path, at: &Path, env: Vec<(String, String)>, limit: Duration) -> Cmd {
    Cmd {
        program: "sh".into(),
        args: vec![file.display().to_string()],
        only: Some(environ::added(project)),
        env: env.into_iter().map(|(k, v)| (k, Some(v.into()))).collect(),
        dir: at.to_owned(),
        timeout: limit,
    }
}

/// Где и как запускать приёмочные проверки: в копии задачи или, отложенные, в папке полного прогона.
pub(crate) struct Accepting<'a> {
    pub project: &'a Path,
    pub at: &'a Path,
    /// `at` — рабочая копия, а не папка человека.
    pub work: Option<&'a Work>,
    pub env: Vec<(String, String)>,
    pub logs: &'a Path,
    pub limit: Duration,
    /// Сверка настроек git и личного файла после каждой проверки: она выполняет код задачи.
    pub untouched: &'a dyn Fn() -> Result<(), Flaw>,
}

/// Что не прошло: по пункту на проверку, с концом её вывода.
pub(crate) struct Accepted {
    /// Поведения нет.
    pub missing: Vec<String>,
    /// Сломана или изменена сама проверка.
    pub broken: Vec<String>,
}

impl Accepting<'_> {
    pub fn run(&self, checks: &[Check]) -> Result<Accepted, Flaw> {
        let (mut missing, mut broken) = (Vec::new(), Vec::new());
        for c in checks {
            let log = self.logs.join(format!("accept-{}.log", c.name));
            let said = |why: &str| format!("- {}{why}\n{}", c.what, tail(&log, ACCEPT_TAIL));
            let before = self.work.map(|_| accept::untracked(self.at));
            let answer = c.run(self.at, &environ::added(self.project), &self.env, &log, self.limit);
            if let (Some(work), Some(before)) = (self.work, before) {
                // Иначе файлы и правки проверки сочли бы работой задачи.
                for left in accept::untracked(self.at).iter().filter(|f| !before.contains(f)) {
                    let _ = fs::remove_file(self.at.join(left));
                }
                // Убирается и тогда, когда проверка сменила настройки git: после согласия человека
                // её правки никто не снимет. Но сказать сначала о настройках.
                let git = (self.untouched)();
                let restored = work.restore(self.at);
                git?;
                restored?;
            }
            match answer? {
                Answer::Works => {}
                Answer::Missing => missing.push(said("")),
                // Тоже к человеку: верить такой проверке нельзя, а чинить её агенту не дают.
                Answer::Broken(_) if c.changed() => broken.push(words::accept_changed(&c.name)),
                Answer::Broken(code) => {
                    let how = code.map_or_else(
                        || words::late(whole_minutes(self.limit), "checks.accept_minutes"),
                        |code| verdict(Some(code)),
                    );
                    broken.push(said(&format!(" ({}: {how})", c.name)));
                }
            }
        }
        Ok(Accepted { missing, broken })
    }
}

/// Сверяет хуки и настройки git с теми, на которые согласился человек (`sealed`), и отдаёт
/// нынешние. Новое согласие (`agreed` — есть ли оно на такую отметку) сразу записывается.
pub(crate) fn same_git(
    project: &Path,
    work: Option<&Work>,
    sealed: &Prints,
    agreed: &dyn Fn(&str) -> bool,
    out: &dyn Outside,
) -> Result<Prints, Flaw> {
    let now = work::git_prints(project)?;
    compare_git(work, sealed, &now, agreed, &out.ranges())?;
    if now != *sealed {
        out.reseal_git(&now);
    }
    Ok(now)
}

/// То же для личного файла настроек.
pub(crate) fn same_person(person: &Personal, agreed: &dyn Fn(&str) -> bool, out: &dyn Outside) -> Result<Stamp, Flaw> {
    let now = Stamp::of(&person.path)?;
    for loaded in &person.loaded {
        if !person.sealed.same(loaded) && !loaded.agreed(agreed) {
            let mut what = words::person_changed(person, loaded);
            if !loaded.same(&now) {
                what = format!("{what}\n{}", words::PERSON_LOADED);
            }
            return Err(Flaw::PersonChanged { what, mark: loaded.mark() });
        }
        out.heeded_person(loaded);
    }
    if !person.sealed.same(&now) && !now.agreed(agreed) {
        return Err(Flaw::PersonChanged { what: words::person_changed(person, &now), mark: now.mark() });
    }
    if now != person.sealed {
        out.reseal_person(&now);
    }
    Ok(now)
}

/// Чем настройки `now` отличаются от согласованных; `ranges` — что влила сама очередь.
pub fn compare_git(
    work: Option<&Work>,
    sealed: &Prints,
    now: &Prints,
    agreed: &dyn Fn(&str) -> bool,
    ranges: &[Range],
) -> Result<(), Flaw> {
    let mut names = Vec::new();
    for name in accept::differ(sealed, now) {
        // Хуки под git меняет и сама очередь, вливая соседнюю задачу.
        if !work.map_or(Ok(false), |w| w.merged(&name, ranges))? {
            names.push(name);
        }
    }
    if !names.is_empty() {
        // Только о названных файлах: чужое слияние не должно отменять согласие.
        let said = names.iter().map(|n| (n.clone(), now.get(n).cloned().unwrap_or_default())).collect();
        let mark = format!("git {}", accept::mark(&said));
        if !agreed(&mark) {
            let print = |all: &Prints, n: &str| all.get(n).cloned().unwrap_or_default();
            let keys = names.iter().map(|n| (n.clone(), guard::changed_keys(&print(sealed, n), &print(now, n))));
            let keys = keys.filter(|(_, keys)| !keys.is_empty()).collect();
            return Err(Flaw::GitChanged { names, mark, keys });
        }
    }
    Ok(())
}

/// Хуки под git, которые сменило это слияние самой очереди, становятся согласованными: иначе о них
/// спросила бы следующая спецификация, которой слияния этой не видны. `seen` — что было до него.
pub(crate) fn absorb(work: &Work, seen: Prints, ranges: &[Range], out: &dyn Outside) {
    let take = || -> Result<Prints> {
        let now = work::git_prints(&work.project)?;
        let mut next = seen.clone();
        for name in accept::differ(&seen, &now) {
            if work.merged(&name, ranges)? {
                match now.get(&name) {
                    Some(print) => next.insert(name, print.clone()),
                    None => next.remove(&name),
                };
            }
        }
        Ok(next)
    };
    match take() {
        Ok(next) if next == seen => {}
        Ok(next) => out.reseal_git(&next),
        Err(e) => out.say(&words::git_unread(&e)),
    }
}

/// Ответ отброшенной проверки: движок его не читает, а в ленту он идёт, только когда очередь выходит.
fn dropped() -> Flaw {
    Flaw::Failed { error: words::CHECK_DROPPED.into() }
}

fn verdict(code: Option<i32>) -> String {
    match code {
        Some(0) => "прошла".into(),
        Some(code) => format!("не прошла, код {code}"),
        None => "не уложилась в срок".into(),
    }
}

/// Назван ли файл в выводе: путём от корня или одним именем. Лишнее совпадение не страшно —
/// работа вернётся агенту, как без повтора.
fn names(output: &str, path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let part = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    output.match_indices(name).any(|(at, _)| {
        let (before, after) = (&output[..at], &output[at + name.len()..]);
        !before.ends_with(|c: char| part(c) || c == '.') && !after.starts_with(part)
    })
}

/// Последние строки вывода.
pub(crate) fn tail(log: &Path, most: usize) -> String {
    let all = fs::read(log).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let lines: Vec<&str> = all.trim_end().lines().collect();
    let end = lines[lines.len().saturating_sub(most)..].join("\n");
    // Одна строка бывает в мегабайт — дамп или минифицированный файл: от неё — только конец.
    match end.char_indices().nth_back(TAIL_CHARS) {
        Some((at, _)) => format!("…{}", &end[at..]),
        None => end,
    }
}

/// Больше скольких знаков хвост вывода в задачу не идёт.
const TAIL_CHARS: usize = 4_000;
