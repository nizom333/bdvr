//! Как ведётся очередь: значения, с которыми её запустили. Живут на доске, поэтому правка файла
//! настроек идущую очередь не меняет; исключения применяет `revise`.

use std::path::{Path, PathBuf};

use anyhow::Result;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::board::{Board, Demand};
use crate::config::{self, Stamp};
use crate::engine::Patience;
use crate::flow::Flow;
use crate::forest::Target;
use crate::hours::{self, HOURS, Habits, Week};
use crate::kinds::{Answer, Kind, Rule, Rules};
use crate::rate::Picks;
use crate::review;
use crate::settings::{
    self, CAP, CAP_TOKENS, CAP_TOKENS_BUG, Checks, Layer, MIN_FREE, Origin, Session, Value, WEEK_LIMIT,
};
use crate::work::Work;
use crate::{tasks, words};

/// Запись о запуске на доске.
pub const KEY: &str = "how";

/// Запись доски: личный файл настроек, с которым согласился человек (`config::Stamp`). Как и
/// отпечаток git, одна на проект и живёт между запусками.
pub const PERSON: &str = "person";

/// Запись доски: несогласованные содержимые личного файла, которые прочли `run` и `resume`.
pub const LOADED: &str = "person loaded";

fn cap() -> u32 {
    CAP
}

fn cap_tokens() -> u32 {
    CAP_TOKENS
}

fn cap_tokens_bug() -> u32 {
    CAP_TOKENS_BUG
}

fn min_free() -> u32 {
    MIN_FREE
}

