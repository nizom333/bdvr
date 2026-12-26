//! Списки в файлах проекта: что принести в копию задачи, какие переменные отдать сессии и что под присмотром.
use bdvr_desk::settings::{self as files, List};
use gpui::prelude::*;
use gpui::{Context, Div, Entity, FontWeight, Role, Subscription, div, px};

use super::{Settings, words};
use crate::parts::{Button, Icon, Input, Typed, named};
use crate::theme::{Theme, radius, size};

struct About {
    list: List,
    title: &'static str,
    file: &'static str,
    hint: &'static str,
    empty: &'static str,
}

const LISTS: [About; 3] = [
    About {
        list: List::Worktree,
        title: "Файлы не из git",
        file: ".worktreeinclude",
        hint: "Приносятся в копию каждой задачи. vendor и node_modules клонируются сами.",
        empty: ".env.testing",
    },
    About {
        list: List::Env,
        title: "Переменные для сессии",
        file: ".bdvr/env",
        hint: "Из вашего окружения сессия получает только список. Нужное проекту допишите сюда, значения здесь не \
               хранятся. Очередь возьмёт список после коммита.",
        empty: "ИМЯ_ПЕРЕМЕННОЙ",
    },
    About {
        list: List::Guard,
        title: "Файлы под присмотром",
        file: ".bdvr/guard",
        hint: "Правку этих файлов вливаете только вы. Настройки тестов, хуки и CI под присмотром и так. Действует после коммита в общую ветку.",
        empty: "Путь от папки проекта",
    },
];

pub(super) struct Adding {
    pub input: Entity<Input>,
    _typed: Subscription,
}

impl Settings {
    fn adding(&mut self, about: &'static About, cx: &mut Context<Self>) -> Entity<Input> {
        let at = about.list as usize;
        if let Some(adding) = &self.adding[at] {
            return adding.input.clone();
        }
        let name = words::add_to(about.title);
        let input = cx.new(|cx| Input::new(&self.shared, name, cx).placeholder(about.empty).bare());
        let typed = cx.subscribe(&input, move |this: &mut Self, _, event: &Typed, cx| {
            if *event == Typed::Submit {
                this.add(about.list, cx);
            }
        });
        self.adding[at] = Some(Adding { input: input.clone(), _typed: typed });
        input
    }

    fn add(&mut self, list: List, cx: &mut Context<Self>) {
        let Some(adding) = &self.adding[list as usize] else { return };
        let text = adding.input.read(cx).text().trim().to_owned();
        if !text.is_empty() {
            self.change_list(list, text, true, cx);
        }
    }

    fn change_list(&mut self, list: List, entry: String, add: bool, cx: &mut Context<Self>) {
        self.list_said = None;
        self.turn_of_write += 1;
        let place = self.place.clone();
        let done = cx.background_spawn({
            let place = place.clone();
            async move { files::list(&place.home, &place.project, list, &entry, add) }
        });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                this.turn_of_write += 1;
                if this.place != place {
                    return;
                }
                match done {
                    Ok(files) => {
                        if let Some(adding) = this.adding[list as usize].as_ref().filter(|_| add) {
                            adding.input.update(cx, |input, cx| input.set_text("", cx));
                        }
                        this.took(files, cx);
                    }
                    Err(why) => this.list_said = Some((list, why)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn lists(&mut self, shown: &[List], c: &Theme, cx: &mut Context<Self>) -> Div {
        let mut block = div().flex().flex_col().flex_none().px(px(10.)).pb(px(10.));
        for about in LISTS.iter().filter(|about| shown.contains(&about.list)) {
            let input = self.adding(about, cx);
            let all = self.files.as_ref().map(|f| match about.list {
                List::Worktree => f.included.clone(),
                List::Env => f.env.clone(),
                List::Guard => f.guard.clone(),
            });
            let chips: Vec<_> = all
                .unwrap_or_default()
                .into_iter()
                .enumerate()
                .map(|(i, word)| {
                    let dropped = word.clone();
                    let drop = cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                        this.change_list(about.list, dropped.clone(), false, cx);
                    });
                    self.chip((about.file, i as u32), &word, c, drop).font_family("Menlo")
                })
                .collect();
            let plus = Button::new((about.file, 100u32), &self.shared, "")
                .icon(Icon::Plus)
                .name(format!("{}: дописать", about.title))
                .small()
                .on_click(cx.listener(move |this, _, _, cx| this.add(about.list, cx)));
            let field = div()
                .flex()
                .items_center()
                .w(px(190.))
                .pl(px(10.))
                .pr(px(3.))
                .py(px(3.))
                .rounded(px(radius::BUTTON))
                .bg(c.tile2)
                .child(div().flex_1().min_w_0().child(input))
                .child(plus);
            let file = div().font_family("Menlo").text_size(px(size::SMALL)).text_color(c.dim).child(about.file);
            let title = named(div().id(about.title), Role::Heading, about.title)
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(about.title))
                .child(file);
            let why = self.list_said.as_ref().filter(|(list, _)| *list == about.list).map(|(_, why)| {
                let shown = div().pt(px(5.)).text_size(px(12.)).text_color(c.youtx).child(why.clone());
                named(div().id((about.file, 101u32)), Role::Alert, why.clone()).child(shown)
            });
            block = block
                .child(div().pt(px(12.)).child(title))
                .child(
                    div()
                        .pt(px(3.))
                        .text_size(px(12.))
                        .text_color(c.dim)
                        // Под присмотром пояснение в образце переносится раньше края.
                        .when(about.list == List::Guard, |d| d.max_w(px(540.)))
                        .child(about.hint),
                )
                .child(div().flex().flex_wrap().items_center().gap(px(5.)).pt(px(9.)).children(chips).child(field))
                .children(why);
        }
        block
    }
}
