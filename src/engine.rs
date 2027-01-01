//! Движок очереди: по тому, что видно (задачи, сессии, время), решает, что делать дальше.
//! Ничего не запускает и не читает сам — это делает `driver`, один хозяин очереди.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::AddAssign;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::finish::Flaw;
use crate::flaky;
use crate::forest::{Forest, Hold, Set, Target};
use crate::hours::Week;
use crate::journal::{Halt, HaltKind, Pulse};
use crate::kinds::{self, Kind, Past, Rules, Touched};
use crate::machine::Strain;
use crate::model::{HUMAN_LABEL, Issue};
use crate::plan::{self, Plan};
use crate::rate;
use crate::words;

/// Сколько после запуска отсутствие сессии в списке не значит, что она закончила.
pub const LAUNCH_GRACE: SignedDuration = SignedDuration::from_secs(20);

/// Сколько место закрытой задачи ждёт, пока её сессия доделает слияние и уборку.
pub const CLOSED_HOLD: SignedDuration = SignedDuration::from_mins(10);

/// Что очередь делает сама, прежде чем звать человека: настройки `queue.launches`, `queue.fixes`,
/// `queue.silence`, `queue.stronger`, `queue.whole_fixes`, `queue.remerges` и `queue.split`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Patience {
    pub launches: u32,
    pub fixes: u32,
    /// В минутах.
    pub silence: u32,
    /// Брать ли после неудачных исправлений модель сильнее.
    pub stronger: bool,
    /// Сколько задач об упавшем полном прогоне заводить подряд.
    pub whole_fixes: u32,
    /// Сколько раз начинать конец спецификации заново, если основную ветку сдвинули.
    pub remerges: u32,
    /// Делить ли слишком большую задачу до начала.
    pub split: bool,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            launches: MAX_LAUNCHES,
            fixes: MAX_FIXES,
            silence: SILENCE_MINUTES,
            stronger: false,
            whole_fixes: MAX_WHOLE_FIXES,
            remerges: MAX_REMERGES,
            split: false,
        }
    }
}

impl Patience {
    fn quiet_for(self) -> SignedDuration {
        SignedDuration::from_mins(self.silence.into())
    }
}

/// Сколько раз очередь запускает одну задачу, прежде чем отложить её: каждый запуск платит
/// за начало заново, а задача, которая ждёт человека, от них не сдвинется.
pub const MAX_LAUNCHES: u32 = 3;

/// Сколько задач об упавшем полном прогоне заводить подряд, прежде чем звать человека.
pub const MAX_WHOLE_FIXES: u32 = 2;

/// Сколько раз повторять конец спецификации, если ветку сдвинули, пока шли прогон и ревью.
pub const MAX_REMERGES: u32 = 2;

/// Сколько раз подряд очередь сама продолжает сессию, которая закончила ход, не закрыв
/// задачу: дальше та, похоже, не может.
pub const MAX_NUDGES: u32 = 2;

/// Сколько раз агент исправляет то, что не прошло проверку: дальше он чинит наугад.
pub const MAX_FIXES: u32 = 3;

/// Сколько прежних ошибок помнить для модели сильнее: ей нужен короткий список, а не история.
const MAX_TRIED: usize = 5;

/// Сколько молчит закончившая или ждущая сессия, прежде чем её трогать: с ней мог говорить
/// человек.
pub const QUIET: SignedDuration = SignedDuration::from_mins(1);

/// Сколько молчит сданный ход, прежде чем проверять его работу, пока список ещё показывает сессию занятой.
/// Служебные строки конца хода дописываются до 5,8 с после `READY`, медиана 2,4 [журналы 60 сессий,
/// 23–24.12.2026]: начатая раньше проверка приняла бы их за проснувшуюся сессию.
pub const SETTLED: SignedDuration = SignedDuration::from_secs(6);

/// Сколько не меняется сохранённое человеком, прежде чем его проверять: «сохранить всё» пишет файлы по одному.
pub const SAVED: SignedDuration = SignedDuration::from_secs(3);

/// Чаще этого сохранённое не проверяют: пока человек пишет, проверка не должна занимать компьютер подряд.
pub const AGAIN: SignedDuration = SignedDuration::from_secs(10);

/// Сколько занятая сессия не пишет в журнал, прежде чем её место отдают: дольше молчит
/// только зависшая или очень долгая команда.
pub const SILENCE_MINUTES: u32 = 60;
pub const SILENCE: SignedDuration = SignedDuration::from_mins(SILENCE_MINUTES as i64);

/// Сколько после сна ждать от работавшей сессии хоть записи: дальше она, похоже, зависла на
/// оборванном соединении.
pub const AFTER_SLEEP: SignedDuration = SignedDuration::from_mins(10);

/// Через сколько минут продолжать после сбоя сети или сервера; дальше — раз в последние.
const RETRY_AFTER: [i64; 4] = [1, 5, 15, 30];

/// Сколько сбоев подряд — уже поломка, а не сбой: это около четырёх часов.
pub const MAX_HALTS: u32 = 10;

/// Через сколько пробовать, если лимит не сказал, когда сбросится.
const LIMIT_RETRY: SignedDuration = SignedDuration::from_mins(30);

/// Сколько ждать после сброса лимита: часы сервера и компьютера расходятся.
const AFTER_RESET: SignedDuration = SignedDuration::from_mins(1);

/// Сколько разных задач подряд должно застрять, чтобы винить общую причину, а не их.
pub const MAX_STUCK: usize = 2;

/// Сколько открытых сессий терпит память сверх одновременных задач.
const SPARE: usize = 2;

/// Почему очередь стоит.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum Pause {
    /// Человек поставил на паузу.
    User,
    /// Человек остановил агента очереди.
    Stopped,
    /// Открытые задачи есть, но без человека ни одну не сдвинуть.
    NothingReady,
    /// Несколько задач подряд застряли, и ни одна между ними не сделана: причина, похоже, общая.
    Stuck { issues: Vec<String> },
    /// Оркестратор закрылся посреди запуска: неизвестно, появилась ли сессия.
    LaunchLost { issue: String },
    /// Задачу закрыли мимо очереди: следующие не увидят её кода.
    Unmerged { issue: String },
    /// Задачи сделаны, а с эпиком целиком что-то не так.
    Whole { error: String },
    /// Эпика или группы больше нет.
    TargetGone,
    /// Дошли до предела расходов на этот запуск или, с `day`, на сутки.
    Budget { spent: u64, limit: u64, day: bool },
    /// Просили спрашивать перед каждой следующей задачей.
    Ask { issue: String },
    /// Все задачи закрыли, пока очередь ждала «да»: конец тоже ждёт его.
    Closed,
}

impl Pause {
    /// Конец набора ждёт слова человека: закрытые задачи его не кончают, а своя пауза не должна
    /// сменить причину.
    pub fn holds_end(&self) -> bool {
        matches!(self, Self::Unmerged { .. } | Self::Whole { .. } | Self::Closed)
    }

    /// Остановил сам человек: звать его незачем.
    pub fn by_person(&self) -> bool {
        matches!(self, Self::User | Self::Stopped)
    }
}

/// Полный прогон в конце набора: на паузе очередь сама начинает только самый первый.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WholeRun {
    /// Ещё ни разу не начинали.
    #[default]
    Never,
    /// Идёт, и его ответ не разобран: пройдёт — вольёт готовое сам.
    Goes,
    /// Начинали, сейчас не идёт.
    Ran,
}

/// Почему задача отложена и что вернёт её в работу.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum Why {
    /// Лимит подписки: сама, после сброса.
    Limit {
        until: Timestamp,
    },
    /// Сбой сети или сервера: сама, по времени.
    Server {
        until: Timestamp,
    },
    /// Человек ответил или вернул её: как только будет место.
    Ready,
    /// Вопрос записан комментарием задачи: вернёт ответ.
    Question {
        text: String,
    },
    /// Открыт диалог разрешения: ответить можно только в самой сессии.
    Dialog,
    /// Сессия занята, но давно ничего не пишет.
    Silent,
    /// Раз за разом заканчивает, а задача открыта.
    Ended,
    /// Запускали `queue.launches` раз, а задача всё открыта.
    Launches,
    NotLaunched {
        error: String,
    },
    /// Сбои не проходят.
    Broken,
    /// Claude Code не пускают: вход или оплата.
    NoAccess,
    /// Сессии задачи вместе стоили больше потолка: в токенах, если `by_tokens`, иначе в долларах.
    Cost {
        micros: u64,
        #[serde(default)]
        tokens: u64,
        #[serde(default)]
        by_tokens: bool,
    },
    /// У задачи уже есть чужая свободная сессия: нужна ли новая?
    HasSession,
    /// Не сказано, что значит «готово»: ждёт критериев или разрешения начать без них.
    NoCriteria,
    /// Работа готова, но влить её без человека нельзя.
    Check {
        flaw: Flaw,
        /// Проверка проекта упала с той же ошибкой второй раз подряд.
        #[serde(default)]
        repeated: bool,
    },
    /// Человек велел проверить работу ещё раз: как только будет место.
    Recheck,
    /// Модель составляет план задачи «По шагам».
    Planning,
    /// План готов: код начнут, только если человек согласится.
    Plan {
        steps: Vec<String>,
        /// Сколько раз его ещё можно вернуть с замечанием.
        left: u32,
    },
    /// План не составлен.
    NoPlan {
        error: String,
    },
    /// Человек берёт задачу себе: остановить её сессию и подготовить рабочую копию.
    Taking,
    /// Код пишет человек.
    Mine {
        /// Что не дало влить сданную им работу.
        #[serde(default)]
        flaw: Option<Flaw>,
    },
}

impl Why {
    /// Вернётся в работу без человека.
    pub fn returns(&self) -> bool {
        matches!(
            self,
            Self::Limit { .. } | Self::Server { .. } | Self::Ready | Self::Recheck | Self::Planning | Self::Taking
        )
    }

    /// Человек пишет код и ничего от очереди не ждёт: звать его незачем.
    pub fn writes(&self) -> bool {
        matches!(self, Self::Mine { flaw: None })
    }

    /// Ждёт плана или согласия с ним: кода ещё нет.
    pub fn plans(&self) -> bool {
        matches!(self, Self::Planning | Self::Plan { .. } | Self::NoPlan { .. })
    }

    /// Вернётся сама или после ответа; остальное возвращает `retry`.
    pub fn waits(&self) -> bool {
        matches!(
            self,
            Self::Limit { .. }
                | Self::Server { .. }
                | Self::Ready
                | Self::Recheck
                | Self::Question { .. }
                | Self::Dialog
                | Self::Silent
                | Self::NoCriteria
                | Self::Planning
                | Self::Plan { .. }
                | Self::Taking
                | Self::Mine { .. }
        )
    }

    /// Вернуть такую значит согласиться — на удалённые тесты, на ещё один потолок цены: это говорят
    /// о каждой задаче отдельно, а не обо всей очереди.
    pub fn consent(&self) -> bool {
        matches!(
            self,
            Self::Check {
                flaw: Flaw::TestsCut { .. }
                    | Flaw::ChecksChanged { .. }
                    | Flaw::GitChanged { .. }
                    | Flaw::PersonChanged { .. }
                    | Flaw::Held { .. }
                    | Flaw::Unreviewed,
                ..
            } | Self::Cost { .. }
        )
    }

    /// Вопрос, который подождёт, пока человек вернётся; остальное — беда.
    pub fn asks(&self) -> bool {
        match self {
            Self::Question { .. } | Self::Dialog | Self::Plan { .. } | Self::NoCriteria | Self::HasSession => true,
            Self::Check { .. } => self.consent(),
            _ => false,
        }
    }

    /// Сессия живёт, пока задача отложена; остальные останавливают, чтобы не держать память.
    pub fn open(&self) -> bool {
        matches!(self, Self::Dialog | Self::Silent)
    }
}

/// Что сказать сессии, когда её продолжают.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Words {
    /// Закончила, не закрыв задачу.
    #[default]
    GoOn,
    /// Ход оборвал лимит или сбой.
    Halted,
    /// Человек ответил через `bdvr`.
    Answer(String),
    /// Ответ появился в комментариях; кто его написал, неизвестно.
    Hint,
    /// Человек на вопрос не ответил: агент решает сам.
    Decide {
        question: String,
        /// Когда спросил.
        asked: Timestamp,
        /// О чём решать всё равно человеку.
        reserved: Vec<Kind>,
    },
    /// Компьютер спал, и после сна сессия не ожила.
    Slept,
    /// Работа не прошла проверку.
    Fix(Flaw),
    /// Код писал человек и отдал его агенту; внутри — на чём остановилась проверка его работы.
    Given(Option<Flaw>),
}

/// Проверка проекта на том, что человек сохранил в рабочей копии.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trial {
    /// Отпечаток проверенного: изменится он — проверять снова.
    pub mark: u64,
    pub at: Timestamp,
    /// `None` — ещё не проверяли или у проекта нет своей проверки.
    #[serde(default)]
    pub passed: Option<bool>,
    /// Конец вывода непрошедшей.
    #[serde(default)]
    pub tail: String,
}

/// Прошло ли сохранённое проверку проекта и конец её вывода; `None` вместо ответа — проверять нечем, вместо
/// всего — её прервали.
pub type Tried = Option<(Option<bool>, String)>;

/// Сохранённое в рабочей копии.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Saved {
    pub mark: u64,
    /// Всё закоммичено.
    pub clean: bool,
    /// С какого времени оно такое.
    pub since: Timestamp,
}

/// Почему задачу нельзя взять себе.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotTaken {
    /// Без общей ветки у задачи нет своей копии.
    Alone,
    /// Её работу уже проверяют и вливают.
    Checked,
    /// Она уже у человека.
    Yours,
    /// Такой задачи нет.
    Unknown,
    Held(Hold),
}