fn week_limit() -> u32 {
    WEEK_LIMIT
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct How {
    /// `tasks.store`. Со значением запуска: под идущей очередью хранилище не меняется.
    #[serde(default)]
    pub store: tasks::Kind,
    pub parallel: u8,
    /// `queue.ahead`.
    #[serde(default)]
    pub ahead: bool,
    pub ask: bool,
    /// `queue.hours`.
    #[serde(default)]
    pub hours: Week,
    /// `queue.present`, `queue.hold_questions`, `queue.awake` и `queue.plugged`.
    #[serde(default)]
    pub habits: Habits,
    /// `queue.accept_changes`.
    #[serde(default)]
    pub accept_changes: bool,
    /// «Звать меня» из окна: сильнее файла человека и живёт, пока проект не запретил (`call`).
    #[serde(default)]
    pub called: Option<bool>,
    /// «Звать меня: всегда»: план и остановка перед слиянием у каждой задачи без своего режима.
    #[serde(default)]
    pub always: bool,
    /// Остановки по видам задач: что вышло из выбора человека и файлов.
    #[serde(default)]
    pub rules: Rules,
    /// Правила, которые человек выбрал для этого проекта на доске: вместо его файла (`call_rules`).
    #[serde(default)]
    pub chosen_rules: Option<Rules>,
    /// Что из `rules` сказал файл проекта: его правила в чужой ветке могут быть другими (`rerule`).
    #[serde(default)]
    pub project_rules: Rules,
    /// `queue.land_groups`. Со значением запуска: `resume` ветку посреди работы не перенаправляет.
    #[serde(default)]
    pub land_groups: bool,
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
    /// `git.*`.
    #[serde(default)]
    pub flow: Flow,
    /// Что было открыто в папке проекта при запуске (`Work::place`): оттуда прочитан файл проекта. `None` — записала
    /// прежняя версия или это не репозиторий.
    #[serde(default)]
    pub open: Option<String>,
    #[serde(default)]
    pub pace: bool,
    #[serde(default = "week_limit")]
    pub week_limit: u32,
    #[serde(default = "cap")]
    pub cap: u32,
    #[serde(default = "cap_tokens")]
    pub cap_tokens: u32,
    #[serde(default = "cap_tokens_bug")]
    pub cap_tokens_bug: u32,
    #[serde(default = "min_free")]
    pub min_free: u32,
    #[serde(default)]
    pub fresh_above: Option<u32>,
    #[serde(default)]
    pub patience: Patience,
    #[serde(default)]
    pub checks: Checks,
    #[serde(default)]
    pub session: Session,
    #[serde(default)]
    pub quiet: bool,
    /// `queue.call_command`: что ещё запустить вместе с уведомлением.
    #[serde(default)]
    pub call_command: Option<String>,
    /// Папка аккаунта, на котором начата очередь; `None` — запись старше этого поля.
    #[serde(default)]
    pub account: Option<PathBuf>,
    /// Что о `queue.parallel`, `queue.ask` и `queue.week_limit` говорили настройки, когда их смотрели в последний раз:
    /// `revise` применяет только то, что с тех пор изменилось, и не затирает флаги запуска.
    #[serde(default)]
    set_parallel: Option<u8>,
    #[serde(default)]
    set_ask: Option<bool>,
    #[serde(default)]
    set_week_limit: Option<u32>,
    /// `queue.accept_changes`: что вышло из файлов и что в них сказал сам человек.
    #[serde(default)]
    set_accept: Option<(bool, Option<bool>)>,
    /// То же без файла проекта: что сказал сам человек.
    #[serde(default)]
    set_own_week_limit: Option<u32>,
    /// `--week-limit` запуска: выше него правка файла проекта предел не поднимет.
    #[serde(default)]
    flag_week_limit: Option<u32>,
}

/// Значение ключа из таблицы: ключи здесь свои, неизвестного среди них нет.
fn value(key: &str, layers: &[Layer]) -> Value {
    settings::find(key).map_or(Value::Unset, |entry| settings::resolve(entry, layers).0)
}

fn parallel(layers: &[Layer]) -> u8 {
    value("queue.parallel", layers).int().and_then(|n| n.try_into().ok()).unwrap_or(1)
}

fn limit_of_week(layers: &[Layer]) -> u32 {
    value("queue.week_limit", layers).int().unwrap_or(WEEK_LIMIT)
}

/// Предел, который человек назвал сам, без файла проекта.
fn own_limit_of_week(files: &[Layer]) -> u32 {
    let own: Vec<Layer> = files.iter().filter(|l| l.origin() != Origin::Project).cloned().collect();
    limit_of_week(&own)
}

/// Что файлы говорят о `queue.accept_changes`: итог и слово самого человека.
fn accepting(files: &[Layer]) -> (bool, Option<bool>) {
    let entry = settings::find("queue.accept_changes").ok();
    let own = entry.and_then(|e| settings::written(files, Origin::Person, e));
    (value("queue.accept_changes", files).on(), own.map(|v| v.on()))
}

/// Проект сам выключил `queue.accept_changes`.
fn forbidden(files: &[Layer]) -> bool {
    let entry = settings::find("queue.accept_changes").ok();
    entry.and_then(|e| settings::written(files, Origin::Project, e)).is_some_and(|v| !v.on())
}

/// Запись доски: «Звать меня» этого проекта. Переживает очередь: следующий `run` без флага берёт её.
pub const CALL: &str = "call";

/// Запись доски: выбрано «всегда».
pub const ALWAYS: &str = "call always";

/// Почему очередь не станет принимать сама.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Uncalled {
    /// Файл проекта велит ждать человека.
    Project,
    /// Без ревью всей работы убранный тест никто не увидит.
    NoReview,
}

/// Человек выбрал, звать ли его (`accept` — не звать). Очередь на доске берёт это сразу: ворота
/// читают её запись перед каждой задачей.
pub fn call(board: &Board, files: &[Layer], accept: bool, always: bool) -> Result<Option<Uncalled>> {
    let accept = accept && !always;
    let how = board.note::<How>(KEY)?;
    if let Some(why) = uncalled(how.as_ref(), files, accept) {
        return Ok(Some(why));
    }
    board.put(CALL, &Some(accept))?;
    board.put(ALWAYS, &always)?;
    if let Some(mut how) = how {
        (how.called, how.accept_changes, how.always) = (Some(accept), accept, always);
        board.put(KEY, &how)?;
    }
    board.tell(Timestamp::now(), None, words::called(accept, always))?;
    Ok(None)
}

