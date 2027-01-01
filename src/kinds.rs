//! Правила «когда звать» по видам задач: какого вида задача и на чём её остановить. Без модели: вид
//! виден по меткам, типу и путям файлов.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::model::Issue;
use crate::rate::{self, Level};
use crate::{forest, words, work};

/// Ждать ли ответа человека на вопрос агента. Чем больше, тем строже.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Answer {
    /// Столько минут; дальше агент решает сам. Ноль — сразу.
    After(u32),
    Wait,
}

/// Слова настройки; остальное — минуты.
pub const WAIT: &str = "wait";
const NOW: &str = "now";
/// Неделя: дольше — это уже «ждать».
pub const LONGEST: u32 = 7 * 24 * 60;

impl Answer {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            WAIT => Some(Self::Wait),
            NOW => Some(Self::After(0)),
            n => n.parse().ok().filter(|n| *n <= LONGEST).map(Self::After),
        }
    }
}

impl std::fmt::Display for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Wait => f.write_str(WAIT),
            Self::After(0) => f.write_str(NOW),
            Self::After(n) => write!(f, "{n}"),
        }
    }
}

impl From<Answer> for String {
    fn from(answer: Answer) -> Self {
        answer.to_string()
    }
}

impl From<String> for Answer {
    fn from(text: String) -> Self {
        // Слово следующей версии: не поняв его, за человека не решают.
        Self::parse(&text).unwrap_or(Self::Wait)
    }
}

/// Остановки одного вида. Запись читают и прежние, и следующие версии: незнакомое поле пропускается,
/// недостающее — «не останавливать».
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    /// Перед кодом: показать план.
    pub code: bool,
    /// Перед проверкой проекта: агент работу уже сдал.
    pub check: bool,
    /// Перед приёмочными проверками.
    pub accept: bool,
    /// Перед слиянием.
    pub merge: bool,
    /// Что делать с вопросом агента; `None` — не сказано, и это `wait`.
    pub answer: Option<Answer>,
}

/// Слово настройки «остановок нет».
pub const NONE: &str = "none";
const CODE: &str = "code";
const CHECK: &str = "check";
const ACCEPT: &str = "accept";
const MERGE: &str = "merge";
/// Слова остановок в настройках, по ходу задачи.
pub const STOPS: [&str; 4] = [CODE, CHECK, ACCEPT, MERGE];

/// Шаг сданной работы, перед которым её останавливают, по ходу задачи. В записях прежних версий его нет:
/// тогда останавливали только перед слиянием.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Before {
    Check,
    Accept,
    #[default]
    Merge,
}

impl Before {
    pub const ALL: [Self; 3] = [Self::Check, Self::Accept, Self::Merge];

    /// Согласие пустить дальше коммит `commit`. Шаг назван в нём самом: разрешившему проверку слияние ещё
    /// покажут.
    pub fn consent(self, commit: &str) -> String {
        match self {
            Self::Check => format!("{CHECK} {commit}"),
            Self::Accept => format!("{ACCEPT} {commit}"),
            Self::Merge => commit.to_owned(),
        }
    }

    /// Коммит из согласия на этот шаг; `None` — оно о другом.
    pub fn agreed(self, consent: &str) -> Option<&str> {
        let commit = match self {
            Self::Check => consent.strip_prefix(CHECK)?.strip_prefix(' ')?,
            Self::Accept => consent.strip_prefix(ACCEPT)?.strip_prefix(' ')?,
            Self::Merge => consent,
        };
        // Среди согласий есть и не коммиты: названия тестов, отпечатки настроек. Отпечаток отличит длина.
        (!commit.is_empty() && commit.bytes().all(|b| b.is_ascii_hexdigit())).then_some(commit)
    }
}

impl Rule {
    /// Из слов через запятую; `None` — слово незнакомо или их нет.
    pub fn parse(text: &str) -> Option<Self> {
        let mut rule = Self::default();
        if text.trim() == NONE {
            return Some(rule);
        }
        for word in text.split(',') {
            match word.trim() {
                CODE => rule.code = true,
                CHECK => rule.check = true,
                ACCEPT => rule.accept = true,
                MERGE => rule.merge = true,
                _ => return None,
            }
        }
        Some(rule)
    }

