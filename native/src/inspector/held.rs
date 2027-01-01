//! Остановка сданной работы: что прочитать самому, «Изменения», кнопка, что пускает дальше, и правило, что остановило.
use crate::parts::reach;
use gpui::Role;
use std::rc::Rc;

use bdvr::view::{Ask, Card};
use bdvr_desk::act::{self, Dropped};
use bdvr_desk::diff::Review;
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, ElementId, SharedString, Stateful, div, px};
use jiff::Timestamp;

use super::{Inspector, Seen, ask::link, key_of, note, white, words};
use crate::parts::{Button, Icon, icon};
use crate::read::words as read;
use crate::theme::{Theme, size};

/// Прочитанные изменения.
pub(super) struct Read {
    /// Задача и остановка, у которой читали: у новой остановки коммит уже другой.
    pub(super) stamp: (String, Option<Timestamp>),
    /// Снимок, при котором читали.
    shot: u64,
    pub(super) found: Result<Rc<Review>, String>,
}

/// Что прочитала программа к этому кадру; `None` — ещё читает.
pub(super) type Found = Option<Result<Rc<Review>, String>>;

/// Коммит, на который можно дать согласие: всё отмеченное прочитано.
pub(super) fn ready(found: &Found) -> Option<String> {
    let review = found.as_ref()?.as_ref().ok()?;
    review.files.iter().all(|f| f.place.is_none() || f.read).then(|| review.tip.clone())
}

impl Inspector {
    /// Что лежит в карточке остановки задачи.
    pub(super) fn held(&mut self, seen: &Seen, card: &Card, ask: &Ask, cx: &mut Context<Self>) -> Div {
        let (c, busy) = (seen.c, seen.busy.as_deref());
        let found = self.found(&card.id, ask.since, cx);
        let tip = ready(&found).filter(|_| ask.retry);
        let field = self.answer_field(c, busy, &key_of(&card.id, ask), words::REMARK, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(self.places(c, &found, cx))
            .child(field)
            .child(self.buttons(c, words::pass(ask.before.unwrap_or_default()).into(), tip, busy, ask.since, cx))
            .child(self.rule(c, &card.id, words::RULE_LABEL, cx))
    }

    /// Места, что читать самому: щелчок открывает лист на этом файле.
    pub(super) fn places(&mut self, c: Theme, found: &Found, cx: &mut Context<Self>) -> Div {
        let review = match found {
            None => return div().child(note(read::READING, c.yout)),
            Some(Err(why)) => return div().child(note(why.clone(), c.yout)),
            Some(Ok(review)) => review,
        };
        let yours = review.files.iter().filter_map(|f| f.place.as_ref().map(|mark| (f, mark)));
        let rows: Vec<Stateful<Div>> = yours
            .enumerate()
            .map(|(i, (file, mark))| {
                let path = file.path.clone();
                let name = file.path.rsplit('/').next().unwrap_or(&file.path).to_owned();
                let why = read::reason(mark);
                let head = div()
                    .flex()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().truncate().font_family("Menlo").text_size(px(12.)).child(name))
                    .children(read::range(mark).map(|range| div().flex_none().text_color(c.dim).child(range)));
                reach(div().id(ElementId::from(("place", i))), Role::Button, file.path.clone(), c.blue.opacity(0.7))
                    .flex()
                    .flex_none()
                    .gap(px(10.))
                    .px(px(7.))
                    .py(px(6.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .hover(|d| d.bg(c.hovered(c.pop, 0.06)))
                    .child(div().pt(px(2.)).child(icon(if file.read { Icon::Ok } else { Icon::Show }, 14., c.dim)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(head)
                            .child(div().line_height(px(16.)).text_color(c.dim).child(why.to_owned())),
                    )
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        this.open_read(Some(path.clone()), e.position(), window, cx);
                    }))
            })
            .collect();
        if rows.is_empty() {
            return div();
        }
        div().child(
            white(&c)
                .id("places")
                .flex()
                .flex_col()
                .gap(px(2.))
                .p(px(3.))
                .max_h(px(196.))
                .overflow_y_scroll()
                .children(rows),
        )
    }