/// Запись доски: правила по видам задач, которые человек выбрал для этого проекта. Как и `CALL`, переживает очередь.
pub const RULES: &str = "call rules";

/// Человек выбрал, где останавливать задачи каждого вида; `None` — снова по его файлу. Отдаёт действующие
/// правила: остановки файла проекта остаются. Идущей очереди их передают поручением `Demand::Rules`.
pub fn call_rules(board: &Board, files: &[Layer], chosen: Option<Rules>) -> Result<Rules> {
    board.put(RULES, &chosen)?;
    let how = board.note::<How>(KEY)?;
    // Какая ветка открыта, здесь не видно: снимает остановки проекта только `resume`.
    let project = settings::rules_of(files, Origin::Project);
    let project = how.as_ref().map_or(project.clone(), |how| how.project_rules.strictest(&project));
    let (rules, kept) = settings::rules_over(files, chosen.as_ref(), &project);
    if let Some(mut how) = how {
        (how.chosen_rules, how.rules, how.project_rules) = (chosen, rules.clone(), project);
        board.put(KEY, &how)?;
    }
    board.tell(Timestamp::now(), None, words::RULES_CHOSEN)?;
    for line in &kept {
        board.tell(Timestamp::now(), None, line)?;
    }
    Ok(rules)
}

/// Передаёт правила из файлов и доски идущей очереди, если у неё другие.
pub fn send_rules(board: &Board, how: &How) -> Result<()> {
    // Прежнее поручение ещё не прочитано: по самой очереди не видно, что она узнает.
    let pending = board.demands()?.iter().any(|(_, d)| matches!(d, Demand::Rules { .. }));
    if pending || board.queue()?.is_some_and(|queue| queue.rules != how.rules || queue.kept != how.project_rules) {
        board.demand(&Demand::Rules { rules: how.rules.clone(), kept: how.project_rules.clone() })?;
    }
    Ok(())
}

/// Почему «не звать» выбрать нельзя; `how` — с чем ведут очередь.
pub fn uncalled(how: Option<&How>, files: &[Layer], accept: bool) -> Option<Uncalled> {
    if accept && forbidden(files) {
        return Some(Uncalled::Project);
    }
    let unread = accept && how.is_some_and(|how| !how.review.enabled || how.no_review);
    unread.then_some(Uncalled::NoReview)
}

/// Попытки и тишина по настройкам `queue.*`.
fn patience(layers: &[Layer]) -> Patience {
    let number = |key, otherwise| value(key, layers).int().unwrap_or(otherwise);
    let usual = Patience::default();
    Patience {
        launches: number("queue.launches", usual.launches),
        fixes: number("queue.fixes", usual.fixes),
        silence: number("queue.silence", usual.silence),
        stronger: value("queue.stronger", layers).on(),
        whole_fixes: number("queue.whole_fixes", usual.whole_fixes),
        remerges: number("queue.remerges", usual.remerges),
        split: value("queue.split", layers).on(),
    }
}

/// Каким быть ревью по настройкам `review.*`.
fn rules(layers: &[Layer]) -> review::Rules {
    let word = |key| value(key, layers).text().unwrap_or_default().to_owned();
    let number = |key, otherwise| value(key, layers).int().unwrap_or(otherwise);
    review::Rules {
        enabled: value("review.enabled", layers).on(),
        model: word("review.model"),
        effort: word("review.effort"),
        rounds: number("review.rounds", review::ROUNDS),
        fixes_effort: word("review.fixes_effort"),
        budget: number("review.budget", review::BUDGET),
        small_budget: number("review.small_budget", review::SMALL_BUDGET),
        medium_budget: number("review.medium_budget", review::MEDIUM_BUDGET),
    }
}