/// Отложенная задача: места в очереди не занимает.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parked {
    pub issue: String,
    #[serde(default)]
    pub session: Option<String>,
    pub since: Timestamp,
    #[serde(flatten)]
    pub why: Why,
    #[serde(default)]
    pub words: Words,
}

/// Задача в работе и её сессия.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub issue: String,
    /// `None` — запускается, или сессии не стало.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    pub since: Timestamp,
    /// Сессия остановлена или закончила, а задача открыта: её надо продолжить.
    #[serde(default)]
    pub stopped: bool,
    #[serde(default)]
    pub words: Words,
}

/// Чего очередь ждёт от человека.
pub struct Needs<'a> {
    /// Отложенные, что сами не вернутся.
    pub tasks: Vec<&'a Parked>,
    /// Очередь никуда не движется.
    pub stands: bool,
}

/// Подъём задачи на модель сильнее: прежняя не справилась за отведённые ей исправления.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Raise {
    /// Уровень, чья модель и чьё усилие теперь у задачи.
    pub level: rate::Level,
    /// Сессия прежней модели: пока она за задачей, новая ещё не начата.
    pub from: String,
    /// Чем кончались её прежние попытки; последняя ошибка — в словах новой сессии.
    pub tried: Vec<Flaw>,
}

/// Очередь проекта — всё, что переживает перезапуск.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Queue {
    pub target: Target,
    pub started: Timestamp,
    /// «Ночью решать самой»: пока человека нет, правила не останавливают ([`kinds::unattended`]). Только этот запуск.
    #[serde(default)]
    pub alone: bool,
    /// `None` — очередь идёт.
    #[serde(default)]
    pub pause: Option<Pause>,
    #[serde(default)]
    pub jobs: Vec<Job>,
    #[serde(default)]
    pub parked: Vec<Parked>,
    #[serde(default)]
    pub done: Vec<String>,
    /// Задачи, убранные из очереди.
    #[serde(default)]
    pub dropped: BTreeSet<String>,
    /// Порядок запуска, что выбрал человек: см. [`Set::ordered`].
    #[serde(default)]
    pub order: Vec<String>,
    /// Сколько раз запускали каждую задачу.
    #[serde(default)]
    pub launches: BTreeMap<String, u32>,
    /// Сколько раз очередь сама продолжала сессию каждой задачи.
    #[serde(default)]
    pub nudges: BTreeMap<String, u32>,
    /// Сколько сбоев подряд обрывали каждую задачу.
    #[serde(default)]
    pub halts: BTreeMap<String, u32>,
    /// Сколько раз агент каждой задачи исправлял то, что не прошло проверку.
    #[serde(default)]
    pub fixes: BTreeMap<String, u32>,
    /// Прошлая ошибка проверки проекта каждой задачи: код и хвост вывода без цифр.
    #[serde(default)]
    pub failed: BTreeMap<String, (Option<i32>, String)>,
    /// Последние ошибки каждой задачи, которые агент уже пробовал исправить.
    #[serde(default)]
    pub tried: BTreeMap<String, Vec<Flaw>>,
    /// Задачи, поднятые на модель сильнее. Второй раз не поднимают, поэтому возврат человеком этого
    /// не стирает.
    #[serde(default)]
    pub raised: BTreeMap<String, Raise>,
    /// Задачи, чью работу влила сама очередь.
    #[serde(default)]
    pub merged: BTreeSet<String>,
    /// На что человек согласился в каждой задаче: тесты, которых не станет, и правки проверок.
    #[serde(default)]
    pub agreed: BTreeMap<String, Vec<String>>,
    /// Задачи, которые человек велел делать без критериев приёмки.
    #[serde(default)]
    pub bare: BTreeSet<String>,
    /// Что нашла последняя проверка каждой задачи: сменившая сессия сама этого не видела.
    #[serde(default)]
    pub flaws: BTreeMap<String, Flaw>,
    /// Сколько уже разрешено потратить сверх потолка: столько стоила задача, когда её вернули.
    #[serde(default)]
    pub paid: BTreeMap<String, u64>,
    /// То же в токенах.
    #[serde(default)]
    pub paid_tokens: BTreeMap<String, u64>,
    /// Застрявшие подряд задачи, между которыми ничего не сделано.
    #[serde(default)]
    pub stuck: BTreeSet<String>,
    /// Лимит подписки потрачен: до этого времени никого не запускать и не будить.
    #[serde(default)]
    pub limit: Option<Timestamp>,
    /// Работу сдал человек, а не сессия: проверить её без READY, а будить сессию, только если не прошла.
    #[serde(default)]
    pub handed: BTreeSet<String>,
    /// Задачи, чью проверку безопасности очередь сейчас ждёт: об этом говорят `status` и окно.
    #[serde(default)]
    pub reviewing: BTreeSet<String>,
    /// Задачи с коммитами, чья проверка безопасности не ответила. Снимает только согласие человека:
    /// разбуженный агент и новая сессия проверят лишь свои новые коммиты.
    #[serde(default)]
    pub unreviewed: BTreeSet<String>,
    /// О чём человека уже позвали уведомлением: помнит очередь, поэтому перезапуск не зовёт снова.
    #[serde(default)]
    pub called: BTreeSet<String>,
    /// Предел расходов на этот запуск очереди, миллионные доли доллара. Живёт в очереди, чтобы
    /// `resume` после прерывания не начинал счёт заново.
    #[serde(default)]
    pub budget: Option<u64>,
    /// Предел расходов на сутки по всем запускам проекта.
    #[serde(default)]
    pub day_budget: Option<u64>,
    /// Отложенный запуск: раньше этого времени новых задач не брать.
    #[serde(default)]
    pub begin: Option<Timestamp>,
    /// Планы задач «По шагам».
    #[serde(default)]
    pub plans: BTreeMap<String, Plan>,
    /// Задачи, код которых пишет человек: их работу сдаёт он, и непрошедшая возвращается ему.
    #[serde(default)]
    pub mine: BTreeSet<String>,
    /// «Звать меня: всегда»: задача без своего режима идёт по шагам.
    #[serde(default)]
    pub always: bool,
    /// Остановки по видам задач.
    #[serde(default)]
    pub rules: Rules,
    /// Что из них сказал файл проекта.
    #[serde(default)]
    pub kept: Rules,
    /// Задачи, у которых уже есть код: правило «всегда» плана им задним числом не просит.
    #[serde(default)]
    pub coded: BTreeSet<String>,
    /// Чем кончилась проверка последнего сохранённого в каждой из них.
    #[serde(default)]
    pub trials: BTreeMap<String, Trial>,
    /// Вопросы, которые агенту уже велели решить самому: спросивший о том же снова ждёт человека.
    #[serde(default)]
    pub decided: BTreeMap<String, BTreeSet<String>>,
    #[serde(default)]
    pub whole: WholeRun,
}

impl Queue {
    /// Есть ли что вести: агент занят или задача вернётся сама. На паузе — только начатое.
    pub fn moving(&self) -> bool {
        self.jobs.iter().any(|j| self.leads(j))
            || self.parked.iter().any(|p| {
                p.why.returns() && (self.pause.is_none() || p.session.is_some() || self.mine.contains(&p.issue))
            })
    }

    /// `led` — ведёт ли кто-нибудь очередь; `told` — задачи, о которых есть ещё не прочитанное
    /// поручение: ответ уже дан, и ждать человека незачем.
    pub fn needs(&self, led: bool, told: &HashSet<&str>) -> Needs<'_> {
        let asks = |p: &&Parked| !p.why.returns() && !p.why.writes() && !told.contains(p.issue.as_str());
        Needs {
            tasks: self.parked.iter().filter(asks).collect(),
            // Непрочитанное поручение может снять паузу: о ней скажет следующий взгляд.
            stands: !led || self.pause.is_some() && !self.moving() && told.is_empty(),
        }
    }

    /// Ведёт ли очередь эту задачу сейчас. Пауза не начинает сессий и не будит ту, что остановил
    /// человек. Сданное самим человеком проверяют и на паузе: сессия для этого не нужна.
    fn leads(&self, job: &Job) -> bool {
        if self.mine.contains(&job.issue) {
            return true;
        }
        match self.pause {
            None => true,
            Some(Pause::Stopped) => job.session.is_some() && !job.stopped,
            Some(_) => job.session.is_some(),
        }
    }

    pub fn new(target: Target, now: Timestamp) -> Self {
        Self {
            target,
            started: now,
            alone: false,
            pause: None,
            jobs: Vec::new(),
            parked: Vec::new(),
            done: Vec::new(),
            dropped: BTreeSet::new(),
            order: Vec::new(),
            launches: BTreeMap::new(),
            nudges: BTreeMap::new(),
            halts: BTreeMap::new(),
            fixes: BTreeMap::new(),
            failed: BTreeMap::new(),
            tried: BTreeMap::new(),
            raised: BTreeMap::new(),
            merged: BTreeSet::new(),
            agreed: BTreeMap::new(),
            bare: BTreeSet::new(),
            called: BTreeSet::new(),
            flaws: BTreeMap::new(),
            paid: BTreeMap::new(),
            paid_tokens: BTreeMap::new(),
            stuck: BTreeSet::new(),
            limit: None,
            handed: BTreeSet::new(),
            reviewing: BTreeSet::new(),
            unreviewed: BTreeSet::new(),
            budget: None,
            day_budget: None,
            begin: None,
            plans: BTreeMap::new(),
            mine: BTreeSet::new(),
            always: false,
            rules: Rules::default(),
            kept: Rules::default(),
            coded: BTreeSet::new(),
            trials: BTreeMap::new(),
            decided: BTreeMap::new(),
            whole: WholeRun::Never,
        }
    }

    /// Запускалась, а ответ не пришёл. Сданной человеком сессия и не нужна.
    fn lost(&self, job: &Job) -> bool {
        job.session.is_none() && !job.stopped && !self.mine.contains(&job.issue)
    }

    pub fn job(&self, issue: &str) -> Option<&Job> {
        self.jobs.iter().find(|j| j.issue == issue)
    }

    /// Ведёт задачу или вела: агент, ожидание или уже сделана.
    pub fn has(&self, issue: &str) -> bool {
        self.job(issue).is_some() || self.parked(issue).is_some() || self.done.iter().any(|d| d == issue)
    }

    /// Берёт задачу сама или уже ведёт: тогда память о кончившихся очередях (`Board::dropped`) о ней
    /// не говорит.
    pub fn takes(&self, issue: &str, forest: &Forest) -> bool {
        self.has(issue) || forest.set(&self.target).is_some_and(|s| s.0.iter().any(|r| r.id == issue))
    }

    pub fn parked(&self, issue: &str) -> Option<&Parked> {
        self.parked.iter().find(|p| p.issue == issue)
    }

    /// Уровень, на который подняли задачу.
    pub fn raised(&self, issue: &str) -> Option<rate::Level> {
        self.raised.get(issue).map(|r| r.level)
    }

    /// Берёт подъёмы прежней очереди: второго не будет и после `stop`. Закрытую задачу, открытую
    /// снова, начинают заново. Так же переходят и непроверенные на безопасность.
    pub fn inherit(&mut self, raised: BTreeMap<String, Raise>, unreviewed: BTreeSet<String>, forest: &Forest) {
        let open = |id: &String| forest.get(id).is_some_and(|is| !is.closed());
        self.raised = raised;
        self.raised.retain(|id, _| open(id));
        self.unreviewed = unreviewed;
        self.unreviewed.retain(open);
    }

    /// Задачи, о прежней работе которых очередь что-то помнит, и их сессии.
    pub fn remembered(&self) -> BTreeMap<String, Option<String>> {
        let raised = self.raised.iter().map(|(id, r)| (id, Some(&r.from)));
        let parked = self.parked.iter().map(|p| (&p.issue, p.session.as_ref()));
        let jobs = self.jobs.iter().map(|j| (&j.issue, j.session.as_ref()));
        // Позднее перекрывает раннее: сессия идущей задачи новее той, с которой её подняли.
        raised.chain(parked).chain(jobs).map(|(id, s)| (id.clone(), s.cloned())).collect()
    }

    /// Всё о прежней работе над задачей уходит: и счёт, и разрешённое сверх потолка, и подъём.
    fn forget(&mut self, issue: &str) {
        self.jobs.retain(|j| j.issue != issue);
        self.parked.retain(|p| p.issue != issue);
        self.handed.remove(issue);
        self.stuck.remove(issue);
        self.flaws.remove(issue);
        self.paid.remove(issue);
        self.paid_tokens.remove(issue);
        self.launches.remove(issue);
        self.nudges.remove(issue);
        self.halts.remove(issue);
        self.fixes.remove(issue);
        self.failed.remove(issue);
        self.tried.remove(issue);
        self.raised.remove(issue);
        self.plans.remove(issue);
        self.coded.remove(issue);
        self.mine.remove(issue);
        self.trials.remove(issue);
        self.decided.remove(issue);
    }

    /// Человек сделал то, без чего очередь дальше не шла.
    fn unstick(&mut self) {
        if matches!(self.pause, Some(Pause::NothingReady | Pause::Stuck { .. })) {
            self.pause = None;
        }
    }

    fn job_mut(&mut self, issue: &str) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|j| j.issue == issue)
    }
}

/// Сессия Claude Code из общего списка.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub state: State,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Working,
    /// Открыт диалог: ждёт человека в самой сессии.
    Waiting,
    /// Закончила ход, в том числе вопросом на словах. Из списка Claude Code такая сессия не пропадает.
    Done,
}

/// Чего стоили сессии: цена по прайсу API в миллионных долях доллара и все токены.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cost {
    pub micros: u64,
    pub tokens: u64,
}

impl AddAssign for Cost {
    fn add_assign(&mut self, o: Self) {
        self.micros += o.micros;
        self.tokens += o.tokens;
    }
}

