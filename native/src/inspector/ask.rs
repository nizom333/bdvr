//! Вопрос агента, остановка перед слиянием, проваленная проверка и план — одной оранжевой карточкой.
use crate::parts::reach;
use bdvr::view::{Ask, AskKind, Card};
use bdvr_desk::act::Act;
use gpui::Role;
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, FontWeight, HighlightStyle, InteractiveText, StyledText, UnderlineStyle, div, px,
};
use jiff::Timestamp;

use super::{Inspector, Seen, white, words};
use crate::parts::{Button, Icon, icon};
use crate::theme::{Theme, radius, size};

/// Что делает выбранный вариант.
pub(crate) enum Pick {
    Say(String),
    Stronger(Timestamp),
    Unmet(Timestamp, String),
}

pub(crate) struct Choice {
    pub(crate) name: String,
    pub(crate) about: String,
    pub(crate) pick: Pick,
}

impl Pick {
    pub(crate) fn act(self, issue: String) -> Act {
        match self {
            Self::Say(text) => Act::Answer { issue, text },
            Self::Stronger(since) => Act::Stronger { issue, since },
            Self::Unmet(since, what) => Act::Unmet { issue, since, what },
        }
    }
}

/// Варианты карточки по порядку: их номера — те же цифры на клавиатуре.
/// Они же стоят в меню значка: ответ оттуда и из карточки — одно поручение.
pub(crate) fn choices(ask: &Ask) -> Vec<Choice> {
    if matches!(ask.kind, AskKind::Plan | AskKind::Held) {
        return Vec::new();
    }
    let mut all: Vec<Choice> = ask
        .options
        .iter()
        .map(|o| {
            let (name, about) = o.split_once('\n').unwrap_or((o, ""));
            Choice { name: name.to_owned(), about: about.to_owned(), pick: Pick::Say(o.clone()) }
        })
        .collect();
    if ask.kind == AskKind::Check
        && let Some(since) = ask.since
    {
        all.extend(ask.stronger.as_ref().map(|s| Choice {
            name: words::stronger(&s.model),
            about: words::stronger_about(s.tokens),
            pick: Pick::Stronger(since),
        }));
        all.extend(ask.criterion.as_ref().map(|what| Choice {
            name: words::UNMET.to_owned(),
            about: what.clone(),
            pick: Pick::Unmet(since, what.clone()),
        }));
    }
    all
}

pub(super) fn heading(c: &crate::theme::Theme, glyph: Icon, name: impl IntoElement, waits: Option<String>) -> Div {
    let tile = div().flex_none().flex().items_center().justify_center().size(px(28.)).rounded(px(8.)).bg(c.btn);
    div().flex().items_center().gap(px(9.)).child(tile.child(icon(glyph, 16., c.btnt))).child(
        div()
            .min_w_0()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
            .children(waits.map(|w| div().text_size(px(size::SMALL)).line_height(px(size::SMALL_LINE)).child(w))),
    )
}

pub(super) fn title(words: impl Into<gpui::SharedString>) -> Div {
    div().text_size(px(17.)).line_height(px(22.)).font_weight(FontWeight::SEMIBOLD).child(words.into())
}

/// Подчёркнутая ссылка.
pub(super) fn link(id: &'static str, words: &'static str, c: &crate::theme::Theme) -> gpui::Stateful<Div> {
    reach(div().id(id), Role::Link, words, c.blue.opacity(0.7)).underline().cursor_pointer().child(words)
}

impl Inspector {
    /// Вариант `at` по щелчку или цифре.
    pub(super) fn choose(&mut self, at: usize, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let Some(card) = state.card() else { return };
        let Some(ask) = card.ask.as_ref().filter(|a| !card.sent && a.answers) else { return };
        if let Some(choice) = choices(ask).into_iter().nth(at) {
            self.tell(format!("say:{at}"), true, |issue| choice.pick.act(issue), cx);
        }
    }