impl How {
    /// Настройки запуска: флаг, затем файлы, затем умолчание. Чего в таблице настроек нет, —
    /// модель, ветки, ревью, — вписывает вызывающий.
    pub fn new(flags: Layer, files: Vec<Layer>) -> Self {
        let set_parallel = Some(parallel(&files));
        let set_ask = Some(value("queue.ask", &files).on());
        let set_week_limit = Some(limit_of_week(&files));
        let set_own_week_limit = Some(own_limit_of_week(&files));
        let set_accept = Some(accepting(&files));
        let flow = Flow::of(&files);
        let flag_week_limit = settings::find("queue.week_limit")
            .ok()
            .and_then(|e| settings::written(std::slice::from_ref(&flags), Origin::Flag, e))
            .and_then(|v| v.int());
        let (stops, project_rules) = (settings::rules(&files, None).0, settings::rules_of(&files, Origin::Project));
        let layers: Vec<Layer> = std::iter::once(flags).chain(files).collect();
        let number = |key, otherwise| value(key, &layers).int().unwrap_or(otherwise);
        let text = |key| value(key, &layers).text().map(str::to_owned);
        let word = |key: &str| value(key, &layers).text().unwrap_or_default().to_owned();
        let by_level = |section: &str| ["simple", "medium", "hard"].map(|level| word(&format!("{section}.{level}")));
        // `auto` из файла и по умолчанию — это «по настройкам уровней»; названное флагом — как есть.
        let flagged = settings::find("queue.effort").is_ok_and(|e| settings::resolve(e, &layers).1 == Origin::Flag);
        let effort = text("queue.effort").filter(|e| flagged || e != "auto");
        Self {
            store: tasks::Kind::of(&layers),
            parallel: parallel(&layers),
            ahead: value("queue.ahead", &layers).on(),
            ask: value("queue.ask", &layers).on(),
            hours: Week::of(HOURS, &layers),
            habits: Habits::of(&layers),
            accept_changes: value("queue.accept_changes", &layers).on(),
            land_groups: value("queue.land_groups", &layers).on(),
            prompt: text("queue.prompt").unwrap_or_default(),
            effort,
            picks: Picks {
                models: by_level("models"),
                effort: by_level("effort"),
                advisor: by_level("advisor"),
                rating: value("rate.enabled", &layers).on(),
                rater: word("rate.model"),
            },
            review: rules(&layers),
            rules: stops,
            project_rules,
            base: text("queue.base"),
            flow,
            pace: value("queue.pace", &layers).on(),
            week_limit: limit_of_week(&layers),
            cap: number("queue.cap", CAP),
            cap_tokens: number("queue.cap_tokens", CAP_TOKENS),
            cap_tokens_bug: number("queue.cap_tokens_bug", CAP_TOKENS_BUG),
            min_free: number("queue.min_free", MIN_FREE),
            fresh_above: value("queue.fresh_above", &layers).int(),
            patience: patience(&layers),
            checks: Checks::of(&layers),
            session: Session::of(&layers),
            quiet: value("queue.quiet", &layers).on(),
            call_command: text("queue.call_command"),
            set_parallel,
            set_ask,
            set_week_limit,
            set_accept,
            set_own_week_limit,
            flag_week_limit,
            ..Self::default()
        }
    }

    /// Выбор из окна поверх настроек. Запрет проекта сильнее: выбор тогда забыт.
    pub fn follow(&mut self, files: &[Layer]) {
        // Запрет проекта совпадает с умолчанием, и перемены настроек по нему не видно.
        if forbidden(files) {
            if self.called.take().is_some() {
                self.accept_changes = false;
            }
        } else if let Some(called) = self.called {
            self.accept_changes = called;
        }
    }

    /// Правила по видам из выбора на доске и файлов. Отдаёт строки об остановках, которые проект хотел снять
    /// с выбранного: о спорящих с файлом человека говорит `config::applied`.
    pub fn settle_rules(&mut self, files: &[Layer]) -> Vec<String> {
        let (rules, kept) = settings::rules(files, self.chosen_rules.as_ref());
        (self.rules, self.project_rules) = (rules, settings::rules_of(files, Origin::Project));
        if self.chosen_rules.is_some() { kept } else { Vec::new() }
    }