    fn has(self) -> [(&'static str, bool); 4] {
        [(CODE, self.code), (CHECK, self.check), (ACCEPT, self.accept), (MERGE, self.merge)]
    }

    pub fn words(self) -> Vec<&'static str> {
        self.has().into_iter().filter(|(_, on)| *on).map(|(word, _)| word).collect()
    }

    /// Как записано в настройках.
    pub fn text(self) -> String {
        if self.stops() { self.words().join(",") } else { NONE.into() }
    }

    /// Есть ли хоть одна остановка.
    pub fn stops(self) -> bool {
        self.has().iter().any(|(_, on)| *on)
    }

    /// Остановки обоих и более строгий ответ на вопросы.
    #[must_use]
    pub fn join(self, other: Self) -> Self {
        Self {
            code: self.code || other.code,
            check: self.check || other.check,
            accept: self.accept || other.accept,
            merge: self.merge || other.merge,
            answer: self.answer.max(other.answer),
        }
    }

    /// Остановки, которых нет у `other`.
    #[must_use]
    pub fn beyond(self, other: Self) -> Self {
        Self {
            code: self.code && !other.code,
            check: self.check && !other.check,
            accept: self.accept && !other.accept,
            merge: self.merge && !other.merge,
            answer: None,
        }
    }
}

/// Виды, которые очередь узнаёт сама.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Simple,
    Medium,
    Hard,
    Bug,
    /// Деньги и вход.
    Money,
    Database,
    /// Тронуты проверки.
    Checks,
}

impl Kind {
    pub const ALL: [Self; 7] =
        [Self::Simple, Self::Medium, Self::Hard, Self::Bug, Self::Money, Self::Database, Self::Checks];

    /// Ключ настройки.
    pub fn key(self) -> &'static str {
        match self {
            Self::Simple => "stops.simple",
            Self::Medium => "stops.medium",
            Self::Hard => "stops.hard",
            Self::Bug => "stops.bug",
            Self::Money => "stops.money",
            Self::Database => "stops.database",
            Self::Checks => "stops.checks",
        }
    }

    /// Ключ настройки о вопросах агента.
    pub fn answer_key(self) -> &'static str {
        match self {
            Self::Simple => "answers.simple",
            Self::Medium => "answers.medium",
            Self::Hard => "answers.hard",
            Self::Bug => "answers.bug",
            Self::Money => "answers.money",
            Self::Database => "answers.database",
            Self::Checks => "answers.checks",
        }
    }

    /// О чём без разрешения именно этого вида за человека не решают.
    pub const RISKY: [Self; 3] = [Self::Money, Self::Database, Self::Checks];
}

/// Признак своего вида.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sign {
    Label(String),
    /// Файл или папка от корня проекта.
    Path(String),
}

/// Вид, который назвал человек.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Own {
    pub name: String,
    pub sign: Sign,
    #[serde(default)]
    pub rule: Rule,
}

/// Правила по видам. По умолчанию их нет.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// По ключу настройки, а не по [`Kind`]: вид следующей версии не должен ломать чтение доски.
    known: BTreeMap<String, Rule>,
    pub own: Vec<Own>,
}

/// Что задача изменила на самом деле: до кода об этом говорит только её описание.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Touched {
    pub paths: Vec<String>,
    /// Убран тест или изменены настройки проверок.
    pub checks: bool,
}

/// Что о задаче уже известно сверх её описания.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Past {
    /// С какой сложностью её запускали.
    pub begun: Option<Level>,
    /// Запускали с риском: метку агент мог снять.
    pub risky: bool,
    pub touched: Touched,
}

impl Rules {
    /// Правило вида; `None` — о нём ничего не сказано.
    pub fn get(&self, kind: Kind) -> Option<Rule> {
        self.known.get(kind.key()).copied()
    }

    pub fn set(&mut self, kind: Kind, rule: Rule) {
        self.known.insert(kind.key().into(), rule);
    }

    /// Правила человека и поверх них проекта: проект только добавляет остановки, а ждать ответа может
    /// лишь дольше.
    #[must_use]
    pub fn with(&self, project: &Self) -> Self {
        self.merged(project, |own, theirs| match (own, theirs) {
            // Решать за человека, который об этом не сказал, проект не разрешает.
            (None, Some(Answer::After(_))) => None,
            _ => own.max(theirs),
        })
    }