    pub(super) fn ask(&mut self, seen: &Seen, cx: &mut Context<Self>) -> Option<Div> {
        let card = seen.card.as_ref()?;
        let ask = card.ask.as_ref().filter(|_| seen.asking)?;
        let body = match ask.kind {
            AskKind::Plan => self.plan(seen, card, ask, cx),
            _ => self.question(seen, card, ask, cx),
        };
        Some(
            body.flex()
                .flex_col()
                .gap(px(8.))
                .p(px(11.))
                .rounded(px(radius::BLOCK))
                .bg(seen.c.you)
                .text_color(seen.c.yout),
        )
    }

    pub(super) fn waits(seen: &Seen, card: &Card) -> Option<String> {
        let time = card.time_here?;
        let secs = time.secs + time.since.map_or(0, |t| seen.now.duration_since(t).as_secs());
        Some(words::waits(secs))
    }

    /// Поле ответа с кнопкой внутри.
    pub(super) fn answer_field(
        &mut self,
        c: Theme,
        busy: Option<&str>,
        key: &str,
        hint: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let input = self.reply(key, hint, cx);
        let text = input.read(cx).text().to_owned();
        let sending = busy == Some("send");
        let send = Button::new("send", &self.shared, if sending { words::SENDING } else { words::SEND })
            .primary()
            .small()
            .busy(sending)
            .disabled(text.trim().is_empty() || busy.is_some())
            .on_click(cx.listener(move |this, _, _, cx| this.say("send", text.clone(), cx)));
        white(&c)
            .flex()
            .items_center()
            .gap(px(4.))
            .pr(px(6.))
            .min_h(px(36.))
            .child(div().flex_1().min_w_0().child(input))
            .child(send)
    }