/// Что видно на этом шаге.
#[derive(Debug)]
pub struct View<'a> {
    pub forest: &'a Forest,
    /// Когда запрошен список задач, из которого `forest`.
    pub listed: Timestamp,
    pub now: Timestamp,
    /// Часы, в которые берут новые задачи, и пояс, по которому их считать.
    pub hours: Week,
    pub zone: TimeZone,
    /// Компьютер работает от батареи, а человек просил новых задач на ней не начинать.
    pub unplugged: bool,
    /// Человека нет на месте, а вопросы велено копить до него.
    pub gone: bool,
    /// Человека нет на месте по `queue.present`.
    pub absent: bool,
    pub parallel: usize,
    /// `queue.ahead`: сданная задача, пока её проверяют и вливают, места не занимает.
    pub ahead: bool,
    /// Спрашивать перед следующей задачей.
    pub ask: bool,
    /// Новых сессий пока не запускать: не прочитались список сессий или расход.
    pub hold: bool,
    /// Чего не хватает компьютеру.
    pub strain: Option<Strain>,
    /// Задачи, за которые пока не браться: над ними работает чужой агент или потрачен лимит
    /// их модели.
    pub later: HashSet<String>,
    /// Задачи, у которых уже есть свободная сессия.
    pub idle: HashSet<String>,
    /// Сессии, которые запустила прежняя очередь, а довести не успела: задача → сессия и когда
    /// запущена. Их журналы — тоже в `pulses`.
    pub former: HashMap<String, (String, Timestamp)>,
    /// Сессии на другом аккаунте, чем у очереди: лимит у них свой.
    pub away: HashSet<String>,
    /// Список сессий не прочитался: пустые `busy` и `idle` ничего не значат.
    pub blind: bool,
    /// Задачи, над которыми прямо сейчас работает сессия не из очереди.
    pub busy: HashSet<String>,
    /// С контекстом больше этого, в токенах, исправляет новая сессия; `None` — всегда прежняя.
    pub fresh_above: Option<u64>,
    pub patience: Patience,
    /// Модели задач в работе, которые выбрала сама очередь; нет задачи — её модель выбрал человек.
    pub models: HashMap<String, String>,
    /// У задач нет общей ветки: их агент работает прямо в папке проекта, по одному.
    pub alone: bool,
    /// Закрытые задачи, чей код не дошёл до общей ветки.
    pub unmerged: HashSet<String>,
    /// Что видно в журналах сессий очереди.
    pub pulses: HashMap<String, Pulse>,
    /// Сессии, коммиты которых ещё проверяют на безопасность.
    pub guarded: HashSet<String>,
    /// Сессии, чья проверка безопасности не ответила в срок: без человека их работу не вливать.
    pub unreviewed: HashSet<String>,
    /// Задачи, чью работу агент изменил после того, как её начали проверять.
    pub changed: HashSet<String>,
    /// Сколько ждать новую сессию в списке: `LAUNCH_GRACE`, а в тестах настоящей программы меньше.
    pub grace: SignedDuration,
    /// С какого времени компьютер не спал: во сне молчат все.
    pub awake: Timestamp,
    /// Когда компьютер в последний раз проснулся на глазах у очереди; `None` — не спал.
    pub slept: Option<Timestamp>,
    /// Сессии, у которых точно не идёт ни одна команда: проверено по процессам.
    pub calm: HashSet<String>,
    /// Потолок задачи — на все её сессии вместе.
    pub cap: Cost,
    /// Потолок токенов бага: действует меньший из двух.
    pub cap_bug_tokens: u64,
    /// Что сейчас сохранено в копиях задач человека.
    pub saved: HashMap<String, Saved>,
    /// Чего стоили прежние сессии каждой задачи — все, кроме той, что записана за ней в очереди.
    pub past: HashMap<String, Cost>,
    /// Потрачено с начала этой очереди и за сегодня; считается, только когда есть такой предел.
    pub spent: u64,
    pub spent_today: u64,
}

impl View<'_> {
    /// До какого времени новых задач не брать; `None` — сейчас часы очереди.
    pub fn shut(&self) -> Option<Timestamp> {
        self.hours.closed_until(self.now, &self.zone)
    }

    /// Новых задач сейчас не брать, а начатое доводить: не те часы или нет розетки.
    fn closed(&self) -> bool {
        self.unplugged || self.shut().is_some()
    }
}

/// Что сделать. После каждого решения, кроме `Wait`, `Paused` и `Finished`, движок
/// спрашивают снова.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Wait,
    /// Запустить задаче новую сессию; ответ — `launched` или `launch_failed`.
    Launch {
        issue: String,
    },
    /// Сессия прежней очереди сдала работу, и движок взял её как свою; ответ — `sessions`.
    Adopt {
        issue: String,
        session: String,
    },
    /// Продолжить остановленную сессию; ответ — тот же.
    Wake {
        issue: String,
        session: String,
        words: Words,
    },
    /// Закрыть законченную сессию и начать вместо неё новую в той же рабочей копии; ответ — тот же.
    Renew {
        issue: String,
        session: String,
        words: Words,
        /// Что нашла последняя проверка, если новую сессию будят не из-за неё.
        flaw: Option<Flaw>,
        /// Контекст прежней сессии в токенах.
        context: u64,
    },
    /// Проверить и влить готовую работу, не задерживая остальных; ответ — `checked`.
    Check {
        issue: String,
        /// На что человек согласился.
        agreed: Vec<String>,
        /// Коммит ещё проверяют на безопасность: вливать только после `Merge`.
        hold: bool,
    },
    /// Проверка безопасности кончилась: начатую с `hold` работу можно вливать.
    Merge {
        issue: String,
        /// Сессия с тех пор писала в журнал: сверить, тот ли код проверен.
        stirred: bool,
    },
    /// Остановить проверку, начатую с `hold`: её работа уже другая. Ответ — `checked`, какой угодно.
    Drop {
        issue: String,
    },
    /// Составить план задачи, не задерживая остальных; ответ — `planned`.
    Plan {
        issue: String,
    },
    /// Человек берёт задачу себе: остановить сессию, если она есть, и подготовить рабочую копию; ответ —
    /// `prepared` или `kept`.
    Prepare {
        issue: String,
        session: Option<String>,
    },
    /// Проверить сохранённое человеком, не задерживая остальных; ответ — `tried`.
    Try {
        issue: String,
    },
    /// Узнать, нет ли у задачи вопроса без ответа; ответ — `talk`.
    ReadTalk {
        issue: String,
    },
    /// Получить список сессий и отдать его `sessions`.
    ListSessions,
    /// Перечитать задачи.
    ReloadTasks,
    Paused,
    Finished,
}

/// Список сессий; `sessions: None` — прочитать не вышло.
#[derive(Debug)]
struct Listing {
    at: Timestamp,
    sessions: Option<Vec<Session>>,
}

/// Когда замечены закрытие задачи и пропажа её сессии.
#[derive(Debug, Default)]
struct Seen {
    closed: Option<Timestamp>,
    ended: Option<Timestamp>,
    /// С какого времени открыт диалог.
    dialog: Option<Timestamp>,
    /// Разговор прочитан после конца хода: вопрос без ответа, если он есть.
    talk: Option<Option<String>>,
    check: Option<Check>,
}

/// Проверка готовой работы.
#[derive(Debug)]
enum Check {
    Running,
    Merged,
    Failed(Flaw),
}

/// Проверка, начатая раньше, чем можно вливать.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// Ждёт разрешения вливать; внутри — последняя запись журнала сессии на её начало.
    Waits(Option<Timestamp>),
    /// Отброшена, но ещё не ответила: новой до ответа не начать.
    Dropped,
}

#[derive(Debug)]
pub struct Engine {
    queue: Queue,
    live: Option<Listing>,
    seen: HashMap<String, Seen>,
    /// Человек только что сказал «дальше»: не спрашивать.
    told: bool,
    /// «Дальше» сказано о ней: другую задачу на её месте оно не разрешает.
    yes_for: Option<String>,
    /// Задачи, чью сессию сейчас меняют на новую.
    renewing: HashSet<String>,
    held: BTreeMap<String, Held>,
    /// Чьи планы сейчас составляют. На диск не пишется: ответ прежней программы уже не придёт.
    drafting: BTreeSet<String>,
    /// Что из сохранённого человеком сейчас проверяют: задача и отпечаток.
    trying: Option<(String, u64)>,
    /// Вопросы, чей срок вышел: задача и текст. На диск не пишется: после перезапуска срок сверят заново.
    due: HashMap<String, String>,
}

impl Engine {
    /// Движок очереди — новой или прочитанной с диска после перезапуска.
    pub fn new(mut queue: Queue) -> Self {
        if queue.pause.is_none()
            && let Some(lost) = queue.jobs.iter().find(|j| queue.lost(j))
        {
            queue.pause = Some(Pause::LaunchLost { issue: lost.issue.clone() });
        }
        Self {
            queue,
            live: None,
            seen: HashMap::new(),
            told: true,
            yes_for: None,
            renewing: HashSet::new(),
            held: BTreeMap::new(),
            drafting: BTreeSet::new(),
            trying: None,
            due: HashMap::new(),
        }
    }

    /// Запоминает, чью проверку безопасности ждут; `true` — список изменился и очередь пора записать.
    pub fn reviews(&mut self, issues: BTreeSet<String>) -> bool {
        let changed = self.queue.reviewing != issues;
        self.queue.reviewing = issues;
        changed
    }

    pub fn queue(&self) -> &Queue {
        &self.queue
    }

    /// Запоминает, что человека позвали из-за `what`; `false` — его из-за этого уже звали.
    pub fn call(&mut self, what: String) -> bool {
        self.queue.called.insert(what)
    }

    /// Человек ставит очередь на паузу: новых задач она не берёт, начатые ведёт до конца.
    pub fn pause(&mut self) {
        self.stop_at(Pause::User);
    }

    /// Человек меняет срок отложенного запуска.
    pub fn begin(&mut self, at: Option<Timestamp>, alone: bool) {
        (self.queue.begin, self.queue.alone) = (at, alone);
    }

    /// Что стало с полным прогоном в конце набора.
    pub fn whole(&mut self, now: WholeRun) {
        self.queue.whole = now;
    }

    /// Прогон завёл задачу или открыл прежнюю: стоять на «все задачи закрыты» больше нельзя, иначе окно предложило бы
    /// влить то, что прогон забраковал. Пауза человека остаётся.
    pub fn more(&mut self) {
        self.queue.whole = WholeRun::Ran;
        if self.queue.pause == Some(Pause::Closed) {
            self.pause();
        }
    }

    /// Эпик целиком не проверен, и дальше решает человек.
    pub fn not_whole(&mut self, error: String) {
        self.stop_at(Pause::Whole { error });
    }

    /// Человек меняет пределы расходов; `None` — оставить прежний.
    pub fn set_budget(&mut self, run: Option<u64>, day: Option<u64>) {
        self.queue.budget = run.or(self.queue.budget);
        self.queue.day_budget = day.or(self.queue.day_budget);
    }

    /// Человек продолжает очередь: всё, что застряло, пробуем снова.
    pub fn resume(&mut self) {
        self.yes_for = match &self.queue.pause {
            Some(Pause::Ask { issue }) => Some(issue.clone()),
            _ => None,
        };
        self.queue.pause = None;
        // Запуск, чей ответ потерян: задача снова ждёт в очереди.
        let lost: Vec<_> = self.queue.jobs.iter().filter(|j| self.queue.lost(j)).map(|j| j.issue.clone()).collect();
        self.queue.jobs.retain(|j| !lost.contains(&j.issue));
        let stuck: Vec<_> =
            self.queue.parked.iter().filter(|p| !p.why.waits() && !p.why.consent()).map(|p| p.issue.clone()).collect();
        // Застрявшие не бывают `Limit` (см. `returns`), поэтому аккаунт тут не важен.
        for issue in stuck {
            self.retry(&issue, &HashSet::new());
        }
        self.queue.stuck.clear();
        // Идущая проверка ответит и после паузы: вторая повторила бы её.
        self.seen.retain(|_, s| matches!(s.check, Some(Check::Running)));
        for seen in self.seen.values_mut() {
            *seen = Seen { check: Some(Check::Running), ..Seen::default() };
        }
        // Остановленную сессию могли продолжить в терминале: будить — только по свежему списку.
        self.live = None;
        self.told = true;
    }

    /// Очередь теперь сама принимает убранные тесты и скиллы (`queue.accept_changes`): отложенную из-за
    /// них одних работу проверяют ещё раз. Это не согласие. Ту, где есть хуки или файлы сборки, не
    /// трогают: она снова отложилась бы и остановила очередь раньше новых задач.
    pub fn accept_cuts(&mut self) {
        for p in &mut self.queue.parked {
            if matches!(p.why, Why::Check { flaw: Flaw::TestsCut { free: true, .. }, .. }) {
                p.why = Why::Recheck;
                self.queue.fixes.remove(&p.issue);
                self.queue.failed.remove(&p.issue);
                self.queue.stuck.remove(&p.issue);
            }
        }
    }

