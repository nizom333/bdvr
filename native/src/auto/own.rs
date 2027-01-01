//! «Свой вид задач»: форма под таблицей — завести, изменить, убрать.
use std::path::{Component, Path};

use bdvr::kinds::{Own, Rule, Rules, Sign};
use gpui::prelude::*;
use gpui::{Context, Div, Entity, FocusHandle, Focusable, Role, Window, div, px};

use super::{Auto, words};
use crate::parts::{Button, Icon, Input, Segmented, Typed, named};
use crate::theme::{Theme, radius};

pub(super) struct Form {
    /// Что правят; `None` — заводят новый.
    was: Option<Own>,
    name: Entity<Input>,
    value: Entity<Input>,
    by_path: bool,
    no: Option<&'static str>,
    /// Что открыло форму: туда клавиатура и возвращается.
    back: Option<FocusHandle>,
}

/// Вид из набранного или почему его не завести.
fn made(
    name: &str,
    value: &str,
    by_path: bool,
    rule: Rule,
    taken: &[Own],
    was: Option<&Own>,
) -> Result<Own, &'static str> {
    let (name, value) = (name.trim(), value.trim());
    if name.is_empty() {
        return Err(words::NO_NAME);
    }
    // Имя вида из настроек спуталось бы с ним в словах об остановках.
    let builtin = bdvr::kinds::Kind::ALL.iter().any(|k| words::kind(*k).0 == name || k.key() == name);
    let another = taken.iter().any(|o| o.name == name && was.is_none_or(|was| was.name != o.name));
    if builtin || another {
        return Err(words::TAKEN);
    }
    let sign = if by_path {
        let value = value.trim_start_matches("./");
        let inside = Path::new(value).components().all(|part| matches!(part, Component::Normal(_)));
        if value.is_empty() || !inside {
            return Err(words::BAD_PATH);
        }
        // Сравнивается строкой: лишние «/» и «.» не совпали бы ни с одним файлом.
        let parts = Path::new(value).components().filter_map(|part| part.as_os_str().to_str());
        Sign::Path(parts.collect::<Vec<_>>().join("/"))
    } else {
        if value.is_empty() {
            return Err(words::NO_LABEL);
        }
        Sign::Label(value.to_owned())
    };
    Ok(Own { name: name.to_owned(), sign, rule })
}

impl Auto {
    pub(super) fn open_form(&mut self, was: Option<Own>, window: &mut Window, cx: &mut Context<Self>) {
        let (by_path, value) = match was.as_ref().map(|o| &o.sign) {
            Some(Sign::Path(path)) => (true, path.clone()),
            Some(Sign::Label(label)) => (false, label.clone()),
            None => (false, String::new()),
        };
        let back = window.focused(cx);
        let mut field = |name: &'static str, text: String| {
            let input = cx.new(|cx| {
                let mut input = Input::new(&self.shared, name, cx).placeholder(name);
                input.set_text(text, cx);
                input
            });
            cx.subscribe_in(&input, window, |this: &mut Self, _, typed: &Typed, window, cx| {
                if *typed == Typed::Submit {
                    this.submit(window, cx);
                }
            })
            .detach();
            input
        };
        let name = field(words::NAME, was.as_ref().map_or_else(String::new, |o| o.name.clone()));
        let value = field(words::SIGN, value);
        name.focus_handle(cx).focus(window, cx);
        self.form = Some(Form { was, name, value, by_path, no: None, back });
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(back) = self.form.take().and_then(|form| form.back) {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(form), Some(seen)) = (&mut self.form, &self.seen) else { return };
        let was = form.was.clone();
        let name = form.name.read(cx).text().to_owned();
        let value = form.value.read(cx).text().to_owned();
        // Новый вид сразу с остановкой перед слиянием: без единой он ничего бы не менял.
        let rule = was.as_ref().map_or(Rule { merge: true, ..Rule::default() }, |o| o.rule);
        match made(&name, &value, form.by_path, rule, &seen.rules.own, was.as_ref()) {
            Err(no) => {
                form.no = Some(no);
                cx.notify();
            }
            Ok(own) => {
                self.close(window, cx);
                let title = words::undo_own(&own.name);
                let set = move |chosen: &mut Rules| {
                    let old = was.as_ref().map_or(own.name.as_str(), |o| o.name.as_str());
                    match chosen.own.iter().position(|o| o.name == old) {
                        Some(at) => chosen.own[at] = own,
                        None => chosen.own.push(own),
                    }
                };
                self.change(title, set, cx);
            }
        }
    }

    fn remove(&mut self, name: String, cx: &mut Context<Self>) {
        self.form = None;
        self.change(words::undo_own(&name), |chosen| chosen.own.retain(|o| o.name != name), cx);
    }

    pub(super) fn form_view(&self, c: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let (form, seen) = (self.form.as_ref()?, self.seen.as_ref()?);
        // Вид из файла проекта с экрана не поменять: остаются только остановки поверх него.
        let theirs = form.was.as_ref().is_some_and(|was| seen.project.own.iter().any(|o| o.name == was.name));
        let to = cx.entity();
        let by = Segmented::new("auto-own-by", &self.shared, usize::from(form.by_path))
            .choice(words::BY_LABEL, None)
            .choice(words::BY_PATH, None)
            .on_pick(move |i, _, cx| {
                to.update(cx, |this, cx| {
                    let Some(form) = &mut this.form else { return };
                    form.by_path = i == 1;
                    cx.notify();
                })
            });
        let save = if form.was.is_some() { words::SAVE } else { words::CREATE };
        let save = Button::new("auto-own-save", &self.shared, save).primary().disabled(theirs);
        let save = save.on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        let cancel = Button::new("auto-own-cancel", &self.shared, words::CANCEL);
        let cancel = cancel.on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let remove = form.was.as_ref().filter(|_| !theirs).map(|was| {
            let name = was.name.clone();
            let remove = Button::new("auto-own-remove", &self.shared, words::REMOVE).icon(Icon::Trash);
            remove.on_click(cx.listener(move |this, _, _, cx| this.remove(name.clone(), cx)))
        });
        let field = |input: &Entity<Input>| div().flex_1().min_w(px(180.)).child(input.clone());
        let row = div().flex().flex_wrap().items_center().gap(px(8.));
        let row = row.child(field(&form.name)).child(by).child(field(&form.value));
        let row = row.child(save).child(cancel).children(remove);
        let why = theirs.then_some(words::THEIRS).or(form.no);
        let why = why.map(|why| {
            let said = named(div().id("auto-own-said"), Role::Alert, why).text_color(c.youtx).child(why);
            said.pt(px(6.))
        });
        let tile = div().flex().flex_col().mt(px(10.)).p(px(12.)).rounded(px(radius::BLOCK)).bg(c.tile);
        Some(tile.child(row).children(why))
    }
}