    /// Самое строгое из двух правил одного источника.
    #[must_use]
    pub fn strictest(&self, other: &Self) -> Self {
        self.merged(other, Ord::max)
    }

    fn merged(&self, other: &Self, answer: impl Fn(Option<Answer>, Option<Answer>) -> Option<Answer>) -> Self {
        let both = |was: Rule, new: Rule| Rule { answer: answer(was.answer, new.answer), ..was.join(new) };
        let mut all = self.clone();
        for (key, rule) in &other.known {
            let was = all.known.entry(key.clone()).or_default();
            *was = both(*was, *rule);
        }
        for new in &other.own {
            match all.own.iter_mut().find(|o| o.name == new.name && o.sign == new.sign) {
                Some(same) => same.rule = both(same.rule, new.rule),
                None => all.own.push(Own { rule: both(Rule::default(), new.rule), ..new.clone() }),
            }
        }
        all
    }

    /// Где файл проекта хотел бы ждать человека меньше, чем велел он сам: вид и что осталось.
    pub fn softer(&self, project: &Self) -> Vec<(String, Answer)> {
        let left = |own: Option<Rule>, new: Rule| {
            let own = own.and_then(|rule| rule.answer).unwrap_or(Answer::Wait);
            new.answer.filter(|new| *new < own).map(|_| own)
        };
        let known = project.known.iter().map(|(key, rule)| (key, left(self.known.get(key).copied(), *rule)));
        let own = project.own.iter().map(|new| {
            let same = self.own.iter().find(|o| o.name == new.name && o.sign == new.sign);
            (&new.name, left(same.map(|o| o.rule), new.rule))
        });
        known.chain(own).filter_map(|(name, left)| Some((name.clone(), left?))).collect()
    }

    /// Остановки человека, которые файл проекта хотел бы снять: вид и что осталось.
    pub fn kept(&self, project: &Self) -> Vec<(String, Rule)> {
        let known = project.known.iter().filter_map(|(key, rule)| Some((key, self.known.get(key)?.beyond(*rule))));
        let own = project.own.iter().flat_map(|new| {
            let same = self.own.iter().filter(move |o| o.name == new.name);
            same.map(move |o| (&o.name, o.rule.beyond(new.rule)))
        });
        known.chain(own).filter(|(_, left)| *left != Rule::default()).map(|(name, left)| (name.clone(), left)).collect()
    }

    /// Ни одно правило ничего не останавливает.
    pub fn idle(&self) -> bool {
        self.known.values().chain(self.own.iter().map(|o| &o.rule)).all(|rule| !rule.stops())
    }

    /// Нужна ли оценка сложности и риска раньше кода: без неё неизвестно, показывать ли план.
    pub fn rates_first(&self) -> bool {
        let rated =
            |sign: &Sign| matches!(sign, Sign::Label(l) if l.starts_with("complexity:") || l.starts_with("risk:"));
        [Kind::Simple, Kind::Medium, Kind::Hard, Kind::Money].iter().any(|k| self.get(*k).is_some_and(|r| r.code))
            || self.own.iter().any(|o| o.rule.code && rated(&o.sign))
    }

    /// Остановки задачи по всем её видам. Свой режим сильнее: у задачи с ним их нет.
    fn of(&self, is: &Issue, begun: Option<Level>, touched: &Touched) -> Rule {
        if self.idle() || rate::moded(is) {
            return Rule::default();
        }
        let (known, own) = self.fitting(is, begun, touched);
        let known = known.into_iter().filter_map(|kind| self.get(kind));
        known.chain(own.into_iter().map(|o| o.rule)).fold(Rule::default(), Rule::join)
    }

    /// Виды задачи, по чьим правилам она идёт: встроенные с заданным правилом и свои по именам.
    pub fn ruling(&self, is: &Issue, begun: Option<Level>, touched: &Touched) -> (Vec<Kind>, Vec<String>) {
        if rate::moded(is) {
            return (Vec::new(), Vec::new());
        }
        let (mut known, own) = self.fitting(is, begun, touched);
        known.retain(|kind| self.get(*kind).is_some());
        let own = own.into_iter().map(|o| o.name.clone());
        (known, own.collect())
    }