    /// «Изменения» и «Влить»: `tip` — прочитанный коммит, без него вторая выключена.
    pub(super) fn buttons(
        &mut self,
        c: Theme,
        name: SharedString,
        tip: Option<String>,
        busy: Option<&str>,
        since: Option<Timestamp>,
        cx: &mut Context<Self>,
    ) -> Div {
        let see = Button::new("changes", &self.shared, read::NAME)
            .icon(Icon::Diff)
            .large()
            .back(c.ink.opacity(0.13))
            .on_click(cx.listener(|this, e: &ClickEvent, window, cx| this.open_read(None, e.position(), window, cx)));
        let land = Button::new("land", &self.shared, name)
            .icon(Icon::Ok)
            .primary()
            .large()
            .wide()
            .busy(busy == Some("land"))
            .disabled(tip.is_none() || busy.is_some())
            .on_click(cx.listener(move |this, _, _, cx| {
                let Some(tip) = tip.clone() else { return };
                this.approve(tip, since, cx);
            }));
        div().flex().gap(px(8.)).child(see).child(land)
    }

    /// Какое правило остановило и как больше здесь не останавливать; после — что изменилось.
    pub(super) fn rule(&mut self, c: Theme, issue: &str, rule: &'static str, cx: &mut Context<Self>) -> Div {
        let text = div().text_size(px(size::SMALL)).line_height(px(size::SMALL_LINE));
        if let Some((_, said)) = self.said.as_ref().filter(|s| s.0 == issue) {
            return text.child(said.clone());
        }
        let id = issue.to_owned();
        let never = link("never", words::PLAN_NEVER, &c)
            .font_weight(gpui::FontWeight::MEDIUM)
            .on_click(cx.listener(move |this, _, _, cx| this.never(id.clone(), cx)));
        text.child(words::rule(rule)).child(div().flex().child(never))
    }

    fn never(&mut self, issue: String, cx: &mut Context<Self>) {
        let Some(place) = self.shared.state.read(cx).place() else { return };
        let (home, project, id) = (place.home.clone(), place.project.clone(), issue.clone());
        let done =
            cx.background_spawn(
                async move { act::never_here(&home, &project, &id).map_err(|e| crate::words::refusal(&e)) },
            );
        cx.spawn(async move |this, cx| {
            let said = match done.await {
                Ok(Dropped::Label) => words::DROPPED_LABEL.to_owned(),
                Ok(Dropped::Call) => words::DROPPED_CALL.to_owned(),
                Ok(Dropped::Land { project, person }) => words::dropped_land(project, person),
                Err(why) => why,
            };
            this.update(cx, |this, cx| {
                this.said = Some((issue, said));
                cx.notify();
            })
        })
        .detach();
    }

    /// Прочитанное больше не о том, что в ветке: читать заново.
    pub(super) fn forget_review(&mut self) {
        (self.review, self.reading) = (None, false);
        // Ответ начатого раньше чтения уже не нужен.
        self.reads += 1;
    }

    /// Изменения читает git: не на кадре.
    pub(super) fn read_changes(&mut self, issue: &str, since: Option<Timestamp>, cx: &mut Context<Self>) {
        let stamp = (issue.to_owned(), since);
        let shot = self.shared.state.read(cx).shot();
        // Не прочлось — пробуем снова с каждым новым снимком: ошибка могла быть разовой.
        let done = self.review.as_ref().is_some_and(|r| r.stamp == stamp && (r.found.is_ok() || r.shot == shot));
        if done || self.reading {
            return;
        }
        let Some(source) = self.shared.state.read(cx).diffs() else { return };
        let id = issue.to_owned();
        self.reading = true;
        let asked = self.reads;
        let read = cx.background_spawn(async move { source.review(&id) });
        cx.spawn(async move |this, cx| {
            let found = read.await.map(Rc::new);
            this.update(cx, |this, cx| {
                if this.reads != asked {
                    return;
                }
                this.review = Some(Read { stamp, shot, found });
                this.reading = false;
                cx.notify();
            })
        })
        .detach();
    }
}