    /// Человек возвращает отложенную задачу. `false` — она не отложена или ждёт ответа.
    /// `away` — сессии на чужом аккаунте: их лимит не лимит очереди.
    pub fn retry(&mut self, issue: &str, away: &HashSet<String>) -> bool {
        if !self.takes_retry(issue) {
            return false;
        }
        let q = &mut self.queue;
        let Some(p) = q.parked.iter_mut().find(|p| p.issue == issue) else { return false };
        match p.why {
            Why::Question { .. } | Why::Dialog => return false,
            // Лимит очереди держит задачи своего аккаунта; снимать его ради чужой сессии нельзя.
            Why::Limit { .. } if !p.session.as_ref().is_some_and(|s| away.contains(s)) => q.limit = None,
            Why::Limit { .. } => {}
            Why::NoCriteria => {
                q.bare.insert(issue.to_owned());
            }
            Why::Plan { .. } => {
                if let Some(plan) = q.plans.get_mut(issue) {
                    plan.agreed = true;
                }
            }
            Why::Cost { micros, tokens, .. } => {
                q.paid.insert(issue.to_owned(), micros);
                q.paid_tokens.insert(issue.to_owned(), tokens);
            }
            Why::Check { flaw: Flaw::TestsCut { ref tests, .. }, .. } => {
                q.agreed.entry(issue.to_owned()).or_default().extend(tests.iter().cloned());
            }
            Why::Check { flaw: Flaw::Unreviewed, .. } => {
                q.unreviewed.remove(issue);
            }
            Why::Check {
                flaw:
                    Flaw::ChecksChanged { ref mark, .. }
                    | Flaw::GitChanged { ref mark, .. }
                    | Flaw::PersonChanged { ref mark, .. },
                ..
            } => {
                q.agreed.entry(issue.to_owned()).or_default().push(mark.clone());
            }
            Why::Check { flaw: Flaw::Held { ref mark, before }, .. } => {
                q.agreed.entry(issue.to_owned()).or_default().push(before.consent(mark));
            }
            _ => {}
        }
        // Причину человек мог устранить сам: сначала проверка, а не агент.
        p.why = if matches!(p.why, Why::Check { .. }) { Why::Recheck } else { Why::Ready };
        q.launches.remove(issue);
        q.nudges.remove(issue);
        q.halts.remove(issue);
        q.fixes.remove(issue);
        q.failed.remove(issue);
        q.stuck.remove(issue);
        q.unstick();
        true
    }

    /// Можно ли по слову человека отдать задачу модели сильнее: работа не прошла то, что чинит агент.
    pub fn takes_raise(&self, issue: &str) -> bool {
        !self.queue.mine.contains(issue)
            && self
                .queue
                .parked(issue)
                .is_some_and(|p| p.session.is_some() && matches!(&p.why, Why::Check { flaw, .. } if flaw.for_agent()))
    }

    /// Человек отдал задачу модели уровня `level`: та же ветка, новая сессия, всё пробованное — в её
    /// словах. `false` — задача этого не ждёт или уже на таком уровне.
    pub fn raise(&mut self, issue: &str, level: rate::Level) -> bool {
        if !self.takes_raise(issue) || self.queue.raised(issue) >= Some(level) {
            return false;
        }
        let q = &mut self.queue;
        let Some(p) = q.parked.iter_mut().find(|p| p.issue == issue) else { return false };
        let (Some(from), Why::Check { flaw, .. }) = (p.session.clone(), p.why.clone()) else { return false };
        (p.why, p.words) = (Why::Ready, Words::Fix(flaw));
        let mut tried = q.raised.remove(issue).map(|r| r.tried).unwrap_or_default();
        tried.extend(q.tried.remove(issue).unwrap_or_default());
        tried.drain(..tried.len().saturating_sub(MAX_TRIED));
        q.raised.insert(issue.to_owned(), Raise { level, from, tried });
        q.nudges.remove(issue);
        q.fixes.remove(issue);
        q.failed.remove(issue);
        q.stuck.remove(issue);
        q.unstick();
        true
    }

    /// Ждёт ли задача ответа человека: вопрос агента, работа, не прошедшая проверку, или план.
    pub fn takes_answer(&self, issue: &str) -> bool {
        !self.queue.mine.contains(issue)
            && (self.undelivered(issue)
                || self.queue.parked(issue).is_some_and(|p| match p.why {
                    Why::Question { .. } | Why::Check { .. } => true,
                    Why::Plan { left, .. } => left > 0,
                    _ => false,
                }))
    }

    /// Решили, что агент ответит сам, но ему этого ещё не сказали: слово человека пока сильнее.
    fn undelivered(&self, issue: &str) -> bool {
        let q = &self.queue;
        let words = q.job(issue).filter(|j| j.stopped).map(|j| &j.words);
        // Её саму могли отложить по другой причине: лимит, сбой.
        matches!(words.or_else(|| q.parked(issue).map(|p| &p.words)), Some(Words::Decide { .. }))
    }

    /// Правила сменились: сроки вопросов считаются заново, и у тех, кому велели решать, но ещё не сказали.
    fn recall(&mut self) {
        self.due.clear();
        let jobs = self.queue.jobs.iter_mut().filter(|j| j.stopped).map(|j| &mut j.words);
        for words in jobs.chain(self.queue.parked.iter_mut().map(|p| &mut p.words)) {
            if matches!(words, Words::Decide { .. }) {
                // Сам вопрос ещё в комментариях: перед побудкой его прочтут и отложат задачу снова.
                *words = Words::GoOn;
            }
        }
    }

    /// До какого времени вопрос задачи ждёт человека; `None` — без срока.
    pub fn deadline(&self, issue: &str, forest: &Forest, past: &Past) -> Option<Timestamp> {
        let q = &self.queue;
        let p = q.parked(issue).filter(|p| p.session.is_some() && !q.mine.contains(issue))?;
        let Why::Question { text } = &p.why else { return None };
        // На паузе человек здесь сам, а повтор решённого вопроса значит, что без него не обойтись.
        if q.pause.is_some() || q.decided.get(issue).is_some_and(|all| all.contains(text)) {
            return None;
        }
        let minutes = kinds::decides(forest.get(issue)?, q.always, &q.rules, past, text)?;
        Some(p.since + SignedDuration::from_mins(minutes.into()))
    }

    /// Вопросы, чей срок вышел: ближайший шаг вернёт их агентам, когда будет место.
    pub fn overdue(&mut self, due: HashMap<String, String>) {
        self.due = due;
    }

    /// Просьба решить самому сейчас уйдёт агенту: второй раз о том же его не попросят.
    pub fn delegated(&mut self, issue: &str, question: &str) {
        self.queue.decided.entry(issue.to_owned()).or_default().insert(question.to_owned());
    }

    /// Пока ждали места, у задачи появился другой вопрос: его срок считается заново.
    pub fn asked_anew(&mut self, issue: &str, text: String, now: Timestamp) {
        if let Some(job) = self.queue.job(issue).cloned() {
            self.park(issue, job.session, Why::Question { text }, now);
        }
    }

    /// Можно ли вернуть задачу: отложена, а не ждёт ответа. Ту, что пишет человек, сдают или отдают агенту.
    pub fn takes_retry(&self, issue: &str) -> bool {
        self.queue.parked(issue).is_some_and(|p| {
            !matches!(p.why, Why::Question { .. } | Why::Dialog | Why::Planning | Why::Taking | Why::Mine { .. })
        })
    }

    /// Можно ли проверить работу задачи как есть: сессия остановилась, не сдав её словом READY, или код
    /// писал человек.
    pub fn takes_recheck(&self, issue: &str) -> bool {
        self.queue
            .parked(issue)
            .is_some_and(|p| matches!(p.why, Why::Question { .. } | Why::Ended | Why::Cost { .. } | Why::Mine { .. }))
    }

    /// Можно ли человеку взять задачу себе — новую, отложенную или забрать у работающей сессии. `alone` —
    /// общей ветки нет.
    pub fn takes_over(&self, issue: &str, forest: &Forest, alone: bool) -> Result<(), NotTaken> {
        if alone {
            return Err(NotTaken::Alone);
        }
        if forest.get(issue).is_none() {
            return Err(NotTaken::Unknown);
        }
        if let Some(hold) = forest.hold(issue).filter(|h| !matches!(h, Hold::Working | Hold::Human)) {
            return Err(NotTaken::Held(hold));
        }
        // Не подготовленную копию готовят ещё раз тем же поручением.
        let ready = |p: &Parked| !matches!(p.why, Why::Mine { flaw: Some(Flaw::Failed { .. }) });
        if self.queue.mine.contains(issue) && self.queue.parked(issue).is_none_or(ready) {
            return Err(NotTaken::Yours);
        }
        // Начатую с `hold` ещё можно отбросить, а эта уже вливает.
        let check = self.seen.get(issue).and_then(|s| s.check.as_ref());
        let going = matches!(check, Some(Check::Running)) && !matches!(self.held.get(issue), Some(Held::Waits(_)));
        if going || self.queue.job(issue).is_some() && self.queue.merged.contains(issue) {
            return Err(NotTaken::Checked);
        }
        Ok(())
    }

    /// Человек берёт задачу себе. Сессию остановит и копию подготовит ближайший шаг.
    pub fn take_over(&mut self, issue: &str, forest: &Forest, alone: bool, now: Timestamp) -> Result<(), NotTaken> {
        self.takes_over(issue, forest, alone)?;
        let q = &self.queue;
        let session = q.job(issue).map(|j| &j.session).or_else(|| q.parked(issue).map(|p| &p.session));
        let session = session.cloned().flatten();
        self.queue.mine.insert(issue.to_owned());
        self.queue.coded.insert(issue.to_owned());
        self.queue.trials.remove(issue);
        // Согласия и находки были о работе агента. Убранная из очереди возвращается тем, что её взяли.
        self.queue.agreed.remove(issue);
        self.queue.flaws.remove(issue);
        self.queue.merged.remove(issue);
        self.queue.dropped.remove(issue);
        self.queue.done.retain(|d| d != issue);
        self.queue.stuck.remove(issue);
        self.queue.unstick();
        self.park(issue, session, Why::Taking, now);
        Ok(())
    }

    /// Задача «Делаю сам», до которой дошла очередь: код отдают человеку.
    fn hand_to_person(&mut self, issue: &str, v: &View) -> Decision {
        match self.take_over(issue, v.forest, v.alone, v.now) {
            Ok(()) => self.prepare(v).unwrap_or(Decision::Wait),
            // Агенту её не отдают: человек выбрал писать сам и должен узнать, почему не вышло.
            Err(why) => {
                self.queue.mine.insert(issue.to_owned());
                let flaw = Some(Flaw::Failed { error: words::not_taken(&why) });
                self.park(issue, None, Why::Mine { flaw }, v.now)
            }
        }
    }

    /// Задача, которую берёт человек: её готовят раньше всего и на паузе тоже.
    fn prepare(&self, v: &View) -> Option<Decision> {
        let open = |id: &str| v.forest.get(id).is_some_and(|is| !is.closed());
        let p = self.queue.parked.iter().find(|p| p.why == Why::Taking && open(&p.issue))?;
        Some(Decision::Prepare { issue: p.issue.clone(), session: p.session.clone() })
    }

    /// Ответ на `Prepare`: копия готова, писать код может человек — или почему её нет.
    pub fn prepared(&mut self, issue: &str, session: Option<String>, result: Result<(), String>, now: Timestamp) {
        if let Some(p) = self.queue.parked.iter_mut().find(|p| p.issue == issue && p.why == Why::Taking) {
            p.since = now;
            p.session = session;
            p.why = Why::Mine { flaw: result.err().map(|error| Flaw::Failed { error }) };
        }
    }

    /// Ответ на `Prepare`: сессию остановить не вышло, и задача остаётся за ней.
    pub fn kept(&mut self, issue: &str, session: String, now: Timestamp) {
        let Some(p) = self.queue.parked.iter().find(|p| p.issue == issue && p.why == Why::Taking).cloned() else {
            return;
        };
        self.queue.mine.remove(issue);
        self.unpark(&Parked { session: Some(session), ..p }, now, false);
    }

    /// Можно ли отдать задачу агенту: код писал человек, и сейчас её не проверяют.
    pub fn gives(&self, issue: &str) -> bool {
        let waits = |p: &Parked| matches!(p.why, Why::Mine { .. } | Why::Check { .. });
        self.queue.mine.contains(issue) && self.queue.parked(issue).is_some_and(waits)
    }

    /// Дальше пишет агент — в той же копии, как только будет место. `false` — отдавать нечего.
    pub fn give(&mut self, issue: &str) -> bool {
        if !self.gives(issue) {
            return false;
        }
        let q = &mut self.queue;
        let Some(p) = q.parked.iter_mut().find(|p| p.issue == issue) else { return false };
        let flaw = match std::mem::replace(&mut p.why, Why::Ready) {
            Why::Mine { flaw } => flaw,
            Why::Check { flaw, .. } => Some(flaw),
            _ => None,
        };
        p.words = Words::Given(flaw);
        q.mine.remove(issue);
        q.trials.remove(issue);
        q.launches.remove(issue);
        q.nudges.remove(issue);
        q.halts.remove(issue);
        q.fixes.remove(issue);
        q.failed.remove(issue);
        q.unstick();
        true
    }

    /// Сохранённое человеком, которое пора проверить: новое и уже не меняется.
    fn attempt(&mut self, v: &View) -> Option<Decision> {
        // Проверка сданной работы важнее, а двум сразу компьютер не потянуть.
        let checks = self.seen.values().any(|s| matches!(s.check, Some(Check::Running)));
        let mut found = None;
        for p in self.queue.parked.iter().filter(|p| matches!(p.why, Why::Mine { .. })) {
            let Some(&Saved { mark, clean, since }) = v.saved.get(&p.issue) else { continue };
            match self.queue.trials.get(&p.issue) {
                // Чистая копия — та, с которой человек начал или которую только что сдал.
                None if clean => {
                    let first = Trial { mark, at: v.now, passed: None, tail: String::new() };
                    self.queue.trials.insert(p.issue.clone(), first);
                }
                Some(t) if t.passed.is_some() && v.now.duration_since(t.at) < AGAIN => {}
                known if known.is_some_and(|t| t.mark == mark) || v.now.duration_since(since) < SAVED => {}
                _ => found = found.or(Some((p.issue.clone(), mark))),
            }
        }
        let (issue, mark) = found.filter(|_| self.trying.is_none() && !checks && v.strain.is_none())?;
        self.trying = Some((issue.clone(), mark));
        Some(Decision::Try { issue })
    }

