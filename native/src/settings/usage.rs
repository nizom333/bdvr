//! Лимиты, расходы и список аккаунтов за разделами «Расходы» и «Аккаунты».
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use bdvr::pace::{STALE, Span, Window};
use bdvr_desk::usage::{self, Account, Usage};
use gpui::prelude::*;
use gpui::{Bounds, Context, Div, FocusHandle, PathPromptOptions, Pixels, div, px, relative};
use jiff::Timestamp;
use jiff::civil::Weekday;
use jiff::tz::TimeZone;

use super::{Settings, View, words};
use crate::theme::Theme;

#[derive(Default)]
pub(super) struct Money {
    /// `None` — ещё читаются.
    pub usage: Option<Usage>,
    /// Где черта, пока её тащат.
    pub dragging: Option<u32>,
    /// Где нарисована полоса недели: по этому мышь переводится в проценты.
    pub bar: Rc<Cell<Bounds<Pixels>>>,
    pub line: Option<FocusHandle>,
    /// Почему список аккаунтов не изменён.
    pub said: Option<String>,
}

/// Чему из снятого можно верить.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Age {
    Fresh,
    /// Прежнее: показывается, но не как свежее.
    Old,
}

pub(super) struct Read<'a> {
    pub age: Age,
    pub at: Timestamp,
    pub week: Option<&'a Window>,
    pub five: Option<&'a Window>,
}

/// Общие окна аккаунта; лимиты отдельных моделей здесь не показаны.
pub(super) fn read(account: &Account, now: Timestamp) -> Option<Read<'_>> {
    let (at, limits) = account.reading.as_ref()?;
    let old = account.failed || now.duration_since(*at) >= STALE;
    // После сброса прежняя цифра не значит ничего.
    let window = |span| limits.0.iter().find(|w| w.span == span && w.model.is_none() && w.resets > now);
    let age = if old { Age::Old } else { Age::Fresh };
    Some(Read { age, at: *at, week: window(Span::Week), five: window(Span::Session) })
}

/// Полоса лимита; с `mark` — черта, где очередь остановится. Прежние цифры серые.
pub(super) fn bar(used: Option<f32>, age: Age, mark: Option<u32>, c: &Theme) -> Div {
    let back = if age == Age::Fresh { c.blue } else { c.ink.opacity(0.3) };
    let fill = used.map(|part| div().h_full().w(relative(part.clamp(0., 1.))).rounded(px(3.)).bg(back));
    let track = div().w_full().h(px(6.)).rounded(px(3.)).bg(c.ink.opacity(0.11)).children(fill);
    let mark =
        mark.map(|at| div().absolute().left(relative(at as f32 / 100.)).top(px(-3.)).w(px(2.)).h(px(12.)).bg(c.ink));
    div().relative().child(track).children(mark)
}

/// «понедельник, 09:00»; `in_` — «в понедельник, 09:00».
pub(super) fn moment(at: Timestamp, in_: bool) -> String {
    let local = at.to_zoned_datetime(TimeZone::system());
    let day = match local.weekday() {
        Weekday::Monday => "понедельник",
        Weekday::Tuesday => "вторник",
        Weekday::Wednesday => "среда",
        Weekday::Thursday => "четверг",
        Weekday::Friday => "пятница",
        Weekday::Saturday => "суббота",
        Weekday::Sunday => "воскресенье",
    };
    let day = match (in_, local.weekday()) {
        (false, _) => day.to_owned(),
        (true, Weekday::Tuesday) => "во вторник".into(),
        (true, Weekday::Wednesday) => "в среду".into(),
        (true, Weekday::Friday) => "в пятницу".into(),
        (true, Weekday::Saturday) => "в субботу".into(),
        (true, _) => format!("в {day}"),
    };
    format!("{day}, {:02}:{:02}", local.hour(), local.minute())
}

/// «4 мин назад».
pub(super) fn ago(at: Timestamp, now: Timestamp) -> String {
    match now.duration_since(at).as_secs().max(0) {
        secs if secs < 60 => "только что".into(),
        secs if secs < 3600 => format!("{} мин назад", secs / 60),
        secs if secs < 86_400 => format!("{} ч назад", secs / 3600),
        secs => format!("{} дн назад", secs / 86_400),
    }
}

/// Папка словами: домашняя — `~`.
pub(super) fn short(dir: &Path, home: &Path) -> String {
    dir.strip_prefix(home).map_or_else(|_| dir.display().to_string(), |rest| format!("~/{}", rest.display()))
}

impl Settings {
    fn counts(&self) -> bool {
        let groups = self.sections[self.at].groups;
        groups.iter().any(|g| matches!(g.view, View::Week | View::Accounts))
    }

    /// Перечитывает, пока открыт раздел, где это видно; устаревшие лимиты снимает заново.
    pub(super) fn reread_usage(&mut self, cx: &mut Context<Self>) {
        if !self.counts() {
            return;
        }
        let place = self.place.clone();
        let read = cx.background_spawn({
            let place = place.clone();
            async move { usage::read(&place.home, &place.project) }
        });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.place == place && this.money.usage.as_ref() != Some(&read) {
                    this.money.usage = Some(read);
                    cx.notify();
                }
            });
        })
        .detach();
        let place = self.place.clone();
        // Ответа ждут секунды, поэтому отдельно: прежнее тем временем уже на экране.
        cx.background_spawn(async move { usage::refresh(&place.home, &place.project) }).detach();
    }

    /// Эти расходы и аккаунты — для снимков.
    pub fn show_usage(&mut self, usage: Usage, cx: &mut Context<Self>) {
        self.money.usage = Some(usage);
        cx.notify();
    }

    /// Спрашивает папку системным окном и дописывает её в аккаунты.
    pub(super) fn choose_account(&mut self, cx: &mut Context<Self>) {
        let options =
            PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(words::CHOOSE.into()) };
        let paths = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let chosen = paths.await.ok().and_then(Result::ok).flatten().and_then(|all| all.into_iter().next());
            if let Some(dir) = chosen {
                let _ = this.update(cx, |this, cx| this.add_account(dir, cx));
            }
        })
        .detach();
    }

    pub fn add_account(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.list_accounts(move |home, project| usage::add(home, project, &dir).map(drop), cx);
    }

    pub(super) fn remove_account(&mut self, name: String, cx: &mut Context<Self>) {
        self.list_accounts(move |home, project| usage::remove(home, project, &name), cx);
    }

    /// Правит список аккаунтов после уже начатых записей и перечитывает всё, что от него зависит.
    fn list_accounts(
        &mut self,
        change: impl FnOnce(&Path, &Path) -> Result<(), String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.money.said = None;
        let place = self.place.clone();
        let before = self.writing.take();
        self.writing = Some(cx.spawn(async move |this, cx| {
            if let Some(before) = before {
                before.await;
            }
            let at = place.clone();
            let done = cx.background_spawn(async move { change(&at.home, &at.project) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.place == place {
                    this.money.said = done.err();
                    this.turn_of_write += 1;
                    this.reread(cx);
                    this.reread_usage(cx);
                    cx.notify();
                }
            });
        }));
    }
}
