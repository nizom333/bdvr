//! Раздел «Файл»: файл настроек с правкой на месте, сброс, перенос из bdv и все ключи.
use std::path::Path;

use bdvr::{config, prefs};
use bdvr_desk::settings::Files;
use gpui::prelude::*;
use gpui::{Context, Div, Entity, Focusable, Role, Window, div, px};

use super::{Group, Section, Settings, Side, View, words};
use crate::commands::undo::{self, Do, Step};
use crate::parts::{Button, Icon, Input, Typed, named, reach};
use crate::theme::Theme;

pub const SECTION: Section = Section {
    name: "Файл",
    about: "Всё, что вы меняете здесь, лежит в обычном JSON. Его можно править прямо тут.",
    glyph: Icon::Braces,
    side: Side::Around,
    groups: &[Group { title: "", view: View::File, rows: &[] }],
};

/// Набранное в поле вместо файла.
pub(super) struct Editing {
    pub(super) input: Entity<Input>,
    /// Что было в файле, когда правку начали.
    was: Option<String>,
    shared: bool,
}

/// О чём спросить до записи.
enum Ask {
    /// Что пропадёт и каким станет файл.
    Reset { lost: String, was: String, now: String, shared: bool },
    /// Какие проверки станут слабее.
    Weaken(String),
}

#[derive(Default)]
pub(super) struct Open {
    pub(super) editing: Option<Editing>,
    ask: Option<Ask>,
    said: Option<String>,
    /// Название последней записи целиком: пока она верхняя в отмене, рядом есть «Отменить».
    done: Option<&'static str>,
}

/// Чем кончилась запись файла.
#[derive(Default)]
struct Written {
    /// Что было и что стало; `None` — не писали.
    change: Option<(String, String)>,
    weak: Vec<&'static str>,
    said: Option<String>,
}

/// Файла ещё нет: отмена первой записи оставляет пустой.
pub(super) const EMPTY: &str = "{}\n";

impl Settings {
    /// Отказ отмены целого файла говорится здесь же.
    pub(super) fn file_refused(&mut self, why: String) {
        self.file.said = Some(why);
    }

    fn text_here(&self) -> Option<&String> {
        self.files.as_ref()?.texts[usize::from(self.project)].as_ref()
    }