    /// Виды задачи и свои виды, что к ней подошли.
    pub(crate) fn fitting(&self, is: &Issue, begun: Option<Level>, touched: &Touched) -> (Vec<Kind>, Vec<&Own>) {
        let mut paths = forest::changing(&is.description);
        paths.extend(touched.paths.iter().cloned());
        let own = self.own.iter().filter(|o| o.sign.fits(is, &paths));
        (kinds(is, begun, &paths, touched.checks), own.collect())
    }

    /// О чём агенту, который решает сам, всё равно решать нельзя.
    pub fn reserved(&self) -> Vec<Kind> {
        let allowed = |kind: &Kind| matches!(self.get(*kind).and_then(|r| r.answer), Some(Answer::After(_)));
        Kind::RISKY.into_iter().filter(|kind| !allowed(kind)).collect()
    }
}

impl Sign {
    fn fits(&self, is: &Issue, paths: &BTreeSet<String>) -> bool {
        match self {
            Self::Label(label) => is.labels.contains(label),
            Self::Path(wanted) => {
                // git называет пути от корня репозитория, а проект бывает в его подпапке; регистр macOS не различает.
                let wanted = format!("/{}/", wanted.trim_matches('/').to_lowercase());
                paths.iter().any(|path| format!("/{}/", path.to_lowercase()).contains(&wanted))
            }
        }
    }
}

fn kinds(is: &Issue, begun: Option<Level>, paths: &BTreeSet<String>, checks: bool) -> Vec<Kind> {
    // Метку могли сменить посреди работы: тогда задача обоих видов.
    let now = Level::of(is).or(begun).unwrap_or(Level::Medium);
    let levels = [
        (Kind::Simple, Level::Simple),
        // Неоценённую и запускают как обычную.
        (Kind::Medium, Level::Medium),
        (Kind::Hard, Level::Hard),
    ]
    .map(|(kind, level)| (kind, now == level || begun == Some(level)));
    let signs = [
        (Kind::Bug, is.issue_type == "bug"),
        (Kind::Money, rate::risky(is) || paths.iter().any(|p| work::is_access(p))),
        (Kind::Database, paths.iter().any(|p| work::is_migration(p))),
        (Kind::Checks, checks || paths.iter().any(|p| work::is_check(p))),
    ];
    levels.into_iter().chain(signs).filter(|(_, on)| *on).map(|(kind, _)| kind).collect()
}

/// «Всегда» и правила задачи, пока решают без человека. У денег и входа, базы данных и тронутых проверок —
/// прежние; у остальных остаются только остановки из файла проекта (`kept`): человек снимает свои, а не его.
pub fn unattended<'a>(
    is: &Issue,
    always: bool,
    rules: &'a Rules,
    kept: &'a Rules,
    begun: Option<Level>,
    touched: &Touched,
) -> (bool, &'a Rules) {
    let (kinds, _) = rules.fitting(is, begun, touched);
    let risky = kinds.iter().any(|kind| Kind::RISKY.contains(kind));
    if risky { (always, rules) } else { (false, kept) }
}

/// Показать ли план до кода. `always` — «Звать меня: всегда»; `coded` — код уже есть: задним числом плана
/// просит только свой режим задачи.
pub fn before_code(is: &Issue, always: bool, rules: &Rules, coded: bool) -> bool {
    rate::steps(is, always && !coded) || !coded && rules.of(is, None, &Touched::default()).code
}

/// Пускать ли сданную работу к шагу `step` только по слову человека. `begun` — с какой сложностью задачу
/// запускали. Свой режим задачи и «всегда» о проверке и приёмке ничего не говорят: их останавливает вид.
pub fn before(step: Before, is: &Issue, always: bool, rules: &Rules, begun: Option<Level>, touched: &Touched) -> bool {
    let rule = rules.of(is, begun, touched);
    match step {
        Before::Check => rule.check,
        Before::Accept => rule.accept,
        Before::Merge => rate::stops(is, always) || rule.merge,
    }
}

/// Известно ли заранее, что задача остановится и позовёт человека: её режимом, «всегда» или правилом вида.
pub fn calls(is: &Issue, always: bool, rules: &Rules) -> bool {
    rate::stops(is, always) || rules.of(is, None, &Touched::default()).stops()
}