    /// Ответ на `Try`: прошла ли проверка и конец её вывода. `None` — её оборвали, и сохранённое
    /// проверят снова.
    pub fn tried(&mut self, issue: &str, result: Tried, now: Timestamp) {
        let Some((_, mark)) = self.trying.take_if(|(id, _)| id == issue) else { return };
        let Some((passed, tail)) = result else { return };
        // Пока шла проверка, задачу могли сдать или отдать.
        if self.queue.parked(issue).is_some_and(|p| matches!(p.why, Why::Mine { .. })) {
            self.queue.trials.insert(issue.to_owned(), Trial { mark, at: now, passed, tail });
        }
    }

    /// Человек сдаёт работу задачи за сессию: её проверят и вольют, не будя сессию. Ответ разбудил
    /// бы её, а через пять минут ожидания это перезапись всего контекста в кеш. `false` — нечего.
    pub fn recheck(&mut self, issue: &str) -> bool {
        if !self.takes_recheck(issue) {
            return false;
        }
        let q = &mut self.queue;
        let Some(p) = q.parked.iter_mut().find(|p| p.issue == issue) else { return false };
        (p.why, p.words) = (Why::Recheck, Words::GoOn);
        q.handed.insert(issue.to_owned());
        q.nudges.remove(issue);
        q.fixes.remove(issue);
        q.failed.remove(issue);
        q.stuck.remove(issue);
        // Очередь закоммитит сданное сама: это не новое сохранение.
        q.trials.remove(issue);
        true
    }

    /// На вопрос задачи ответили или сказали, что делать с её работой. `false` — она этого не ждёт.
    pub fn answered(&mut self, issue: &str, words: Words) -> bool {
        if !self.takes_answer(issue) {
            return false;
        }
        if self.undelivered(issue) {
            let job = self.queue.jobs.iter_mut().find(|j| j.issue == issue).map(|j| &mut j.words);
            let held = self.queue.parked.iter_mut().find(|p| p.issue == issue).map(|p| &mut p.words);
            return job.or(held).map(|old| *old = words).is_some();
        }
        let Some(p) = self.queue.parked.iter_mut().find(|p| p.issue == issue) else { return false };
        if let (Why::Plan { .. }, Words::Answer(remark)) = (&p.why, &words) {
            self.queue.plans.entry(issue.to_owned()).or_default().remarks.push(remark.clone());
            p.why = Why::Planning;
            return true;
        }
        p.why = Why::Ready;
        p.words = words;
        self.queue.nudges.remove(issue);
        self.queue.fixes.remove(issue);
        self.queue.failed.remove(issue);
        self.queue.stuck.remove(issue);
        true
    }

    /// Ответ на `ReadTalk`: вопрос без ответа, если он есть.
    pub fn talk(&mut self, issue: &str, question: Option<String>) {
        self.seen.entry(issue.to_owned()).or_default().talk = Some(question);
    }

    /// Ответ на `Plan`: пункты плана или почему его нет.
    pub fn planned(&mut self, issue: &str, result: Result<Vec<String>, String>, now: Timestamp) {
        self.drafting.remove(issue);
        // Пока план составляли, задачу могли закрыть, убрать или снять с режима.
        let Some(p) = self.queue.parked.iter_mut().find(|p| p.issue == issue && p.why == Why::Planning) else { return };
        p.since = now;
        p.why = match result {
            Ok(steps) => {
                let plan = self.queue.plans.entry(issue.to_owned()).or_default();
                plan.steps.clone_from(&steps);
                Why::Plan { steps, left: plan::REMARKS.saturating_sub(plan.remarks.len() as u32) }
            }
            Err(error) => {
                self.queue.stuck.insert(issue.to_owned());
                Why::NoPlan { error }
            }
        };
    }

    /// Составляют ли сейчас чей-нибудь план: он уже оплачен, и бросать его незачем.
    pub fn drafting(&self) -> bool {
        !self.drafting.is_empty()
    }

    /// Нужен ли задаче план и согласие с ним, прежде чем писать код.
    fn unplanned(&self, issue: &str, v: &View) -> bool {
        v.forest.get(issue).is_some_and(|is| self.wants_plan(is, v))
            && !self.queue.plans.get(issue).is_some_and(|p| p.agreed)
    }

    fn wants_plan(&self, is: &Issue, v: &View) -> bool {
        let (always, rules) = self.terms_for(is, v);
        kinds::before_code(is, always, rules, self.queue.coded.contains(&is.id))
    }

    /// «Всегда» и правила видов, какими они для задачи сейчас: без человека «решать самой» их снимает.
    fn terms_for(&self, is: &Issue, v: &View) -> (bool, &Rules) {
        let q = &self.queue;
        if q.alone && v.absent {
            kinds::unattended(is, q.always, &q.rules, &q.kept, None, &Touched::default())
        } else {
            (q.always, &q.rules)
        }
    }

    /// Остановки по видам задач поменяли.
    /// Остановки из файла проекта: их «ночью решать самой» не снимает.
    pub fn keep_rules(&mut self, kept: Rules) {
        self.queue.kept = kept;
    }

    pub fn call_rules(&mut self, rules: Rules) {
        self.queue.rules = rules;
        self.recall();
    }

    /// Человек поменял «Звать меня»; `always` — нужен перед каждым планом и слиянием.
    pub fn call_always(&mut self, always: bool) {
        self.queue.always = always;
        self.recall();
    }

    /// План, который пора составить.
    fn draft(&mut self, v: &View) -> Option<Decision> {
        if self.queue.pause.is_some() || self.limited(v.now) {
            return None;
        }
        let mut waits = self.queue.parked.iter().filter(|p| p.why == Why::Planning).map(|p| &p.issue);
        let issue = waits.find(|id| !self.drafting.contains(*id))?.clone();
        self.drafting.insert(issue.clone());
        Some(Decision::Plan { issue })
    }

    /// Ответ на `Check`: работа влита, а задача закрыта — или что помешало.
    pub fn checked(&mut self, issue: &str, result: Result<(), Flaw>) {
        if self.held.remove(issue) == Some(Held::Dropped) {
            return;
        }
        if self.queue.job(issue).is_some() {
            if result.is_ok() {
                self.queue.merged.insert(issue.to_owned());
            }
            let check = result.map_or_else(Check::Failed, |()| Check::Merged);
            self.seen.entry(issue.to_owned()).or_default().check = Some(check);
        }
    }

    /// Очередь останавливают, и шага, что назвал бы влитую задачу сделанной, уже не будет.
    /// Влита — значит и закрыта: проверка отвечает `Ok` после закрытия. Возвращает названных впервые.
    pub fn settle(&mut self) -> Vec<(String, Option<String>)> {
        let jobs = self.queue.jobs.iter().map(|j| (&j.issue, &j.session));
        let held = jobs.chain(self.queue.parked.iter().map(|p| (&p.issue, &p.session)));
        let new = |id: &String| self.queue.merged.contains(id) && !self.queue.done.contains(id);
        let landed: Vec<_> = held.filter(|(id, _)| new(id)).map(|(id, s)| (id.clone(), s.clone())).collect();
        for (issue, _) in &landed {
            self.start_over(issue);
            self.queue.done.push(issue.clone());
        }
        landed
    }

    /// Задачи `issues` пойдут в этом порядке; того, что они ждут, это не отменяет.
    pub fn reorder(&mut self, issues: Vec<String>) {
        self.queue.order = issues;
    }

    /// Убирает задачу из очереди, а убранную возвращает. `false` — её делает живой агент.
    pub fn toggle_drop(&mut self, issue: &str) -> bool {
        if self.queue.dropped.remove(issue) {
            return true;
        }
        if self.queue.job(issue).is_some_and(|j| !j.stopped) {
            return false;
        }
        self.start_over(issue);
        self.queue.dropped.insert(issue.to_owned());
        true
    }

    /// [`Engine::toggle_drop`], которому известно и про убранное из кончившихся очередей (`before`, см.
    /// `Board::dropped`): такую задачу, если очередь сама её не берёт, возвращают, а не убирают ещё раз.
    pub fn drop_or_return(&mut self, issue: &str, before: bool, forest: &Forest) -> bool {
        let remembered = before && !self.queue.dropped.contains(issue) && !self.queue.takes(issue, forest);
        remembered || self.toggle_drop(issue)
    }

    /// Человек остановил агента задачи: очередь стоит, остальные агенты работают.
    pub fn halted(&mut self, issue: &str) {
        if let Some(j) = self.queue.job_mut(issue) {
            j.stopped = true;
            self.stop_at(Pause::Stopped);
        }
    }

    /// Ответ на `ListSessions`; `None` — список не прочитался.
    pub fn sessions(&mut self, sessions: Option<Vec<Session>>, at: Timestamp) {
        self.live = Some(Listing { at, sessions });
    }

    /// Сессия задачи появилась или продолжена.
    pub fn launched(&mut self, issue: &str, session: String, now: Timestamp) {
        if let Some(j) = self.queue.job_mut(issue) {
            *j = Job {
                issue: j.issue.clone(),
                session: Some(session),
                since: now,
                stopped: false,
                words: Words::default(),
            };
        }
        self.renewing.remove(issue);
        self.seen.remove(issue);
    }

    /// Сессия не запустилась или не разбужена: следующая попытка начнёт новую. Не сменилась —
    /// прежняя остаётся за задачей вместе с тем, что ей хотели сказать.
    pub fn launch_failed(&mut self, issue: &str, error: String, now: Timestamp) {
        if self.queue.job(issue).is_some_and(|j| !j.stopped) {
            // «Дальше» было сказано об этой задаче, а не о той, что займёт её место.
            self.told = false;
        }
        let kept = self.queue.job(issue).filter(|_| self.renewing.contains(issue)).cloned();
        self.renewing.remove(issue);
        let session = kept.as_ref().and_then(|j| j.session.clone());
        self.park(issue, session, Why::NotLaunched { error }, now);
        if let Some(job) = kept
            && let Some(p) = self.queue.parked.iter_mut().find(|p| p.issue == issue)
        {
            p.words = job.words;
        }
    }

    pub fn step(&mut self, v: &View) -> Decision {
        if let Some(d) = self.outdated(v) {
            return d;
        }
        if let Some(d) = self.prepare(v).or_else(|| self.attempt(v)) {
            return d;
        }
        let set = v.forest.set(&self.queue.target);
        let paused = self.queue.pause.is_some();
        if set.is_none() && !paused {
            return self.stop_at(Pause::TargetGone);
        }
        // К набору добавили задачу: «все закрыты» — уже неправда.
        if self.queue.pause == Some(Pause::Closed) && set.as_ref().is_some_and(|s| !self.left(s).all_closed()) {
            self.pause();
        }
        // Сначала освобождаются места, потом возвращаются отложенные и лишь затем берутся новые.
        for recover in [false, true] {
            if recover {
                // Раньше пределов, лимитов и темпа: они придерживают новое, а здесь осталось влить
                // готовое. И раньше возврата отложенных: он начал бы такой задаче новую сессию.
                // Пауза, как и своим начатым, не мешает.
                if let Some(d) = set.as_ref().and_then(|s| self.adopt(&self.left(s), v)) {
                    return d;
                }
                for parked in self.queue.parked.clone() {
                    // Закрытую отмечаем и на паузе: новой сессии ей не нужно.
                    let closed = || v.forest.get(&parked.issue).is_some_and(Issue::closed);
                    let mine = self.queue.mine.contains(&parked.issue);
                    if !paused || parked.session.is_some() || mine || closed() {
                        self.recover(&parked, v);
                    }
                }
            }
            for job in self.queue.jobs.clone() {
                // Закрытую задачу отмечаем, даже если сейчас её не ведём.
                if !self.queue.leads(&job) && v.forest.get(&job.issue).is_some_and(|is| !is.closed()) {
                    continue;
                }
                match self.follow(&job, v) {
                    Decision::Wait => {}
                    d => return d,
                }
            }
        }
        if let Some(d) = self.draft(v) {
            return d;
        }
        let Some(set) = set.filter(|_| !paused) else {
            let done = self.ended(v.forest) && !self.queue.pause.as_ref().is_some_and(Pause::holds_end);
            // Очередь стоит, а с --ask каждый шаг ждёт «да»: конец эпика — полный прогон, ему тоже. Без --ask
            // на паузе начинают только первый: повтор влил бы и то, что пришло после согласия.
            return match self.queue.pause {
                Some(_) if done && (v.ask || self.queue.whole != WholeRun::Never) => self.stop_at(Pause::Closed),
                _ if done => Decision::Finished,
                _ => Decision::Wait,
            };
        };
        // Пока застрявшие подряд задачи отложены, остальные ждёт то же самое.
        if self.queue.stuck.len() >= MAX_STUCK {
            let issues = std::mem::take(&mut self.queue.stuck).into_iter().collect();
            return self.stop_at(Pause::Stuck { issues });
        }
        let set = self.left(&set);
        // Только когда есть что не брать: иначе очередь, дошедшая до конца, встала бы из-за денег.
        // И не вне часов или без розетки: к их началу могут настать новые сутки со своим пределом.
        let may = !v.closed() && self.untaken(&set, v.forest);
        if let Some(why) = self.over(v).filter(|_| may) {
            return self.stop_at(why);
        }
        self.take(&set, v)
    }

    /// Все задачи набора закрыты — в том числе без очереди — и ни одну она не ведёт.
    pub fn ended(&self, forest: &Forest) -> bool {
        let all = forest.set(&self.queue.target).is_some_and(|s| self.left(&s).all_closed());
        all && self.queue.jobs.is_empty()
    }