    pub(super) fn edit_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was = self.text_here().cloned();
        let text = was.clone().unwrap_or_else(|| "{\n}\n".into());
        let shared = self.shared.clone();
        let input = cx.new(|cx| Input::new(&shared, words::FILE_TEXT, cx).bare().sized(12., 18.).lines(6, 24));
        input.update(cx, |input, cx| input.set_text(&text, cx));
        cx.subscribe(&input, |this: &mut Self, _, event: &Typed, cx| match event {
            Typed::Submit => this.save_file(false, cx),
            Typed::Changed => {
                (this.file.ask, this.file.said) = (None, None);
                cx.notify();
            }
        })
        .detach();
        window.focus(&input.focus_handle(cx), cx);
        self.file = Open { editing: Some(Editing { input, was, shared: self.project }), ..Open::default() };
        cx.notify();
    }

    pub(super) fn save_file(&mut self, sure: bool, cx: &mut Context<Self>) {
        let Some(editing) = &self.file.editing else { return };
        let (was, shared) = (editing.was.clone(), editing.shared);
        let now = editing.input.read(cx).text().to_owned();
        self.write_file(words::FILE_EDITED, shared, cx, move |home, project| {
            let weak =
                prefs::rewrite(home, project, shared, was.as_deref(), &now, sure).map_err(|why| format!("{why:#}"))?;
            let change = weak.is_empty().then(|| (was.unwrap_or_else(|| EMPTY.into()), now));
            Ok(Written { change, weak, said: None })
        });
    }

    /// Сперва называет, что пропадёт: пишет только согласие.
    fn ask_reset(&mut self, cx: &mut Context<Self>) {
        self.file.said = None;
        let shared = self.project;
        match self.text_here().map(|was| (was.clone(), prefs::reset(was))) {
            Some((_, Err(why))) => self.file.said = Some(format!("{why:#}")),
            Some((was, Ok((now, lost)))) if !lost.is_empty() => {
                let lost = lost.iter().map(|(key, value)| format!("{key} = {}", bdvr::words::shown(value)));
                let lost = lost.collect::<Vec<_>>().join(", ");
                self.file.ask = Some(Ask::Reset { lost, was, now, shared });
            }
            _ => self.file.said = Some(words::NOTHING_TO_RESET.into()),
        }
        cx.notify();
    }

    fn reset_file(&mut self, cx: &mut Context<Self>) {
        let Some(Ask::Reset { was, now, shared, .. }) = self.file.ask.take() else { return };
        self.write_file(words::FILE_RESET, shared, cx, move |home, project| {
            // Что пропадёт, человек прочёл и согласился.
            #[expect(clippy::disallowed_methods)]
            let put = prefs::put(home, project, shared, Some(&was), &now);
            put.map_err(|why| format!("{why:#}"))?;
            Ok(Written { change: Some((was, now)), ..Written::default() })
        });
    }

    fn import_bdv(&mut self, cx: &mut Context<Self>) {
        self.write_file(words::FILE_IMPORTED, false, cx, move |home, _| {
            let path = config::person(home);
            let read = || std::fs::read_to_string(&path).unwrap_or_else(|_| EMPTY.into());
            let was = read();
            let lines = prefs::import_bdv(home).map_err(|why| format!("{why:#}"))?;
            let now = read();
            let change = (was != now).then_some((was, now));
            let said = lines.map_or_else(|| bdvr::words::no_bdv(&config::bdv(home)), |lines| lines.join("\n"));
            Ok(Written { change, weak: Vec::new(), said: Some(said) })
        });
    }

    /// Пишет в фоне и запоминает для отмены весь файл: по ключам его не вернуть.
    fn write_file(
        &mut self,
        title: &'static str,
        shared: bool,
        cx: &mut Context<Self>,
        job: impl FnOnce(&Path, &Path) -> Result<Written, String> + Send + 'static,
    ) {
        (self.file.ask, self.file.said, self.said) = (None, None, None);
        let place = self.place.clone();
        self.turn_of_write += 1;
        cx.spawn(async move |this, cx| {
            let at = place.clone();
            let (made, layers) = cx
                .background_spawn(async move {
                    let made = job(&at.home, &at.project);
                    (made, config::layers(&at.home, &at.project).0)
                })
                .await;
            if let Ok(Written { change: Some((was, now)), .. }) = &made {
                let put = |from: &String, to: &String| vec![Do::File { shared, from: from.clone(), to: to.clone() }];
                let step = Step { title: title.into(), back: put(now, was), again: put(was, now) };
                // И когда окно уже закрыли: записанное действует и отменяется.
                cx.update(|cx| {
                    crate::parts::wear(&layers, cx);
                    undo::done(&place.project, step, cx);
                });
            }
            let _ = this.update(cx, |this, cx| {
                if this.place != place {
                    return;
                }
                match made {
                    Err(why) => this.file.said = Some(why),
                    Ok(made) if !made.weak.is_empty() => this.file.ask = Some(Ask::Weaken(made.weak.join(", "))),
                    Ok(made) => {
                        this.file.done = made.change.is_some().then_some(title);
                        (this.file.editing, this.file.said) = (None, made.said);
                    }
                }
                this.turn_of_write += 1;
                this.reread(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn file_view(&mut self, c: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        // Поле правки осталось от другого файла.
        if self.file.editing.as_ref().is_some_and(|e| e.shared != self.project) {
            self.file = Open::default();
        }
        let Some(files) = self.files.as_ref() else { return div() };
        let list = div().flex().flex_col().px(px(10.));
        list.child(self.text_block(files, c, cx))
            .children(self.file.said.clone().map(|said| {
                named(div().id("file-said"), Role::Alert, said.clone()).pt(px(10.)).text_color(c.youtx).child(said)
            }))
            .children(self.file_ask(c, cx))
            .child(self.links(files, c, window, cx))
            .child(self.keys_list(files, c, cx))
    }

    fn file_ask(&self, c: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let (asked, yes) = match self.file.ask.as_ref()? {
            Ask::Reset { lost, shared, .. } => (words::ask_reset(lost, *shared), words::RESET_YES),
            Ask::Weaken(keys) => (words::ask_weaken(keys), words::SAVE_ANYWAY),
        };
        let yes = Button::new("yes", &self.shared, yes).small().primary().on_click(cx.listener(|this, _, _, cx| {
            match this.file.ask {
                Some(Ask::Reset { .. }) => this.reset_file(cx),
                Some(Ask::Weaken(_)) => this.save_file(true, cx),
                None => {}
            }
        }));
        let no = Button::new("no", &self.shared, words::DONT).small().back(c.tile2).on_click(cx.listener(
            |this, _, _, cx| {
                this.file.ask = None;
                cx.notify();
            },
        ));
        let words = named(div().id("file-ask"), Role::Alert, asked.clone()).child(asked);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .pt(px(10.))
                .child(words)
                .child(div().flex().gap(px(6.)).child(yes).child(no)),
        )
    }

    fn links(&self, files: &Files, c: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let link = |id: &'static str, words: &'static str| {
            reach(div().id(id), Role::Link, words, c.blue.opacity(0.7)).underline().cursor_pointer().child(words)
        };
        let reset = link("reset", words::RESET_ALL).on_click(cx.listener(|this, _, _, cx| this.ask_reset(cx)));
        let import = (files.bdv && !self.project)
            .then(|| link("import", words::IMPORT_BDV).on_click(cx.listener(|this, _, _, cx| this.import_bdv(cx))));
        let next = undo::next(&self.place.project, false, cx);
        let asked = window.window_handle();
        let back = self.file.done.filter(|title| next.as_deref() == Some(*title)).map(|_| {
            link("undo-file", words::UNDO).on_click(cx.listener(move |this, _, _, cx| {
                this.file.done = None;
                let place = this.place.clone();
                // Окно само сейчас меняется: отмена начинается после.
                cx.defer(move |cx| undo::step(place, false, asked, cx));
            }))
        });
        div().flex().flex_col().items_start().gap(px(6.)).pt(px(12.)).child(reset).children(import).children(back)
    }
}
