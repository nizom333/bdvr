//! Сессия, режим задачи и её шаги.
use bdvr::list::Mark;
use bdvr::view::{Mode, Row, State as Step, Step as Line, StepName};
use bdvr_desk::act::{self, Act, Way};
use gpui::prelude::*;
use gpui::{ClipboardItem, Context, Div, FontWeight, div, px};

use super::{Inspector, Seen, note, term, white, words};
use crate::parts::{Button, Choice, Icon, icon, step_icon};
use crate::theme::size;

/// Порядок тот же, что у [`words::MODES`].
const WAYS: [Way; 5] = [Way::Rule, Way::Auto, Way::Stop, Way::Step, Way::Mine];

/// Шаги самой задачи; остальные она проходит вместе с эпиком.
pub(super) fn own_steps(row: &Row) -> impl Iterator<Item = &Line> {
    row.steps.iter().filter(|s| matches!(s.name, StepName::Code | StepName::Check | StepName::Accept | StepName::Merge))
}

/// Что станет по переключателю «остановка»: снятая по правилу возвращается к правилу, а не к своей метке.
pub fn toggled(stop: bool, always: bool, own: bool) -> Way {
    match () {
        () if !stop => Way::Stop,
        () if always || !own => Way::Auto,
        () => Way::Rule,
    }
}

/// Как задача пойдёт: прочитанная карточка новее строки.
struct Chosen {
    mode: Mode,
    own: bool,
    stop: bool,
}

fn chosen(seen: &Seen) -> Chosen {
    let row = &seen.row;
    let card = seen.card.as_ref();
    card.map_or(Chosen { mode: row.mode, own: row.own, stop: row.stop }, |k| Chosen {
        mode: k.mode,
        own: k.own,
        stop: k.stop,
    })
}

/// Почему задача идёт так.
pub fn rule(mode: Mode, own: bool, risky: bool, always: bool, stops: &[StepName]) -> &'static str {
    match () {
        () if own && mode == Mode::Stop => words::RULE_CHOSEN,
        () if own => words::RULE_OWN,
        () if always => words::RULE_ALWAYS,
        () if risky && stops.contains(&StepName::Base) => words::RULE_RISKY,
        () => words::RULE_AUTO,
    }
}