    /// Отбрасывает проверку, которой уже не разрешат вливать: агент изменил работу, или задачу
    /// закрыли, отложили, вернули сессии.
    fn outdated(&mut self, v: &View) -> Option<Decision> {
        let old = |id: &str| {
            v.changed.contains(id)
                || self.queue.job(id).is_none_or(|j| j.stopped)
                || v.forest.get(id).is_none_or(Issue::closed)
        };
        let waits = self.held.iter().filter(|(_, h)| matches!(h, Held::Waits(_)));
        let issue = waits.map(|(id, _)| id).find(|id| old(id))?.clone();
        self.held.insert(issue.clone(), Held::Dropped);
        if let Some(seen) = self.seen.get_mut(&issue) {
            seen.check = None;
        }
        Some(Decision::Drop { issue })
    }

    /// Предел расходов, до которого дошли.
    fn over(&self, v: &View) -> Option<Pause> {
        let q = &self.queue;
        [(q.budget, v.spent, false), (q.day_budget, v.spent_today, true)].into_iter().find_map(|(limit, spent, day)| {
            let limit = limit.filter(|limit| spent >= *limit)?;
            Some(Pause::Budget { spent, limit, day })
        })
    }

    /// Есть ли задача, за которую очередь ещё не бралась.
    fn untaken(&self, set: &Set, forest: &Forest) -> bool {
        let q = &self.queue;
        set.0.iter().any(|r| {
            !r.closed
                && q.job(&r.id).is_none()
                && q.parked(&r.id).is_none()
                && forest.get(&r.id).is_some_and(|x| !x.labels.iter().any(|l| l == HUMAN_LABEL))
        })
    }

    /// Возвращает отложенную задачу, если её причина прошла.
    fn recover(&mut self, p: &Parked, v: &View) {
        let Some(is) = v.forest.get(&p.issue) else {
            self.queue.parked.retain(|x| x.issue != p.issue); // задачу удалили
            self.queue.mine.remove(&p.issue);
            return;
        };
        // Закрытую без критериев доводят, как любую: иначе она не стала бы сделанной.
        if p.why == Why::NoCriteria && !is.closed() {
            // Критерии дописали: дальше она — обычная новая задача.
            if !rate::unspecified(is) {
                self.queue.parked.retain(|x| x.issue != p.issue);
            }
            return;
        }
        // Задачу сняли с режима: дальше она — обычная новая.
        if p.why.plans() && !is.closed() {
            if !self.wants_plan(is, v) {
                self.queue.stuck.remove(&p.issue);
                self.queue.plans.remove(&p.issue);
                self.queue.parked.retain(|x| x.issue != p.issue);
            }
            return;
        }
        let state = self
            .live
            .as_ref()
            .filter(|l| l.at > p.since)
            .and_then(|l| l.sessions.as_ref())
            .map(|all| all.iter().find(|s| Some(&s.id) == p.session.as_ref()).map(|s| s.state));
        let came_back = match &p.why {
            Why::Dialog => state.is_some_and(|s| s != Some(State::Waiting)),
            Why::Silent => {
                let pulse = p.session.as_ref().and_then(|s| v.pulses.get(s));
                pulse.is_some_and(|x| x.last > p.since) || state.is_some_and(|s| s != Some(State::Working))
            }
            _ => false,
        };
        if is.closed() || came_back {
            self.queue.stuck.remove(&p.issue);
            return self.unpark(p, v.now, false);
        }
        // Проверке лимит подписки не нужен.
        let due = match p.why {
            Why::Limit { until } | Why::Server { until } => until <= v.now && !self.holds(p.session.as_ref(), v),
            Why::Ready => !self.holds(p.session.as_ref(), v),
            Why::Recheck => true,
            Why::Question { ref text } => {
                let overdue = self.due.get(&p.issue) == Some(text) && self.queue.pause.is_none();
                overdue && !self.holds(p.session.as_ref(), v)
            }
            _ => false,
        };
        // Сданное человеком места сессии не ждёт.
        if due && (self.vacant(v) || self.queue.mine.contains(&p.issue)) {
            self.unpark(p, v.now, !matches!(p.why, Why::Recheck));
            self.due.remove(&p.issue);
            let reserved = self.queue.rules.reserved();
            if let (Why::Question { text }, Some(job)) = (&p.why, self.queue.job_mut(&p.issue)) {
                job.words = Words::Decide { question: text.clone(), asked: p.since, reserved };
            }
        }
    }

    fn unpark(&mut self, p: &Parked, now: Timestamp, stopped: bool) {
        self.queue.parked.retain(|x| x.issue != p.issue);
        let words = p.words.clone();
        self.queue.jobs.push(Job { issue: p.issue.clone(), session: p.session.clone(), since: now, stopped, words });
    }

    /// Откладывает задачу: её место свободно, остальные идут дальше.
    fn park(&mut self, issue: &str, session: Option<String>, why: Why, now: Timestamp) -> Decision {
        self.forget(issue);
        // Работа человека не прошла — это не очередь застряла.
        let stuck = !why.waits() && why != Why::HasSession || why == Why::Silent;
        if stuck && !self.queue.mine.contains(issue) {
            self.queue.stuck.insert(issue.to_owned());
        }
        let words = match why {
            Why::Limit { .. } | Why::Server { .. } | Why::Broken | Why::NoAccess => Words::Halted,
            _ => Words::GoOn,
        };
        self.queue.parked.retain(|p| p.issue != issue);
        self.queue.parked.push(Parked { issue: issue.to_owned(), session, since: now, why, words });
        Decision::Wait
    }

    fn limited(&self, now: Timestamp) -> bool {
        self.queue.limit.is_some_and(|until| until > now)
    }

    /// Держит ли лимит очереди эту сессию: у сессии другого аккаунта лимит свой.
    fn holds(&self, session: Option<&String>, v: &View) -> bool {
        self.limited(v.now) && !session.is_some_and(|s| v.away.contains(s))
    }

    /// Набор без убранных задач, в порядке человека.
    fn left(&self, set: &Set) -> Set {
        set.without(|id| self.queue.dropped.contains(id)).ordered(&self.queue.order)
    }

    /// Шаг задачи, которая уже в работе.
    fn follow(&mut self, job: &Job, v: &View) -> Decision {
        let issue = job.issue.as_str();
        let Some(is) = v.forest.get(issue) else {
            self.forget(issue); // задачу удалили
            return Decision::Wait;
        };
        if !is.closed() {
            return if job.stopped { self.wake(job, v) } else { self.check_alive(job, v) };
        }
        // Закрыла её проверка, и она ещё убирает за задачей.
        if matches!(self.seen.get(issue).and_then(|s| s.check.as_ref()), Some(Check::Running)) {
            return Decision::Wait;
        }
        if job.session.is_some() {
            let noticed = *self.seen.entry(issue.to_owned()).or_default().closed.get_or_insert(v.now);
            if self.live.as_ref().is_none_or(|l| l.at < noticed) {
                return Decision::ListSessions;
            }
            // Отсчёт — от закрытия в bd: перезапуск его не начинает заново.
            let since = is.closed_at.map_or(noticed, |at| at.min(noticed));
            match self.session_of(job, v) {
                None => return Decision::Wait, // список не прочитался
                Some(Some(s)) if s != State::Done && v.now.duration_since(since) < CLOSED_HOLD => {
                    return Decision::Wait;
                }
                _ => {}
            }
        }
        self.start_over(issue);
        if !self.queue.done.iter().any(|d| d == issue) {
            self.queue.done.push(issue.to_owned());
        }
        self.queue.stuck.clear();
        if v.unmerged.contains(issue) && !self.queue.merged.contains(issue) {
            return self.stop_at(Pause::Unmerged { issue: issue.to_owned() });
        }
        Decision::Wait
    }

    /// Задача открыта: что с её сессией?
    fn check_alive(&mut self, job: &Job, v: &View) -> Decision {
        // Сдал человек: что с сессией, уже не важно.
        if self.queue.mine.contains(&job.issue) {
            return self.check(job, v, false);
        }
        if job.session.as_ref().is_some_and(|s| v.unreviewed.contains(s)) {
            self.queue.unreviewed.insert(job.issue.clone());
        }
        let pulse = job.session.as_ref().and_then(|s| v.pulses.get(s));
        let handed = self.queue.handed.contains(&job.issue);
        let ready = handed || pulse.is_some_and(|p| p.ready);
        if let Some(pulse) = pulse {
            // Оборванную Claude Code показывает и ждущей, и занятой: верим журналу.
            if let Some(halt) = &pulse.halt
                && halt.at > job.since
                && v.now.duration_since(halt.at) >= QUIET
            {
                return self.halted_by(job, halt, v);
            }
            // Готовую работу осталось влить, а это бесплатно.
            if !ready && let Some(why) = self.beyond(&job.issue, job.session.as_deref(), v) {
                return self.park(&job.issue, job.session.clone(), why, v.now);
            }
        }
        // Список может отставать от запуска; журнал с «готово» доказывает, что сессия уже отработала.
        let said = pulse.filter(|p| p.ready && p.last > job.since).map(|p| p.last);
        let fresh = self
            .live
            .as_ref()
            .is_some_and(|l| l.at.duration_since(job.since) >= v.grace || said.is_some_and(|at| l.at > at));
        let session = self.session_of(job, v).filter(|_| fresh);
        if session == Some(Some(State::Working)) && !ready && self.hung(job, v) {
            return self.shake(job);
        }
        // Сданный ход список показывает занятым ещё минуту, а то и час. Проверять работу это не мешает.
        let early = session == Some(Some(State::Working))
            && pulse.is_some_and(|p| p.ended)
            && said.is_some_and(|at| v.now.duration_since(at) >= SETTLED);
        let seen = self.seen.entry(job.issue.clone()).or_default();
        let done = match session {
            Some(Some(State::Done)) => true,
            Some(Some(State::Working)) if early => true,
            Some(None) => false,
            Some(Some(State::Waiting)) => {
                seen.ended = None;
                let since = *seen.dialog.get_or_insert(v.now);
                if v.now.duration_since(since) >= QUIET {
                    return self.park(&job.issue, job.session.clone(), Why::Dialog, v.now);
                }
                return Decision::Wait;
            }
            Some(Some(State::Working)) | None => {
                (seen.ended, seen.dialog, seen.talk) = (None, None, None);
                let last = pulse.map_or(job.since, |p| p.last).max(job.since).max(v.awake);
                if session.is_some() && pulse.is_some() && v.now.duration_since(last) >= v.patience.quiet_for() {
                    return self.park(&job.issue, job.session.clone(), Why::Silent, v.now);
                }
                return Decision::Wait;
            }
        };
        let ended = *seen.ended.get_or_insert(v.now);
        // Вместе с сессией закрылась бы и проверка безопасности, а найденное ею пропало бы. «Занятую» же мог
        // разбудить хук или человек.
        let hold = early || job.session.as_ref().is_some_and(|s| v.guarded.contains(s));
        let asked = matches!(seen.talk, Some(Some(_)));
        if hold && (!ready || asked) {
            return Decision::Wait;
        }
        // Закрытие могло ещё не дойти: решаем по задачам, прочитанным после конца сессии.
        if v.listed < ended {
            return Decision::ReloadTasks;
        }
        if done && !ready && v.now.duration_since(ended) < QUIET {
            return Decision::Wait;
        }
        // Вопрос сессии закрыл человек, сдав её работу.
        if !handed && let Some(d) = self.asks(job, v.now) {
            return d;
        }
        if ready {
            return self.check(job, v, hold);
        }
        self.queue.halts.remove(&job.issue);
        let n = self.queue.nudges.entry(job.issue.clone()).or_default();
        if *n >= MAX_NUDGES {
            return self.park(&job.issue, job.session.clone(), Why::Ended, v.now);
        }
        *n += 1;
        if let Some(j) = self.queue.job_mut(&job.issue) {
            j.stopped = true;
        }
        self.wake(job, v)
    }

    /// Работала до сна, а после него ни записи, ни команды. Продолженная получает новое `since`,
    /// позже этого сна, поэтому за один сон её продолжают один раз.
    fn hung(&self, job: &Job, v: &View) -> bool {
        let Some(slept) = v.slept else { return false };
        let Some(session) = job.session.as_ref().filter(|s| v.calm.contains(*s)) else { return false };
        let quiet = v.pulses.get(session).is_some_and(|p| !p.running && p.last.max(job.since) < slept);
        quiet
            && v.now.duration_since(slept) >= AFTER_SLEEP
            && !self.holds(job.session.as_ref(), v)
            && !v.guarded.contains(session)
    }

    /// Останавливает зависшую сессию и продолжает её с того же места: то и другое делает `Wake`.
    fn shake(&mut self, job: &Job) -> Decision {
        let Some(session) = job.session.clone() else { return Decision::Wait };
        if let Some(j) = self.queue.job_mut(&job.issue) {
            (j.stopped, j.words) = (true, Words::Slept);
        }
        Decision::Wake { issue: job.issue.clone(), session, words: Words::Slept }
    }