/// Через сколько минут без ответа агент решит вопрос `asked` сам; `None` — только человек. Задачу, которую
/// человек ведёт по шагам или ждёт перед слиянием, и «всегда» правило вида не отменяет.
pub fn decides(is: &Issue, always: bool, rules: &Rules, past: &Past, asked: &str) -> Option<u32> {
    if rate::stops(is, always) || left_to_person(asked) {
        return None;
    }
    let (mut kinds, own) = rules.fitting(is, past.begun, &past.touched);
    kinds.extend(past.risky.then_some(Kind::Money));
    kinds.extend(about(asked));
    // Незаписанный ответ — `wait`: разрешить должен каждый подошедший вид.
    let known = kinds.iter().map(|kind| rules.get(*kind).and_then(|rule| rule.answer));
    let said = known.chain(own.iter().map(|o| o.rule.answer)).map(|answer| answer.unwrap_or(Answer::Wait));
    match said.max()? {
        Answer::After(minutes) => Some(minutes),
        Answer::Wait => None,
    }
}

// По каким словам виден риск вопроса: до трёх букв — слово целиком, длиннее — его начало. Лишнее совпадение
// лишь оставит вопрос человеку.
const MONEY: &str = "деньг денег денеж оплат оплач сесси списан списат плате платн платит плати стоимост тариф подписк биллинг рубл доллар \
    скидк возврат логин парол авториз аутентиф доступ токен секрет ключ роль роли админ учетн \
    money pay paid payment price pricing bill invoice refund charg subscri discount login logout signin signup \
    password passwd session auth access secret token credential permission role admin key keys";
/// «Входные данные» — не вход, «центр» — не цена, «счётчик» — не счёт: эти слова сверяются целиком.
const WHOLE: &str =
    "вход входа входу входе входом права прав правам правами цена цене цены цену ценой счет счета счету";
const DATABASE: &str = "база базу базы базе базой баз бд миграц таблиц схем колонк sql postgres mysql sqlite database db \
    migrat table schema column";
const DELETE: &str = "удал стер стир сотри очист почист снес затер drop delet remov eras wipe truncat purg clear clean";
const CHECKS: &str = "тест провер линт критери test check lint clippy criteri spec assert ci";
const WEAKEN: &str = "ослаб убра убер убир отключ выключ пропус снят сним сниз смягч игнор замен измен поменя менят обойти \
    обход закоммент без skip disabl weak ignor relax loos lower chang replac bypass comment without off xfail";

/// Агент сам оставил вопрос человеку. Метку он может взять в кавычки или выделить: ждать надо и тогда.
fn left_to_person(asked: &str) -> bool {
    let letters = |text: &str| text.to_lowercase().split(|c: char| !c.is_alphanumeric()).collect::<String>();
    letters(asked.trim_start().lines().next().unwrap_or_default()).starts_with(&letters(words::YOURS))
}

/// О каких рискованных видах спрашивают.
fn about(asked: &str) -> Vec<Kind> {
    // `dropTable` — два слова, а `signIn` — одно: сверяются и слитные, и разделённые.
    let mut apart = String::with_capacity(asked.len());
    let mut small = false;
    for c in asked.chars() {
        if small && c.is_uppercase() {
            apart.push(' ');
        }
        small = c.is_lowercase();
        apart.push(c);
    }
    let text = format!("{asked} {apart}").to_lowercase().replace('ё', "е");
    let all: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let has = |starts: &str| {
        let starts: Vec<&str> = starts.split_whitespace().collect();
        let fits = |word: &str, start: &str| word == start || start.chars().count() > 3 && word.starts_with(start);
        all.iter().any(|word| starts.iter().any(|start| fits(word, start)))
    };
    let whole = WHOLE.split(' ').any(|word| all.contains(&word));
    let signs = [
        (Kind::Money, whole || has(MONEY)),
        (Kind::Database, has(DATABASE) || has(DELETE)),
        (Kind::Checks, has(CHECKS) && (has(WEAKEN) || has(DELETE))),
    ];
    signs.into_iter().filter(|(_, on)| *on).map(|(kind, _)| kind).collect()
}