    /// Правила по видам при `resume`; `open` — как у `reflow`: из чужой ветки файл проекта остановки только добавляет.
    pub fn rerule(&mut self, files: &[Layer], open: Option<&str>) -> Vec<String> {
        let mut said = Vec::new();
        let (was, before) = (self.rules.clone(), self.project_rules.clone());
        said.extend(self.settle_rules(files));
        let both = before.strictest(&self.project_rules);
        if self.open.as_deref() != open && both != self.project_rules {
            self.rules = settings::rules_over(files, self.chosen_rules.as_ref(), &both).0;
            self.project_rules = both;
            said.push(words::RULES_KEPT.to_owned());
        }
        for kind in Kind::ALL {
            let [was, now] = [&was, &self.rules].map(|r| r.get(kind).unwrap_or_default());
            let mut tell = |key, was: String, now: String| {
                if was != now {
                    said.push(words::changed(key, &Value::Text(was.into()), &Value::Text(now.into())));
                }
            };
            tell(kind.key(), was.text(), now.text());
            let answer = |rule: Rule| rule.answer.unwrap_or(Answer::Wait).to_string();
            tell(kind.answer_key(), answer(was), answer(now));
        }
        if was.own != self.rules.own {
            said.push(words::KINDS_CHANGED.to_owned());
        }
        said
    }

    /// Принимает ли очередь убранные тесты и скиллы сама: только то, что потом увидит ревью всей работы.
    pub fn accepts(&self) -> bool {
        self.accept_changes && self.review.enabled && !self.no_review
    }

    /// Только называет ли очередь рискованные места. Выбор «в беде» из окна обещан лишь с ревью всей
    /// работы: он переживает запуск, а следующий может идти без ревью.
    pub fn passes_risky(&self) -> bool {
        self.accept_changes && (self.called != Some(true) || self.accepts())
    }

    /// Не запускают ли сессии тесты: только у эпика с общей веткой — у остальных нет прогона в конце.
    pub fn tests_later(&self, target: &Target) -> bool {
        self.session.tests_later && !self.no_branch && matches!(target, Target::Epic(_))
    }