    /// Готовая работа: проверить её, а если не прошла — вернуть агенту или позвать человека.
    /// `hold` — проверять уже можно, а вливать и возвращать рано: идёт проверка безопасности или список
    /// ещё показывает сессию занятой.
    fn check(&mut self, job: &Job, v: &View, hold: bool) -> Decision {
        let check = &mut self.seen.entry(job.issue.clone()).or_default().check;
        let last = job.session.as_ref().and_then(|s| v.pulses.get(s)).map(|p| p.last);
        let unreviewed = self.queue.unreviewed.contains(&job.issue);
        // Непрошедшую вернут агенту: согласия спросят, когда она пройдёт. Остальные без него не вливать.
        if unreviewed && !matches!(check, Some(Check::Failed(_) | Check::Merged)) {
            // Идущую проверку проекта сначала отбросить: сама она не вольёт, но и не кончится.
            if matches!(self.held.get(&job.issue), Some(Held::Waits(_))) {
                self.held.insert(job.issue.clone(), Held::Dropped);
                *check = None;
                return Decision::Drop { issue: job.issue.clone() };
            }
            let why = Why::Check { flaw: Flaw::Unreviewed, repeated: false };
            return self.park(&job.issue, job.session.clone(), why, v.now);
        }
        match self.held.get(&job.issue).copied() {
            Some(Held::Dropped) => return Decision::Wait,
            Some(Held::Waits(since)) => {
                // Эту память стирают и `resume`, и побудка, а проверка всё ещё идёт.
                *check = Some(Check::Running);
                if hold {
                    return Decision::Wait;
                }
                self.held.remove(&job.issue);
                return Decision::Merge { issue: job.issue.clone(), stirred: last != since };
            }
            None => {}
        }
        let flaw = match check {
            None => {
                *check = Some(Check::Running);
                if hold {
                    self.held.insert(job.issue.clone(), Held::Waits(last));
                }
                let agreed = self.queue.agreed.get(&job.issue).cloned().unwrap_or_default();
                return Decision::Check { issue: job.issue.clone(), agreed, hold };
            }
            Some(_) if hold => return Decision::Wait,
            // Влитую закроет ближайшее чтение задач.
            Some(Check::Running | Check::Merged) => return Decision::Wait,
            Some(Check::Failed(flaw)) => flaw.clone(),
        };
        // Не прошла: дальше работу сдаёт сама сессия.
        self.queue.handed.remove(&job.issue);
        // Работу человека чинит он сам: ни сессии, ни счёта исправлений.
        if self.queue.mine.contains(&job.issue) {
            let asks = Why::Check { flaw, repeated: false };
            let why = match asks {
                Why::Check { flaw, .. } if !asks.consent() => Why::Mine { flaw: Some(flaw) },
                asks => asks,
            };
            return self.park(&job.issue, job.session.clone(), why, v.now);
        }
        // Остановка по просьбе человека — не провал: ни попыток, ни модели сильнее.
        if matches!(flaw, Flaw::Held { .. }) {
            self.queue.handed.remove(&job.issue);
            let why = Why::Check { flaw, repeated: false };
            return self.park(&job.issue, job.session.clone(), why, v.now);
        }
        let repeated = self.repeats(&job.issue, &flaw);
        self.queue.flaws.insert(job.issue.clone(), flaw.clone());
        self.queue.halts.remove(&job.issue);
        let n = self.queue.fixes.entry(job.issue.clone()).or_default();
        // Чужой новый код — не ошибка агента.
        *n += u32::from(!matches!(flaw, Flaw::NewCode { .. } | Flaw::Held { .. }));
        if repeated || !flaw.for_agent() || *n > v.patience.fixes {
            let Some((level, from)) = self.stronger(job, &flaw, v) else {
                return self.park(&job.issue, job.session.clone(), Why::Check { flaw, repeated }, v.now);
            };
            self.queue.fixes.remove(&job.issue);
            self.queue.failed.remove(&job.issue);
            let tried = self.queue.tried.remove(&job.issue).unwrap_or_default();
            self.queue.raised.insert(job.issue.clone(), Raise { level, from, tried });
        } else if !self.queue.raised.contains_key(&job.issue) && !matches!(flaw, Flaw::NewCode { .. }) {
            let tried = self.queue.tried.entry(job.issue.clone()).or_default();
            tried.push(flaw.clone());
            let extra = tried.len().saturating_sub(MAX_TRIED);
            tried.drain(..extra);
        }
        self.queue.nudges.remove(&job.issue);
        let Some(j) = self.queue.job_mut(&job.issue) else { return Decision::Wait };
        (j.stopped, j.words) = (true, Words::Fix(flaw));
        // Счёт уже сделан: ответ проверки второй раз не читать.
        self.seen.entry(job.issue.clone()).or_default().check = None;
        Decision::ListSessions
    }

    /// На какой уровень поднять задачу, с которой не справились, и какую сессию сменить; `None` — дальше
    /// решает человек.
    fn stronger(&self, job: &Job, flaw: &Flaw, v: &View) -> Option<(rate::Level, String)> {
        // Без единого исправления (`queue.fixes = 0`) человек просил звать его сразу.
        let may = flaw.for_agent()
            && v.patience.stronger
            && v.patience.fixes > 0
            && !self.queue.raised.contains_key(&job.issue)
            && self.beyond(&job.issue, job.session.as_deref(), v).is_none();
        let level = v.models.get(&job.issue).filter(|_| may).and_then(|m| rate::stronger(m))?;
        Some((level, job.session.clone()?))
    }

    /// Упала ли проверка проекта так же, как в прошлый раз: после такой же ошибки следующая
    /// попытка обычно пустая, а стоит целого хода сессии. Цифры не в счёт: время и длительности
    /// меняются от запуска к запуску.
    fn repeats(&mut self, issue: &str, flaw: &Flaw) -> bool {
        let Flaw::Check { code, tail, .. } = flaw else {
            self.queue.failed.remove(issue);
            return false;
        };
        // Начало обрезанного хвоста — кусок строки: он сдвигается вместе с длиной цифр ниже.
        let whole = tail.strip_prefix('…').and_then(|t| t.split_once('\n')).map_or(tail.as_str(), |(_, rest)| rest);
        let now = (*code, flaky::undated(whole));
        self.queue.failed.insert(issue.to_owned(), now.clone()) == Some(now)
    }

    /// Спросившего не торопим: «продолжай» он примет за разрешение решать самому. `None` —
    /// вопроса без ответа нет.
    fn asks(&mut self, job: &Job, now: Timestamp) -> Option<Decision> {
        match self.seen.entry(job.issue.clone()).or_default().talk.clone() {
            None => Some(Decision::ReadTalk { issue: job.issue.clone() }),
            Some(Some(text)) => Some(self.park(&job.issue, job.session.clone(), Why::Question { text }, now)),
            Some(None) => None,
        }
    }

    /// Ход оборвал отказ API: вернуть задачу, когда он пройдёт.
    fn halted_by(&mut self, job: &Job, halt: &Halt, v: &View) -> Decision {
        let now = v.now;
        let why = match halt.kind {
            HaltKind::Access => Why::NoAccess,
            HaltKind::Limit => {
                let until = halt.until.map_or(halt.at + LIMIT_RETRY, |at| at + AFTER_RESET);
                // Лимит общий для аккаунта: новым и остальным на нём ждать того же.
                if !job.session.as_ref().is_some_and(|s| v.away.contains(s)) {
                    self.queue.limit = self.queue.limit.max(Some(until));
                }
                Why::Limit { until }
            }
            HaltKind::Server => self.retry_at(&job.issue, now).map_or(Why::Broken, |until| Why::Server { until }),
        };
        self.park(&job.issue, job.session.clone(), why, now)
    }

    /// Когда повторить после ещё одного сбоя подряд; `None` — это уже поломка.
    fn retry_at(&mut self, issue: &str, now: Timestamp) -> Option<Timestamp> {
        let n = self.queue.halts.entry(issue.to_owned()).or_default();
        *n += 1;
        let step = RETRY_AFTER[(*n as usize).min(RETRY_AFTER.len()) - 1];
        (*n <= MAX_HALTS).then(|| now + SignedDuration::from_mins(step))
    }

    /// Продолжает остановленную сессию; её не стало — начинает новую.
    fn wake(&mut self, job: &Job, v: &View) -> Decision {
        let now = v.now;
        if self.holds(job.session.as_ref(), v) {
            return Decision::Wait;
        }
        if job.session.is_some() {
            if self.live.is_none() {
                return Decision::ListSessions;
            }
            match self.session_of(job, v) {
                None => return Decision::Wait,
                Some(Some(s)) if s != State::Done => {
                    // Конец хода свежее минуты `session_of` ещё не считает концом. Замечания и
                    // ответ ждут этой минуты: сними `stopped` — и они пропали бы.
                    let over = job.session.as_ref().and_then(|s| v.pulses.get(s)).is_some_and(|p| p.ready && p.ended);
                    if s == State::Working && returned(&job.words) && over {
                        return Decision::Wait;
                    }
                    // Её уже продолжили: вторая копия правила бы то же самое.
                    if let Some(j) = self.queue.job_mut(&job.issue) {
                        j.stopped = false;
                    }
                    return Decision::Wait;
                }
                Some(_) => {}
            }
        }
        // Вопрос мог остаться и у той, чей ход оборвали лимит, потолок или человек.
        if !matches!(job.words, Words::Answer(_) | Words::Hint | Words::Given(_) | Words::Decide { .. })
            && let Some(d) = self.asks(job, v.now)
        {
            return d;
        }
        // До побудки: она заново оплатила бы весь контекст только затем, чтобы остановиться.
        if let Some(why) = self.beyond(&job.issue, job.session.as_deref(), v) {
            let parked = self.park(&job.issue, job.session.clone(), why, now);
            if let Some(p) = self.queue.parked.iter_mut().find(|p| p.issue == job.issue) {
                p.words = job.words.clone();
            }
            return parked;
        }
        let Some(session) = job.session.clone() else { return self.launch(&job.issue, v) };
        let (issue, words) = (job.issue.clone(), job.words.clone());
        let context = if self.queue.raised.get(&issue).is_some_and(|r| r.from == session) {
            // Прежняя уже не справилась: лимит пережидают, а не будят её.
            if self.limited(now) {
                return Decision::Wait;
            }
            v.pulses.get(&session).map_or(0, |p| p.context)
        } else {
            // Новая сессия начинается на аккаунте очереди: пока там лимит, продолжают прежнюю.
            let Some(context) = outgrown(&session, &words, v).filter(|_| !self.limited(now)) else {
                return Decision::Wake { issue, session, words };
            };
            context
        };
        // Очередь могла упасть, уже начав новую: вторая правила бы ту же рабочую копию.
        if v.busy.contains(&issue) {
            return Decision::Wait;
        }
        self.renewing.insert(issue.clone());
        let flaw = self.queue.flaws.get(&issue).filter(|_| !matches!(words, Words::Fix(_) | Words::Given(_))).cloned();
        Decision::Renew { issue, session, words, flaw, context }
    }

    /// Берёт задачу, чью работу сдала сессия прежней очереди. Ещё не сдавшую не ведём: ею мог
    /// заняться человек, когда остановил очередь.
    fn adopt(&mut self, set: &Set, v: &View) -> Option<Decision> {
        if !self.vacant(v) {
            return None;
        }
        let (issue, (session, since)) = set.0.iter().find_map(|r| {
            let former = self.former(&r.id, v)?;
            v.pulses.get(&former.0).is_some_and(|p| p.ready).then(|| (r.id.clone(), former.clone()))
        })?;
        self.queue.parked.retain(|p| p.issue != issue);
        self.queue.stuck.remove(&issue);
        self.queue.jobs.push(Job {
            issue: issue.clone(),
            session: Some(session.clone()),
            since,
            stopped: false,
            words: Words::default(),
        });
        Some(Decision::Adopt { issue, session })
    }

