//! Черновик: что набрано и приложено, и что с этим просят у программы. О рисовании не знает.
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Weak;

use bdvr::compose::{self, Proposal};
use bdvr::rate::Level;
use bdvr_desk::act::Way;
use bdvr_desk::create::{Check, Form, Keep};
use gpui::prelude::*;
use gpui::{Context, Entity, Task};

use super::write::Unanswered;
use super::{Create, words};
use crate::parts::{Input, Shared, Typed};
use crate::state::Writing;
use crate::theme::size;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    Task,
    Bug,
    Big,
}

/// Задача большой работы: то, что в ней ещё правят.
pub struct Part {
    pub title: Entity<Input>,
    pub what: Entity<Input>,
    pub criteria: Vec<Entity<Input>>,
    pub complexity: Level,
    pub risky: bool,
    /// Номера частей, после которых берётся эта.
    pub after: Vec<usize>,
}

pub struct Draft {
    pub kind: Kind,
    pub title: Entity<Input>,
    pub details: Entity<Input>,
    /// Строка своего критерия.
    pub own: Entity<Input>,
    pub criteria: Vec<Entity<Input>>,
    pub files: Vec<String>,
    pub complexity: Option<Level>,
    pub risky: bool,
    pub way: Way,
    pub epic: Option<String>,
    pub shot: Option<PathBuf>,
    /// Приложенный перетаскиванием журнал.
    pub dropped: Option<PathBuf>,
    pub with_log: bool,
    pub parts: Vec<Part>,
    pub form: Form,
    /// Что модель предложила и ещё не взято.
    pub proposal: Option<Proposal>,
    pub(super) check: Check,
    /// О каком названии `check`.
    pub(super) checked: String,
    /// Похожая, рядом с которой всё равно велено записать: название и она.
    pub(super) agreed: Option<(String, String)>,
    pub trouble: Option<String>,
    /// Номер вопроса модели, чей ответ ещё ждут: ответ на прежний черновик не берётся.
    pub(super) asking: Option<u64>,
    pub(super) asks: u64,
    pub(super) writing: Writing,
    pub(super) unanswered: Vec<Weak<RefCell<Unanswered>>>,
    /// Записанное, что осталось в форме из-за правки: проект и название.
    pub(super) written: Option<(PathBuf, String)>,
    pub(super) checking: Option<Task<()>>,
}

/// Поле черновика: любая правка перерисовывает форму, а `recheck` ещё и спрашивает заново.
pub(super) fn field(
    shared: &Shared,
    name: &'static str,
    cx: &mut Context<Create>,
    build: impl FnOnce(Input) -> Input,
) -> Entity<Input> {
    let field = cx.new(|cx| build(Input::new(shared, name, cx)));
    cx.subscribe(&field, |create: &mut Create, field, event: &Typed, cx| {
        if field == create.draft.title {
            create.recheck(cx);
        }
        if field == create.draft.own && *event == Typed::Submit {
            create.add_own(cx);
        }
        cx.notify();
    })
    .detach();
    field
}

impl Draft {
    pub(super) fn new(shared: &Shared, cx: &mut Context<Create>) -> Self {
        Self {
            kind: Kind::Task,
            title: field(shared, words::NAME, cx, |i| {
                i.bare().sized(size::NAME, size::HERO_LINE).placeholder(words::NAME)
            }),
            details: field(shared, words::DETAILS, cx, |i| i.lines(4, 12).placeholder(words::DETAILS)),
            own: field(shared, words::OWN, cx, |i| i.bare().placeholder(words::OWN)),
            criteria: Vec::new(),
            files: Vec::new(),
            complexity: None,
            risky: false,
            way: Way::Rule,
            epic: None,
            shot: None,
            dropped: None,
            with_log: true,
            parts: Vec::new(),
            form: Form { log: None, epics: Vec::new() },
            proposal: None,
            check: Check { alike: None, soon: None },
            checked: String::new(),
            agreed: None,
            trouble: None,
            asking: None,
            asks: 0,
            writing: Writing::default(),
            unanswered: Vec::new(),
            written: None,
            checking: None,
        }
    }