    fn question(&mut self, seen: &Seen, card: &Card, ask: &Ask, cx: &mut Context<Self>) -> Div {
        let c = seen.c;
        let (glyph, name) = match ask.kind {
            AskKind::Held => (Icon::Stop, words::held(ask.before.unwrap_or_default())),
            AskKind::Check => (Icon::Warn, words::FAILED),
            AskKind::Consent => (Icon::Warn, words::CONSENT),
            _ if ask.answers => (Icon::Ask, words::ASKS),
            _ => (Icon::Ask, words::NEEDS_YOU),
        };
        let held = ask.kind == AskKind::Held;
        let key = super::key_of(&card.id, ask);
        let idle = seen.busy.is_none();
        let mut body = div().child(heading(&c, glyph, name, Self::waits(seen, card))).child(title(ask.title.clone()));
        // Ссылка на отчёт стоит в конце подробностей, той же строкой.
        let report = card.report.as_ref();
        let mut details = ask.details.clone();
        let mut at = 0..0;
        if report.is_some() {
            if !details.is_empty() {
                details.push(' ');
            }
            at = details.len()..details.len() + words::DONE_ALREADY.len();
            details.push_str(words::DONE_ALREADY);
        }
        if !details.is_empty() {
            let underline = HighlightStyle {
                underline: Some(UnderlineStyle { thickness: px(1.), ..Default::default() }),
                ..Default::default()
            };
            let links: Vec<_> = report.map(|_| at.clone()).into_iter().collect();
            let marks = links.iter().map(|at| (at.clone(), underline)).collect::<Vec<_>>();
            let (this, toggle) = (cx.entity(), key.clone());
            // Ссылку в тексте клавиатурой не взять: под Tab встаёт весь текст с ней.
            let keys = report.map(|_| toggle.clone());
            let text = InteractiveText::new("done-already", StyledText::new(details).with_highlights(marks)).on_click(
                links,
                move |_, _, cx| {
                    this.update(cx, |this, cx| {
                        this.report = (this.report.as_ref() != Some(&toggle)).then(|| toggle.clone());
                        cx.notify();
                    });
                },
            );
            let shown = div().id("details").max_h(px(160.)).overflow_y_scroll().child(text);
            body = body.child(shown.when_some(keys, |d, key| {
                reach(d, Role::Button, words::DONE_ALREADY, c.blue.opacity(0.7)).on_click(cx.listener(
                    move |this, e: &ClickEvent, _, cx| {
                        // Щелчок мышью уже взяла ссылка.
                        if matches!(e, ClickEvent::Keyboard(_)) {
                            this.report = (this.report.as_ref() != Some(&key)).then(|| key.clone());
                            cx.notify();
                        }
                    },
                ))
            }));
        }
        if let Some(report) = report.filter(|_| self.report.as_ref() == Some(&key)) {
            let text = div().id("report").max_h(px(200.)).overflow_y_scroll().p(px(10.)).child(report.clone());
            body = body.child(white(&c).child(text));
        }
        if held {
            body = body.child(self.held(seen, card, ask, cx));
        }

        let mut list = div().flex().flex_col().gap(px(4.));
        for (i, choice) in choices(ask).into_iter().enumerate() {
            let busy = seen.busy.as_deref() == Some(format!("say:{i}").as_str());
            let about = if busy { words::SENDING.to_owned() } else { choice.about };
            let row = white(&c)
                .id(("choice", i))
                .aria_label(choice.name.clone())
                .flex()
                .gap(px(8.))
                .px(px(12.))
                .py(px(10.))
                .when(!ask.answers || (!idle && !busy), |d| d.opacity(0.42))
                .when(ask.answers && idle, |d| {
                    reach(d, Role::Button, choice.name.clone(), c.blue.opacity(0.7))
                        .cursor_pointer()
                        .hover(|d| d.bg(c.hovered(c.pop, 0.06)))
                        .on_click(cx.listener(move |this, _, _, cx| this.choose(i, cx)))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(choice.name))
                        .when(!about.is_empty(), |d| {
                            d.child(div().text_color(c.dim).line_height(px(17.)).child(about))
                        }),
                )
                .child(div().flex_none().text_color(c.faint).text_size(px(size::SMALL)).child((i + 1).to_string()));
            list = list.child(row);
        }
        body = body.when(!held, |d| d.child(list));

        if ask.answers && !held {
            body = body.child(self.answer_field(c, seen.busy.as_deref(), &key, words::OWN_WORDS, cx));
        }
        if matches!(ask.kind, AskKind::Check | AskKind::Consent | AskKind::Other)
            && ask.retry
            && let Some(since) = ask.since
        {
            let words = match ask.kind {
                AskKind::Check => words::AGAIN,
                AskKind::Consent => words::AGREE,
                _ => words::RETRY,
            };
            body = body.child(
                Button::new("again", &self.shared, words)
                    .large()
                    .busy(seen.busy.as_deref() == Some("again"))
                    .disabled(!idle)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tell("again", true, |issue| Act::Retry { issue, since }, cx);
                    })),
            );
        }

        let small = |d: Div| d.text_size(px(size::SMALL)).line_height(px(size::SMALL_LINE));
        let others = if ask.kind == AskKind::Check { words::OTHERS_GO } else { words::OTHERS };
        let foot = div().flex().flex_col().children(seen.running.then(|| small(div()).child(others)));
        let mut links = small(div().flex().flex_wrap().gap(px(12.)).font_weight(FontWeight::MEDIUM));
        if ask.kind == AskKind::Question && ask.answers {
            links = links.child(
                link("decide", words::DECIDE, &c)
                    .on_click(cx.listener(|this, _, _, cx| this.say("decide", words::DECIDE_TEXT.to_owned(), cx))),
            );
        }
        if let Some(auto) = ask.auto {
            let words = if auto { words::AUTO_OFF } else { words::AUTO_ON };
            links = links.child(link("auto", words, &c).on_click(cx.listener(move |this, _, _, cx| {
                this.tell("auto", false, |_| Act::Auto { on: !auto }, cx);
            })));
        }
        body.child(foot.child(links))
    }
}