    /// `resume`: берёт из настроек новые `queue.parallel`, `queue.ask`, `queue.accept_changes` и `queue.week_limit`, флаг
    /// запуска остаётся, пока файл не менялся. Ещё все `review.*`, `checks.*`, `session.*`, `queue.launches`,
    /// `queue.fixes`, `queue.silence`, `queue.stronger`, `queue.whole_fixes`, `queue.remerges`, `queue.split`,
    /// `queue.hours`, `queue.call_command` и [`Habits`]: флагов у них нет, а неверную модель или короткий срок
    /// иначе не исправить. Отдаёт строки о том, что изменилось. Порядок веток меняет `reflow`, правила видов — `rerule`.
    pub fn revise(&mut self, flag: Option<u8>, files: &[Layer]) -> Vec<String> {
        // Флага у команды нет: берётся нынешняя.
        self.call_command = value("queue.call_command", files).text().map(str::to_owned);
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
        let was_accept = self.accept_changes;
        let accept = accepting(files);
        // Флаг запуска стоит, пока настройку не тронули: слово человека «нет» отменяет и его.
        if self.set_accept.unwrap_or((false, None)) != accept {
            self.accept_changes = accept.0;
        }
        self.set_accept = Some(accept);
        self.follow(files);
        let was_limit = self.week_limit;
        let now_limit = limit_of_week(files);
        let old_limit = self.set_week_limit.map_or_else(|| seen("queue.week_limit").int(), Some);
        let now_own = own_limit_of_week(files);
        // Новое слово человека отменяет флаг; одна правка файла проекта — нет.
        if self.set_own_week_limit.unwrap_or(WEEK_LIMIT) != now_own {
            self.flag_week_limit = None;
            self.week_limit = now_limit;
        } else if old_limit != Some(now_limit) {
            self.week_limit = self.flag_week_limit.map_or(now_limit, |flag| flag.min(now_limit));
        }
        (self.set_week_limit, self.set_own_week_limit) = (Some(now_limit), Some(now_own));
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
        let hours = Week::of(HOURS, files);
        let was_hours = std::mem::replace(&mut self.hours, hours);
        if was_hours != hours {
            said.push(words::changed(HOURS, &was_hours.value(), &hours.value()));
        }
        let habits = Habits::of(files);
        let was = std::mem::replace(&mut self.habits, habits);
        for (key, was, now) in [
            (hours::PRESENT, was.present.value(), habits.present.value()),
            (hours::HOLD_QUESTIONS, Value::Bool(was.hold), Value::Bool(habits.hold)),
            (hours::AWAKE, Value::Bool(was.awake), Value::Bool(habits.awake)),
            (hours::PLUGGED, Value::Bool(was.plugged), Value::Bool(habits.plugged)),
        ] {
            if was != now {
                said.push(words::changed(key, &was, &now));
            }
        }
        if self.accept_changes != was_accept {
            let (was, now) = (Value::Bool(was_accept), Value::Bool(self.accept_changes));
            said.push(words::changed("queue.accept_changes", &was, &now));
        }
        if self.week_limit != was_limit {
            said.push(words::changed("queue.week_limit", &Value::Int(was_limit), &Value::Int(self.week_limit)));
        }
        // Флагов у них нет: после слишком короткого срока их меняют и продолжают очередь.
        let (now, now_checks) = (patience(files), Checks::of(files));
        let was = std::mem::replace(&mut self.patience, now);
        let was_checks = std::mem::replace(&mut self.checks, now_checks);
        for (key, was, now) in [
            ("queue.launches", was.launches, now.launches),
            ("queue.fixes", was.fixes, now.fixes),
            ("queue.silence", was.silence, now.silence),
            ("queue.whole_fixes", was.whole_fixes, now.whole_fixes),
            ("queue.remerges", was.remerges, now.remerges),
            ("checks.task_minutes", was_checks.task_minutes, now_checks.task_minutes),
            ("checks.final_minutes", was_checks.final_minutes, now_checks.final_minutes),
            ("checks.accept_minutes", was_checks.accept_minutes, now_checks.accept_minutes),
        ] {
            if was != now {
                said.push(words::changed(key, &Value::Int(was), &Value::Int(now)));
            }
        }
        for (key, was, now) in [("queue.stronger", was.stronger, now.stronger), ("queue.split", was.split, now.split)] {
            if was != now {
                said.push(words::changed(key, &Value::Bool(was), &Value::Bool(now)));
            }
        }
        let now = Session::of(files);
        let was = std::mem::replace(&mut self.session, now.clone());
        let tests = |later: bool| Value::Text(if later { "later" } else { "part" }.into());
        let list = |names: &[String]| match names {
            [] => Value::Unset,
            _ => Value::Text(names.join(",").into()),
        };
        let number = |n: Option<u32>| n.map_or(Value::Unset, Value::Int);
        for (key, was, now) in [
            ("session.compact", Value::Text(was.compact.into()), Value::Text(now.compact.into())),
            ("session.mcp", Value::Bool(was.mcp), Value::Bool(now.mcp)),
            ("session.keep_plugins", list(&was.keep_plugins), list(&now.keep_plugins)),
            ("session.tests", tests(was.tests_later), tests(now.tests_later)),
            ("session.build", list(&was.build), list(&now.build)),
            ("session.long_output", number(was.long_output), number(now.long_output)),
            ("review.security_stop", Value::Bool(was.security_stop), Value::Bool(now.security_stop)),
        ] {
            if was != now {
                said.push(words::changed(key, &was, &now));
            }
        }
        let text = |word: &str| Value::Text(word.to_owned().into());
        let now = rules(files);
        let was = std::mem::replace(&mut self.review, now.clone());
        let int = Value::Int;
        for (key, was, now) in [
            ("review.enabled", Value::Bool(was.enabled), Value::Bool(now.enabled)),
            ("review.model", text(&was.model), text(&now.model)),
            ("review.effort", text(&was.effort), text(&now.effort)),
            ("review.fixes_effort", text(&was.fixes_effort), text(&now.fixes_effort)),
            ("review.rounds", int(was.rounds), int(now.rounds)),
            ("review.small_budget", int(was.small_budget), int(now.small_budget)),
            ("review.medium_budget", int(was.medium_budget), int(now.medium_budget)),
            ("review.budget", int(was.budget), int(now.budget)),
        ] {
            if was != now {
                said.push(words::changed(key, &was, &now));
            }
        }
        said
    }

