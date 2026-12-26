//! Что стоит в меню значка и в Dock и что делает каждая строка. Ни AppKit, ни окон здесь нет.
mod call;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use bdvr_desk::act::{Act, Refusal};
use bdvr_desk::briefs::{Brief, Wait, What};
use bdvr_desk::projects::Project;

pub use call::Call;

use super::words;
use crate::inspector::{ask::choices, key_of, land::land_key};

/// Больше ждущих в меню не помещается: остальных показывает окно.
const SHOWN: usize = 3;
/// Длиннее этого название строки меню уходит за край; всё целиком — в подсказке.
const WIDE: usize = 64;

/// Что делает строка меню.
#[derive(Clone, PartialEq, Debug)]
pub enum Deed {
    /// Готовый ответ номер `at` на вопрос `key`.
    Answer {
        project: PathBuf,
        key: String,
        at: usize,
    },
    /// Открыть окно на проекте, а в нём — на задаче.
    Show {
        project: PathBuf,
        issue: Option<String>,
    },
    Pause {
        project: PathBuf,
        on: bool,
    },
    /// Строка быстрой задачи.
    Quick,
    /// Открыть окно таким, каким его закрыли.
    Open,
    Quit,
}

/// Квадрат перед проектом, как в окне: оранжевый — нужны вы, синий — работает агент.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dot {
    You,
    Agent,
    Idle,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Line {
    Gap,
    Item(Item),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Item {
    pub name: String,
    /// Справа в той же строке.
    pub tail: Option<String>,
    /// Целиком, когда в строку не поместилось.
    pub hint: Option<String>,
    pub dot: Option<Dot>,
    /// Ответ стоит под своим вопросом.
    pub inner: bool,
    pub on: bool,
    /// `None` — строка серая.
    pub deed: Option<Deed>,
}

/// Что известно значку.
#[derive(Default)]
pub struct Tray {
    briefs: Vec<Brief>,
    /// Проект, что показан в окне или был в нём последним.
    shown: Option<PathBuf>,
    /// Вопросы, на которые отсюда уже ответили: очередь прочтёт ответ не сразу.
    told: HashSet<(PathBuf, String)>,
    trouble: Option<String>,
}

fn key(wait: &Wait) -> String {
    match &wait.what {
        What::Task(ask) => key_of(&wait.issue, ask),
        What::Land(land) => land_key(land),
    }
}

/// Одной строкой и не шире меню; второе — целиком, если не поместилось.
fn fit(text: &str) -> (String, Option<String>) {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= WIDE {
        return (line, None);
    }
    let short: String = line.chars().take(WIDE - 1).collect();
    (format!("{}…", short.trim_end()), Some(line))
}

impl Tray {
    /// Дальше об ответе говорит доска: увиденное на ней и пропавшее отсюда забывается.
    pub fn know(&mut self, briefs: Vec<Brief>) {
        let waits = |project: &Path, asked: &str| {
            let of = briefs.iter().filter(|b| b.path == project).flat_map(|b| &b.waits);
            of.into_iter().any(|w| !w.sent && key(w) == asked)
        };
        self.told.retain(|(project, asked)| waits(project, asked));
        self.briefs = briefs;
    }

    pub fn shown(&self) -> Option<&Path> {
        self.shown.as_deref()
    }

    pub fn showing(&mut self, project: PathBuf) {
        self.shown = Some(project);
    }

    /// Что сказать отдельной строкой: отказ в последнем, о чём просили.
    pub fn complain(&mut self, why: Option<String>) {
        self.trouble = why;
    }

    fn waits(&self) -> impl Iterator<Item = (&Brief, &Wait)> {
        let all = self.briefs.iter().flat_map(|b| b.waits.iter().map(move |w| (b, w)));
        all.filter(|(b, w)| !w.sent && !self.told.contains(&(b.path.clone(), key(w))))
    }

    /// Сколько ждут человека во всех проектах; отвеченные не ждут.
    pub fn waiting(&self) -> usize {
        self.waits().count()
    }

    /// Имена проектов; одинаковые папки различаются.
    fn names(&self) -> Vec<String> {
        let as_project = |b: &Brief| Project { path: b.path.clone(), running: b.running, chosen: false };
        crate::side::names(&self.briefs.iter().map(as_project).collect::<Vec<_>>())
    }

    fn name(&self, project: &Path) -> String {
        let at = self.briefs.iter().position(|b| b.path == project);
        at.and_then(|at| self.names().into_iter().nth(at)).unwrap_or_default()
    }

    /// Меню значка сверху вниз.
    pub fn menu(&self) -> Vec<Line> {
        let mut all = Vec::new();
        if let Some(why) = &self.trouble {
            let (name, hint) = fit(&words::refused(why));
            all.extend([Line::Item(Item { name, hint, ..Item::default() }), Line::Gap]);
        }
        let waits: Vec<_> = self.waits().collect();
        // Проект называют, только когда спутать есть с чем.
        let several = self.briefs.len() > 1;
        for (brief, wait) in waits.iter().take(SHOWN) {
            all.extend(self.asked(brief, wait, several).into_iter().map(Line::Item));
            all.push(Line::Gap);
        }
        if let Some((brief, wait)) = waits.get(SHOWN) {
            let deed = Deed::Show { project: brief.path.clone(), issue: Some(wait.issue.clone()) };
            let name = words::more(waits.len() - SHOWN);
            all.extend([Line::Item(Item { name, deed: Some(deed), ..Item::default() }), Line::Gap]);
        }
        let projects = self.projects(false);
        if !projects.is_empty() {
            all.extend(projects.into_iter().map(Line::Item));
            all.push(Line::Gap);
        }
        all.push(Line::Item(self.pause()));
        all.push(Line::Gap);
        let plain = |name: &str, deed| Line::Item(Item { name: name.into(), deed: Some(deed), ..Item::default() });
        all.extend([plain(words::OPEN, Deed::Open), plain(words::QUIT, Deed::Quit)]);
        all
    }

    /// Меню значка в Dock: «Завершить» и окна система добавляет сама.
    pub fn dock(&self) -> Vec<Line> {
        let mut all: Vec<Line> = self.projects(true).into_iter().map(Line::Item).collect();
        if !all.is_empty() {
            all.push(Line::Gap);
        }
        all.push(Line::Item(Item { name: words::QUICK.into(), deed: Some(Deed::Quick), ..Item::default() }));
        all.push(Line::Item(self.pause()));
        all
    }

    /// Чья задача, под ней вопрос и готовые ответы. Для остального — план, слияние, свои слова — открывают окно.
    fn asked(&self, brief: &Brief, wait: &Wait, named: bool) -> Vec<Item> {
        let (head, title, answers) = match &wait.what {
            What::Task(ask) => {
                let answers = if ask.answers { choices(ask) } else { Vec::new() };
                (words::asks(&wait.title, ask.kind), ask.title.as_str(), answers)
            }
            What::Land(land) => (words::lands(&land.title), "", Vec::new()),
        };
        let head = if named { words::of(&self.name(&brief.path), &head) } else { head };
        let show = Deed::Show { project: brief.path.clone(), issue: Some(wait.issue.clone()) };
        // Ожидание без вопроса уже сказано словами.
        let heads = [head.as_str(), title].into_iter().filter(|t| !t.is_empty()).map(|text| {
            let (name, hint) = fit(text);
            Item { name, hint, deed: Some(show.clone()), ..Item::default() }
        });
        let answers = answers.into_iter().enumerate().map(|(at, choice)| {
            let (name, whole) = fit(&choice.name);
            let hint = Some(choice.about).filter(|about| !about.is_empty()).or(whole);
            let deed = Deed::Answer { project: brief.path.clone(), key: key(wait), at };
            Item { name, hint, inner: true, deed: Some(deed), ..Item::default() }
        });
        heads.chain(answers).collect()
    }

    /// `ticked` — отметить показанный в окне.
    fn projects(&self, ticked: bool) -> Vec<Item> {
        let rows = self.briefs.iter().zip(self.names()).map(|(brief, name)| {
            let waits = self.waits().any(|(b, _)| b.path == brief.path);
            let (dot, state) = match () {
                () if waits => (Dot::You, Some(words::WAITS)),
                () if brief.progress.is_none() => (Dot::Idle, None),
                () if !brief.running => (Dot::Idle, Some(words::STANDS)),
                () if brief.paused => (Dot::Idle, Some(words::PAUSED)),
                () => (Dot::Agent, None),
            };
            let tail = brief.progress.map_or_else(|| words::NO_QUEUE.to_owned(), |p| words::progress(p, state));
            Item {
                name,
                tail: Some(tail),
                dot: Some(dot),
                on: ticked && self.shown.as_ref() == Some(&brief.path),
                deed: Some(Deed::Show { project: brief.path.clone(), issue: None }),
                ..Item::default()
            }
        });
        rows.collect()
    }

    /// Пауза показанного проекта, а если его очередь не идёт — первого, чья идёт.
    fn pause(&self) -> Item {
        // Готовое, что ждёт «Влить», продолжает только согласие влить, как и в окне.
        let lands = |b: &Brief| b.waits.iter().any(|w| matches!(w.what, What::Land(_)));
        let led: Vec<_> = self.briefs.iter().filter(|b| b.running && !lands(b)).collect();
        let shown = led.iter().find(|b| Some(&b.path) == self.shown.as_ref());
        let Some(brief) = shown.or(led.first()) else {
            return Item { name: words::PAUSE.into(), ..Item::default() };
        };
        let what = if brief.paused { words::RESUME } else { words::PAUSE };
        let sure = led.len() == 1 && self.shown.as_ref().is_none_or(|shown| *shown == brief.path);
        let name = if sure { what.to_owned() } else { words::of(what, &self.name(&brief.path)) };
        let deed = Deed::Pause { project: brief.path.clone(), on: !brief.paused };
        Item { name, deed: Some(deed), ..Item::default() }
    }

    /// Поручение ответа `at` на вопрос `key`; второй раз на тот же вопрос — `None`.
    /// Меню могло стоять открытым дольше, чем вопрос: на сменившийся ответа нет.
    pub fn answer(&mut self, project: &Path, asked: &str, at: usize) -> Option<Act> {
        if self.told.contains(&(project.to_owned(), asked.to_owned())) {
            return None;
        }
        let found = self.waits().find(|(b, w)| b.path == project && key(w) == asked);
        let Some((_, wait)) = found else {
            self.trouble = Some(words::CHANGED.to_owned());
            return None;
        };
        let What::Task(ask) = &wait.what else { return None };
        let act = choices(ask).into_iter().nth(at).filter(|_| ask.answers)?.pick.act(wait.issue.clone());
        self.told.insert((project.to_owned(), asked.to_owned()));
        self.trouble = None;
        Some(act)
    }

    /// Очередь ответа не взяла: вопрос снова ждёт, если на него не ответили из другого места.
    pub fn refused(&mut self, project: &Path, asked: &str, why: &Refusal) {
        if !matches!(why, Refusal::AlreadyTold { .. }) {
            self.told.remove(&(project.to_owned(), asked.to_owned()));
        }
        self.trouble = Some(crate::words::refusal(why));
    }
}