impl Inspector {
    pub(super) fn session(&mut self, seen: &Seen, cx: &mut Context<Self>) -> Option<Div> {
        let c = seen.c;
        let session = seen.card.as_ref().and_then(|k| k.session.clone());
        if session.is_none() && seen.resume.is_none() {
            return None;
        }
        let mut block = div().flex().flex_col().gap(px(6.));
        if let Some(command) = seen.resume.clone() {
            let copy = command.clone();
            block = block.child(note(words::NOT_LED, c.dim)).child(
                white(&c)
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(10.))
                    .p(px(3.))
                    .child(div().flex_1().min_w_0().font_family("Menlo").text_size(px(size::SMALL)).child(command))
                    .child(
                        Button::new("copy-resume", &self.shared, "")
                            .icon(Icon::Copy)
                            .name(words::COPY)
                            .small()
                            .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))),
                    ),
            );
        }
        if session.is_some() {
            let id = seen.row.id.clone();
            let open = Button::new("open-session", &self.shared, words::OPEN_SESSION)
                .icon(Icon::Term)
                .primary()
                .tight()
                .on_click(cx.listener(move |this, _, _, cx| {
                    let to = this.shared.state.clone();
                    to.update(cx, |state, cx| {
                        state.open_session(id.clone());
                        cx.notify();
                    });
                }));
            let copy = Button::new("copy-command", &self.shared, words::COPY_COMMAND)
                .icon(Icon::Copy)
                .tight()
                .on_click(cx.listener(|this, _, _, cx| this.copy_command(cx)));
            block = block.child(div().flex().flex_wrap().gap(px(5.)).child(open).child(copy));
        }
        Some(block)
    }

    /// Прежний путь: сессия в программе терминала человека.
    pub(super) fn terminal_app(&mut self, issue: String, session: Option<String>, cx: &mut Context<Self>) {
        self.elsewhere(
            issue,
            move |home, project| {
                let line = act::command(home, project, session.as_deref()).map_err(|e| crate::words::refusal(&e))?;
                term::open(home, &line).map_err(|e| format!("{e:#}"))
            },
            cx,
        );
    }

    /// Команду подключения знает доска: читает её не кадр.
    fn copy_command(&mut self, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let session = state.card().and_then(|k| k.session.clone());
        let (Some(place), Some(issue)) = (state.place(), state.picked()) else { return };
        let (home, project, issue) = (place.home.clone(), place.project.clone(), issue.to_owned());
        let read = cx.background_spawn(async move {
            act::command(&home, &project, session.as_deref()).map_err(|e| crate::words::refusal(&e))
        });
        cx.spawn(async move |this, cx| {
            let line = read.await;
            this.update(cx, |this, cx| {
                match line {
                    Ok(line) => cx.write_to_clipboard(ClipboardItem::new_string(line)),
                    Err(why) => this.trouble = Some((issue, why)),
                }
                cx.notify();
            })
        })
        .detach();
    }

    pub(super) fn mode(&mut self, seen: &Seen, cx: &mut Context<Self>) -> Option<Div> {
        let c = seen.c;
        let row = &seen.row;
        if row.mark == Mark::Done {
            return None;
        }
        // В строке — как задача пойдёт, в списке отмечено, что выбрано у неё самой.
        let is = chosen(seen);
        let shown = words::mode(is.mode);
        let at = if is.own { words::MODES.iter().position(|&m| m == shown).unwrap_or(0) } else { 0 };
        let mut names = words::MODES;
        if !is.own {
            names[0] = shown;
        }
        let this = cx.entity();
        let list = Choice::new("mode", &self.shared, names, at, move |i, _, cx| {
            let Some(&way) = WAYS.get(i) else { return };
            this.update(cx, |this, cx| {
                this.tell("mode", false, |issue| Act::Mode { issues: vec![issue], mode: way }, cx);
            });
        });
        let glyph = match is.mode {
            Mode::Auto => Icon::Auto,
            Mode::Stop => Icon::Stop,
            Mode::Step => Icon::Step,
            Mode::Mine => Icon::Me,
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .px(px(5.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(icon(glyph, 14., c.dim))
                        .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(words::MODE))
                        .child(list),
                )
                .child(
                    div().text_size(px(size::SMALL)).line_height(px(size::SMALL_LINE)).text_color(c.dim).child(rule(
                        is.mode,
                        is.own,
                        row.risky,
                        seen.always,
                        &seen.stops,
                    )),
                ),
        )
    }

    pub(super) fn steps(&mut self, seen: &Seen, cx: &mut Context<Self>) -> Option<Div> {
        let c = seen.c;
        let row = &seen.row;
        let own: Vec<&Line> = own_steps(row).collect();
        if own.is_empty() {
            return None;
        }
        let mut list = div().flex().flex_col().px(px(5.));
        for (i, s) in own.iter().enumerate() {
            let (back, ink) = match s.state {
                Step::Now if row.program => (c.btn, c.btnt),
                Step::Now => (c.blue, c.bluet),
                Step::You => (c.you, c.yout),
                Step::Done => (c.btn, c.btnt),
                Step::Ahead => (c.pop, c.dim),
            };
            let tile = div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(22.))
                .rounded(px(6.5))
                .bg(back)
                .when(s.state == Step::Now, |d| d.border_2().border_color(back.opacity(0.4)))
                .child(icon(step_icon(s.name), 13., ink));
            let last = i + 1 == own.len();
            let line = if s.state == Step::Done { c.ink.opacity(0.5) } else { c.line };
            let mark = div()
                .flex_none()
                .w(px(22.))
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .relative()
                .when(!last, |d| d.child(div().absolute().top(px(26.)).h(px(9.)).left(px(10.)).w(px(2.)).bg(line)))
                .child(tile);
            let strong = matches!(s.state, Step::Now | Step::You);
            let secs = s.time.secs + s.time.since.map_or(0, |t| seen.now.duration_since(t).as_secs());
            let time = (s.state != Step::Ahead).then(|| words::minutes(secs));
            let stop = if s.name == StepName::Merge && s.state != Step::Done {
                Some(self.stop_mark(seen, cx).into_any_element())
            } else {
                let met = s.state == Step::Ahead && (row.stops.contains(&s.name) || seen.stops.contains(&s.name));
                met.then(|| mark_of(&c, false).into_any_element())
            };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .h(px(31.))
                    .child(mark)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when(strong, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .when(s.state == Step::Ahead, |d| d.text_color(c.dim))
                            .child(words::step(s.name)),
                    )
                    .children(time.map(|t| div().flex_none().text_color(c.dim).child(t)))
                    .children(stop),
            );
        }
        if !seen.asking {
            let rest = row.steps.iter().filter(|s| !own.iter().any(|o| o.name == s.name));
            let tiles = rest.map(|s| icon(step_icon(s.name), 13., c.faint));
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(31.))
                    .child(div().flex_1().text_color(c.dim).child(words::WITH_EPIC))
                    .children(tiles),
            );
        }
        Some(list)
    }

    /// Переключатель «остановка» перед слиянием.
    fn stop_mark(&mut self, seen: &Seen, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let is = chosen(seen);
        let (stop, own, always) = (is.stop, is.own, seen.always);
        let idle = seen.busy.is_none();
        mark_of(&seen.c, stop)
            .id("stop-mark")
            .aria_label(words::STOP_MARK)
            .when(seen.busy.as_deref() == Some("stop"), |d| d.opacity(0.5))
            .when(idle, |d| {
                d.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                    let mode = toggled(stop, always, own);
                    this.tell("stop", false, |issue| Act::Mode { issues: vec![issue], mode }, cx);
                }))
            })
    }
}

/// Слово и черта: оранжевая — остановка стоит.
fn mark_of(c: &crate::theme::Theme, pressed: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .px(px(4.))
        .text_size(px(12.))
        .text_color(c.dim)
        .child(words::STOP_MARK)
        .child(div().w(px(4.)).h(px(14.)).rounded(px(1.5)).bg(if pressed { c.you } else { c.wait }))
}