    /// `git.*` при `resume`; `open` — что открыто в папке проекта сейчас. Файл проекта читают оттуда, и чужая ветка молча
    /// сменила бы порядок: например, убрала бы остановку перед слиянием. Неизвестно, с чего начали, — тоже чужая.
    pub fn reflow(&mut self, files: &[Layer], open: Option<&str>) -> Vec<String> {
        let now = Flow::of(files);
        if now == self.flow {
            return Vec::new();
        }
        if self.open.as_deref() != open {
            return vec![words::flow_kept(open, self.open.as_deref())];
        }
        // Основную ветку очередь помнит с начала, а порядок без неё был бы другим: из `trunk` в `git-flow` готовое пошло бы
        // прямо в ветку выпусков, как срочное исправление.
        if self.flow.main() != now.main() {
            return vec![words::flow_rebased(self.flow.main(), now.main())];
        }
        let was = std::mem::replace(&mut self.flow, now.clone());
        let text = |word: &str| Value::Text(word.to_owned().into());
        let named = |branch: &Option<String>| branch.as_deref().map_or(Value::Unset, text);
        let changes = [
            ("git.land", text(was.land.word()), text(now.land.word())),
            ("git.push", text(was.push.word()), text(now.push.word())),
            ("git.release", named(&was.release), named(&now.release)),
            (settings::SECRETS, Value::Bool(!was.trusting), Value::Bool(!now.trusting)),
        ];
        let changes = changes.into_iter().filter(|(_, was, now)| was != now);
        changes.map(|(key, was, now)| words::changed(key, &was, &now)).collect()
    }
}

/// `revise` записи на доске: изменения — в ленту и на экран вызывающего. Отдаёт запись и строки.
/// Запоминает прочитанный личный файл, если на него не соглашались. `fresh` — новый запуск: прежнее
/// прочитанное с ним не живёт.
pub fn keep_loaded(board: &Board, read: &Stamp, fresh: bool) -> Result<()> {
    let mut all: Vec<Stamp> = if fresh { Vec::new() } else { board.note(LOADED)?.unwrap_or_default() };
    let sealed = board.note::<Stamp>(PERSON)?;
    if sealed.is_some_and(|sealed| !sealed.same(read)) && !all.iter().any(|known| known.same(read)) {
        all.push(read.clone());
    }
    board.put(LOADED, &all)
}

/// Что вышло у `revise` и что в файлах настроек пропущено.
pub type Reloaded = (Option<(How, Vec<String>)>, Vec<String>);

/// `revise` с нынешними файлами настроек. Только так их берут идущей очереди: иначе прочитанное
/// осталось бы без согласия.
pub fn reload(board: &Board, home: &Path, project: &Path, parallel: Option<u8>) -> Result<Reloaded> {
    let (files, skipped, read) = config::applied(home, project);
    keep_loaded(board, &read, false)?;
    let open = Work::at(project).place()?;
    Ok((revise(board, parallel, &files, open.as_deref())?, skipped))
}

fn revise(board: &Board, flag: Option<u8>, files: &[Layer], open: Option<&str>) -> Result<Option<(How, Vec<String>)>> {
    let Some(mut how) = board.note::<How>(KEY)? else { return Ok(None) };
    let mut said = how.revise(flag, files);
    said.extend(how.reflow(files, open));
    said.extend(how.rerule(files, open));
    board.put(KEY, &how)?;
    for line in &said {
        board.tell(Timestamp::now(), None, line)?;
    }
    Ok(Some((how, said)))
}