    /// Сессия прежней очереди, чью работу над задачей ещё можно взять.
    fn former<'a>(&self, id: &str, v: &'a View) -> Option<&'a (String, Timestamp)> {
        let q = &self.queue;
        let former = v.former.get(id)?;
        let waits =
            |p: &Parked| p.session.is_some() || !matches!(p.why, Why::HasSession | Why::NoCriteria | Why::Ready);
        let taken = q.job(id).is_some() || q.parked(id).is_some_and(waits);
        // Сделанную и открытую снова прежнее READY не закрывает.
        let past = q.done.iter().any(|d| d == id);
        let human = v.forest.get(id).is_some_and(|x| x.labels.iter().any(|l| l == HUMAN_LABEL));
        let held = !matches!(v.forest.hold(id), None | Some(Hold::Working));
        // Без общей ветки в папке лежит начатое другой сессией: вместе они бы и проверялись.
        let mixed = v.alone && q.parked.iter().any(|p| p.session.is_some());
        (!taken && !past && !human && !held && !mixed).then_some(former)
    }

    /// Может ли сессия прежней очереди ещё сдать работу: ради неё не выходит и очередь на паузе.
    /// Замолчавшую не ждём дольше, чем свою.
    pub fn awaits(&self, v: &View) -> bool {
        let set = v.forest.set(&self.queue.target).map(|s| self.left(&s)).unwrap_or_default();
        // Место занято остановленной человеком: взять сданное всё равно некуда.
        let room = self.vacant(v);
        room && set.0.iter().any(|r| {
            let Some((session, since)) = self.former(&r.id, v) else { return false };
            let pulse = v.pulses.get(session);
            let quiet = v.now.duration_since(pulse.map_or(*since, |p| p.last).max(v.awake));
            pulse.is_some_and(|p| p.ready)
                || (v.blind || v.busy.contains(&r.id)) && quiet < v.patience.quiet_for()
                || v.idle.contains(&r.id) && quiet < QUIET
        })
    }

    /// Готовые задачи, которые не начать рядом с идущими: в «Where to look» назван тот же файл.
    pub fn clashes(&self, v: &View) -> Vec<(String, Hold)> {
        let q = &self.queue;
        if places(v) < 2 && !ahead(v) || q.pause.is_some() {
            return Vec::new();
        }
        // Отложенная, что вернётся сама, займёт место снова: её файлы тоже заняты. Ждущая
        // человека их не держит — иначе его молчание остановило бы и соседей. После плана тоже ждут человека.
        let returns = q.parked.iter().filter(|p| p.why.returns() && p.why != Why::Planning).map(|p| p.issue.as_str());
        let going: Vec<&str> = q.jobs.iter().map(|j| j.issue.as_str()).chain(returns).collect();
        let Some(set) = v.forest.set(&q.target).map(|s| self.left(&s)) else { return Vec::new() };
        let human = |id: &str| v.forest.get(id).is_some_and(|x| x.labels.iter().any(|l| l == HUMAN_LABEL));
        let new = |id: &str| q.job(id).is_none() && q.parked(id).is_none() && !human(id);
        let free = set.0.iter().filter(|r| r.ready && new(&r.id));
        free.filter_map(|r| Some((r.id.clone(), v.forest.clash(&r.id, &going)?))).collect()
    }

    /// Готовые задачи, которые очередь начала бы прямо сейчас, потяни компьютер ещё одну сессию.
    pub fn startable(&self, v: &View) -> Vec<String> {
        if self.queue.pause.is_some() || v.closed() || !self.room(v) {
            return Vec::new();
        }
        let set = v.forest.set(&self.queue.target).map(|s| self.left(&s)).unwrap_or_default();
        // Задачу без критериев и ту, у которой уже есть сессия, очередь отложит: компьютер ей ни к чему.
        let parks = |id: &str| v.idle.contains(id) || !self.queue.bare.contains(id) && unclear(v, id);
        let free = self.free(&self.apart(&set, v), v);
        free.0.into_iter().filter(|r| r.ready && !parks(&r.id)).map(|r| r.id).collect()
    }

    /// Из них те, которых он и держит.
    pub fn strained(&self, v: &View) -> Vec<String> {
        if self.crowded(v) { self.startable(v) } else { Vec::new() }
    }

    /// Свободно ли место задачи. Возвращённая после проверки берёт его, даже занятое: ждать — значит
    /// заново оплатить её остывший контекст.
    fn vacant(&self, v: &View) -> bool {
        let jobs = &self.queue.jobs;
        let going = jobs.iter().filter(|j| !(ahead(v) && self.handed_over(j))).count();
        // Сессия сданной задачи ещё открыта: память у них общая.
        going < places(v) && jobs.len() < places(v) + SPARE
    }

    /// Работа сдана: её проверяют, вливают или уже влили.
    fn handed_over(&self, job: &Job) -> bool {
        let check = self.seen.get(&job.issue).and_then(|s| s.check.as_ref());
        !job.stopped && (matches!(check, Some(Check::Running)) || self.queue.merged.contains(&job.issue))
    }

    /// Есть ли место ещё одной сессии.
    fn room(&self, v: &View) -> bool {
        let q = &self.queue;
        let opened = q.parked.iter().filter(|p| p.why.open()).count();
        self.vacant(v) && q.jobs.len() + opened < places(v) + SPARE && !self.begun(v)
    }

    /// Не потянет ли компьютер ещё одну сессию. Без памяти не начать никакой, а процессор она отняла бы у той, что
    /// работает. Не работает ни одна — ждать некого: нагрузка — от проверки или чужих программ, а самой сессии до
    /// первой сборки 90 с [медиана 122 сессий, 24.12.2026].
    fn crowded(&self, v: &View) -> bool {
        let works = |j: &Job| !j.stopped && !self.handed_over(j);
        match v.strain {
            Some(Strain::Load) => self.queue.jobs.iter().any(works),
            Some(Strain::Memory) => true,
            None => false,
        }
    }

    /// Без общей ветки все сессии правят одну папку: начатое в ней сначала заканчивают.
    fn begun(&self, v: &View) -> bool {
        v.alone && self.queue.parked.iter().any(|p| p.session.is_some())
    }

    /// Задачи набора не для человека и не вложенные в начатые: рядом идут только независимые.
    fn apart(&self, set: &Set, v: &View) -> Set {
        let q = &self.queue;
        let taken: Vec<&str> =
            q.jobs.iter().map(|j| j.issue.as_str()).chain(q.parked.iter().map(|p| p.issue.as_str())).collect();
        set.without(|id| {
            taken.iter().any(|t| v.forest.within(id, t) || v.forest.within(t, id))
                || v.forest.get(id).is_some_and(|x| x.labels.iter().any(|l| l == HUMAN_LABEL))
        })
    }

    /// Из них те, которым сейчас ничто не мешает. Чужой агент закончит, лимит сбросится: до тех пор берём
    /// другие.
    fn free(&self, apart: &Set, v: &View) -> Set {
        let clashes: Vec<String> = self.clashes(v).into_iter().map(|(id, _)| id).collect();
        // Конец хода виден в списке раньше, чем READY в журнале.
        let ending = |id: &str| {
            let pulse = v.former.get(id).and_then(|(session, _)| v.pulses.get(session));
            v.idle.contains(id) && pulse.is_some_and(|p| v.now.duration_since(p.last) < QUIET)
        };
        // Планы составляют по одному: человек всё равно читает их по очереди.
        let planning = self.queue.parked.iter().any(|p| p.why == Why::Planning);
        apart.without(|id| {
            v.later.contains(id) || ending(id) || clashes.iter().any(|c| c == id) || planning && self.unplanned(id, v)
        })
    }

    /// Какую из свободных взять. Пока человека нет, вперёд идут те, что дойдут до конца без него.
    fn choose(&self, apart: &Set, v: &View) -> Option<String> {
        let free = self.free(apart, v);
        let alone = if v.gone { free.without(|id| self.calls_person(id, v)) } else { Set::default() };
        alone.next().or_else(|| free.next()).map(str::to_owned)
    }

    /// Известно ли заранее, что задача остановится и позовёт человека.
    fn calls_person(&self, issue: &str, v: &View) -> bool {
        let q = &self.queue;
        let Some(is) = v.forest.get(issue) else { return false };
        let (always, rules) = self.terms_for(is, v);
        rate::mine(is)
            || kinds::calls(is, always, rules)
            || v.idle.contains(issue)
            || !q.bare.contains(issue) && unclear(v, issue)
    }

    /// Берёт следующую задачу, если есть место.
    fn take(&mut self, set: &Set, v: &View) -> Decision {
        if self.queue.begin.is_some_and(|at| v.now < at) {
            return self.settled();
        }
        // Время пришло: по снятому сроку видно, что очередь начала сама.
        let shut = v.closed();
        if !shut {
            self.queue.begin = None;
        }
        let q = &self.queue;
        if self.begun(v) && q.jobs.is_empty() && !q.parked.iter().any(|p| p.why.waits()) {
            return self.stop_at(Pause::NothingReady);
        }
        if !self.room(v) {
            return self.settled();
        }
        let apart = self.apart(set, v);
        let Some(next) = self.choose(&apart, v) else {
            // Слияние задач идёт секунды; оборванное назовёт `bdvr status`.
            let merging = set.0.iter().any(|r| v.forest.get(&r.id).is_some_and(Issue::held));
            let parked = q.parked.iter().any(|p| p.why.waits());
            let waits = !q.jobs.is_empty() || parked || merging || apart.next().is_some();
            return if waits {
                self.settled()
            } else if set.0.is_empty() || set.all_closed() {
                Decision::Finished
            } else {
                self.stop_at(Pause::NothingReady)
            };
        };
        // После выбора, а не до него: сделанная очередь кончается, а вставшая зовёт человека и вне часов.
        if shut {
            return Decision::Wait;
        }
        // Раньше оценки и лимитов: на неё не уходит ни одного токена.
        if !self.queue.bare.contains(&next) && unclear(v, &next) {
            return self.park(&next, None, Why::NoCriteria, v.now);
        }
        if v.forest.get(&next).is_some_and(rate::mine) && !self.queue.mine.contains(&next) {
            return self.hand_to_person(&next, v);
        }
        // Вернувший задачу человек уже разрешил ей новую сессию: сюда она не попадёт.
        if v.idle.contains(&next) {
            self.told = false;
            return self.park(&next, None, Why::HasSession, v.now);
        }
        // Дошла до потолка ещё в прежней очереди.
        if let Some(why) = self.beyond(&next, None, v) {
            self.told = false;
            return self.park(&next, None, why, v.now);
        }
        if v.hold || self.crowded(v) || self.limited(v.now) {
            return Decision::Wait;
        }
        // Раньше вопроса «начать?»: согласие с планом и есть ответ на него.
        if self.unplanned(&next, v) {
            self.park(&next, None, Why::Planning, v.now);
            return self.draft(v).unwrap_or(Decision::Wait);
        }
        // «Да» о названной задаче ждёт её саму: место, занятое после вопроса, его не отменяет.
        if v.ask && !self.yes_for.as_ref().map_or(self.told, |y| *y == next) {
            (self.told, self.yes_for) = (false, None);
            return self.stop_at(Pause::Ask { issue: next });
        }
        self.yes_for = None;
        self.queue.jobs.push(Job {
            issue: next.clone(),
            session: None,
            since: v.now,
            stopped: false,
            words: Words::default(),
        });
        self.launch(&next, v)
    }

    /// Больше брать нечего или некуда. «Дальше» от человека было обо всех местах, свободных
    /// тогда; место задачи, чья сессия заканчивает, — тоже из них.
    fn settled(&mut self) -> Decision {
        if !self.queue.jobs.iter().any(|j| self.seen.get(&j.issue).is_some_and(|s| s.closed.is_some())) {
            self.told = false;
        }
        Decision::Wait
    }

    fn launch(&mut self, issue: &str, v: &View) -> Decision {
        // Сюда приходит и задача, которую человек вернул, не видев плана: чужая сессия, нет критериев.
        if self.unplanned(issue, v) {
            self.park(issue, None, Why::Planning, v.now);
            return self.draft(v).unwrap_or(Decision::Wait);
        }
        let n = self.queue.launches.entry(issue.to_owned()).or_default();
        if *n >= v.patience.launches {
            self.told = false;
            return self.park(issue, None, Why::Launches, v.now);
        }
        *n += 1;
        self.queue.coded.insert(issue.to_owned());
        // Задачу открыли снова: прежнее слияние — не о новой работе, и сделанной она не числится.
        // Появление в `done` заново — знак остановить и новую сессию.
        self.queue.done.retain(|d| d != issue);
        self.queue.merged.remove(issue);
        self.queue.agreed.remove(issue);
        Decision::Launch { issue: issue.to_owned() }
    }

    /// Потрачено ли на задачу больше потолка и того, что разрешили сверх него.
    fn beyond(&self, issue: &str, session: Option<&str>, v: &View) -> Option<Why> {
        let mut all = v.past.get(issue).copied().unwrap_or_default();
        if let Some(p) = session.and_then(|s| v.pulses.get(s)) {
            all += Cost { micros: p.micros, tokens: p.tokens };
        }
        let of = |sums: &BTreeMap<String, u64>| sums.get(issue).copied().unwrap_or_default();
        let bug = v.forest.get(issue).is_some_and(|is| is.issue_type == "bug");
        let cap = if bug { v.cap.tokens.min(v.cap_bug_tokens) } else { v.cap.tokens };
        let by_tokens = all.tokens > cap + of(&self.queue.paid_tokens);
        let dear = all.micros > v.cap.micros + of(&self.queue.paid);
        (by_tokens || dear).then_some(Why::Cost { micros: all.micros, tokens: all.tokens, by_tokens })
    }

    /// Состояние сессии задачи: `None` — списка нет, `Some(None)` — её в нём нет.
    ///
    /// Законченный ход Claude Code бывает час показывает занятым, пока не спишет сессию за простой:
    /// журнал с концом хода и READY точнее списка. Продолженная сессия READY в журнале теряет.
    fn session_of(&self, job: &Job, v: &View) -> Option<Option<State>> {
        let all = self.live.as_ref()?.sessions.as_ref()?;
        let listed = all.iter().find(|s| Some(&s.id) == job.session.as_ref()).map(|s| s.state);
        let over = |p: &Pulse| p.ready && p.ended && v.now.duration_since(p.last) >= QUIET;
        let pulse = job.session.as_ref().and_then(|s| v.pulses.get(s));
        Some(listed.map(|s| if s == State::Working && pulse.is_some_and(over) { State::Done } else { s }))
    }

    /// Часть очереди в [`crate::driver::start_over`]: следующая работа над задачей начнётся с нуля.
    pub fn start_over(&mut self, issue: &str) {
        self.forget(issue);
        self.queue.forget(issue);
    }

    /// Задача уходит со своего места, но счёт её работы остаётся.
    fn forget(&mut self, issue: &str) {
        self.queue.jobs.retain(|j| j.issue != issue);
        self.queue.handed.remove(issue);
        self.seen.remove(issue);
    }

    fn stop_at(&mut self, why: Pause) -> Decision {
        self.queue.pause = Some(why);
        Decision::Paused
    }
}

/// Контекст сессии, которую дешевле сменить, чем продолжить. Меняют её, только когда работу
/// вернули или человек ответил: замолчавшая и оборванная посреди дела — ещё не сдала его, и что она
/// успела понять, нигде, кроме её контекста, не записано.
fn outgrown(session: &str, words: &Words, v: &View) -> Option<u64> {
    let (above, pulse) = (v.fresh_above.filter(|_| returned(words))?, v.pulses.get(session)?);
    (pulse.context > above).then_some(pulse.context)
}

/// Работу вернули с замечаниями или человек ответил: эти слова есть только у очереди.
fn returned(words: &Words) -> bool {
    matches!(words, Words::Fix(_) | Words::Answer(_) | Words::Hint | Words::Given(_) | Words::Decide { .. })
}

/// Что считать готовым, не записано.
fn unclear(v: &View, id: &str) -> bool {
    v.forest.get(id).is_some_and(rate::unspecified)
}

/// Начинать ли следующую, пока сданную проверяют. Без общей ветки проверка идёт в той же папке.
fn ahead(v: &View) -> bool {
    v.ahead && !v.alone
}

/// Сколько задач идёт сразу.
fn places(v: &View) -> usize {
    if v.alone { 1 } else { v.parallel.max(1) }
}