    pub fn named(&self, cx: &gpui::App) -> String {
        self.title.read(cx).text().trim().to_owned()
    }

    /// Свои критерии вместе с тем, что ещё стоит в строке без `Enter`.
    pub fn criteria(&self, cx: &gpui::App) -> Vec<String> {
        let all = self.criteria.iter().chain([&self.own]);
        all.map(|c| c.read(cx).text().trim().to_owned()).filter(|c| !c.is_empty()).collect()
    }

    /// Черновик, каким его получает программа.
    pub fn composed(&self, cx: &gpui::App) -> compose::Draft {
        let (bug, big) = (self.kind == Kind::Bug, self.kind == Kind::Big);
        let log = self.form.log.as_ref().filter(|_| bug && self.with_log).map(|l| l.path.clone());
        compose::Draft {
            bug,
            title: self.named(cx),
            details: if bug { String::new() } else { self.details.read(cx).text().to_owned() },
            criteria: if bug || big { Vec::new() } else { self.criteria(cx) },
            files: self.files.clone(),
            complexity: self.complexity,
            risky: self.risky,
            stop: self.way == Way::Stop,
            mode: match self.way {
                Way::Rule => compose::Mode::Rule,
                Way::Step => compose::Mode::Steps,
                Way::Mine => compose::Mode::Mine,
                Way::Auto | Way::Stop => compose::Mode::Auto,
            },
            urgent: false,
            epic: self.epic.clone().filter(|_| !big),
            shot: self.shot.clone(),
            log: self.dropped.clone().or(log),
        }
    }

    pub(super) fn parts(&self, cx: &gpui::App) -> Vec<compose::Part> {
        if self.kind != Kind::Big {
            return Vec::new();
        }
        let text = |field: &Entity<Input>| field.read(cx).text().trim().to_owned();
        let part = |p: &Part| compose::Part {
            title: text(&p.title),
            what: text(&p.what),
            criteria: p.criteria.iter().map(text).filter(|c| !c.is_empty()).collect(),
            complexity: p.complexity,
            risky: p.risky,
            after: p.after.clone(),
        };
        self.parts.iter().map(part).collect()
    }

    /// Похожая задача, пока не сказано, что это другое.
    pub fn alike(&self, cx: &gpui::App) -> Option<&compose::Alike> {
        let title = self.named(cx);
        let alike = self.check.alike.as_ref().filter(|_| self.checked == title)?;
        (self.agreed.as_ref() != Some(&(title, alike.id.clone()))).then_some(alike)
    }

    /// Начнётся и будет готова; у большой работы прогноза нет.
    pub fn soon(&self) -> Option<(bdvr::forecast::Moment, bdvr::forecast::Moment)> {
        self.check.soon.filter(|_| self.kind != Kind::Big)
    }

    /// Чего не хватает до записи в очередь.
    pub fn missing(&self, cx: &gpui::App) -> Option<&'static str> {
        match self.kind {
            Kind::Big => self.parts.is_empty().then_some(words::NO_PARTS),
            Kind::Task => self.criteria(cx).is_empty().then_some(words::NO_CRITERIA),
            Kind::Bug => None,
        }
    }

    /// Можно ли нажать кнопку записи.
    pub fn can(&self, keep: &Keep, project: Option<&PathBuf>, cx: &gpui::App) -> bool {
        let named = !self.named(cx).is_empty() && self.alike(cx).is_none() && !self.writing.waits(project);
        let whole = match keep {
            Keep::Later => self.kind != Kind::Big || !self.parts.is_empty(),
            _ => self.missing(cx).is_none(),
        };
        named && whole
    }

    pub fn asking(&self) -> bool {
        self.asking.is_some()
    }
}
