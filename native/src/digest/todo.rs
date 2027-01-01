//! Ждущее человека: карточка на дело, и решается оно прямо здесь.
use bdvr_desk::act::Act;
use bdvr_desk::digest::{Does, Todo};
use gpui::prelude::*;
use gpui::{ClipboardItem, Context, Div, FontWeight, Role, div, px};

use super::{Opened, Summary, words};
use crate::parts::{Button, Icon, icon, named};
use crate::theme::{Theme, radius};

fn name(one: &Todo) -> String {
    match (&one.issue, one.title.is_empty()) {
        (None, true) => words::STANDS.into(),
        (None, false) => format!("{}: {}", words::SECRET, one.title),
        (Some(id), true) => id.clone(),
        _ => one.title.clone(),
    }
}

fn glyph(one: &Todo) -> Icon {
    match one.act.as_ref().map(|(does, _)| *does) {
        Some(Does::Land | Does::Pass(_)) => Icon::Merge,
        Some(Does::Done) => Icon::Me,
        Some(Does::Retry) => Icon::Warn,
        Some(Does::Resume) => Icon::Play,
        None if one.unread > 0 => Icon::Doc,
        None if one.answers => Icon::Ask,
        None => Icon::Stop,
    }
}

fn does(of: Does) -> &'static str {
    use crate::inspector::words as say;
    match of {
        Does::Land => say::LAND,
        Does::Pass(before) => say::pass(before),
        Does::Retry => say::RETRY,
        Does::Done => say::SUBMIT,
        Does::Resume => words::RESUME,
    }
}

impl Summary {
    pub(super) fn todo(&self, c: Theme, all: &[Todo], cx: &mut Context<Self>) -> Div {
        let list = div().flex().flex_col().gap(px(3.)).pb(px(14.));
        if all.is_empty() {
            let said = named(div().id("digest-free"), Role::Label, words::NOTHING_WAITS);
            return list.child(said.text_color(c.dim).child(words::NOTHING_WAITS));
        }
        let last = all.len() - 1;
        list.children(all.iter().enumerate().map(|(i, one)| {
            let (top, bottom) = (i == 0, i == last);
            let round = |end: bool| px(if end { radius::BLOCK } else { radius::JOINT });
            self.card(c, i, one, cx).rounded_t(round(top)).rounded_b(round(bottom))
        }))
    }

    fn card(&self, c: Theme, i: usize, one: &Todo, cx: &mut Context<Self>) -> Div {
        let title = name(one);
        let text = match one.unread {
            0 => one.text.clone(),
            n => words::unread(n),
        };
        let said = format!("{title}. {text}");
        let tile = div().flex_none().flex().items_center().justify_center().size(px(26.)).rounded(px(7.));
        let words = div()
            .flex_1()
            .min_w(px(220.))
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title.clone()))
            .child(div().child(text));
        let head = named(div().id(("digest-todo", i)), Role::ListItem, said)
            .flex()
            .flex_1()
            .min_w(px(260.))
            .items_center()
            .gap(px(11.))
            .child(tile.bg(c.you).child(icon(glyph(one), 15., c.yout)))
            .child(words);
        let row = div().flex().flex_wrap().items_center().gap(px(8.)).child(head).child(self.buttons(c, i, one, cx));
        let reply = self.doing.reply.as_ref().filter(|(of, _)| Some(of) == one.issue.as_ref());
        let reply = reply.map(|(_, input)| {
            let send = Button::new("digest-send", &self.shared, words::SEND).primary().small();
            let send = send.on_click(cx.listener(|this, _, _, cx| this.send(cx)));
            let cancel = Button::new("digest-cancel", &self.shared, words::CANCEL).small();
            let cancel = cancel.on_click(cx.listener(|this, _, window, cx| {
                this.doing.reply = None;
                if let Some(back) = this.doing.from.take() {
                    window.focus(&back, cx);
                }
                cx.notify();
            }));
            let field = div().flex_1().min_w(px(240.)).rounded(px(radius::BUTTON)).bg(c.pop).child(input.clone());
            div().flex().flex_wrap().items_center().gap(px(8.)).pt(px(8.)).child(field).child(send).child(cancel)
        });
        div().flex().flex_col().px(px(15.)).py(px(9.)).bg(c.yousoft).child(row).children(reply)
    }

    fn buttons(&self, c: Theme, i: usize, one: &Todo, cx: &mut Context<Self>) -> Div {
        let whose = name(one);
        let key = one.issue.clone().unwrap_or_else(|| one.title.clone());
        let going = self.doing.going.as_ref() == Some(&key);
        let busy = self.doing.going.is_some();
        let button = |id: &'static str, said: String| {
            let full = format!("{said}: {whose}");
            Button::new((id, i), &self.shared, said).name(full).back(c.hl2)
        };
        let mut all = div().flex().flex_wrap().justify_end().items_center().gap(px(6.));
        if let Some(issue) = one.issue.clone() {
            let look = button("digest-look", words::LOOK.into());
            all = all.child(look.on_click(cx.listener(move |_, _, _, cx| cx.emit(Opened(issue.clone())))));
        }
        if let (Some(command), None) = (one.command.clone(), &one.act) {
            let copy = button("digest-copy", words::COPY.into()).icon(Icon::Copy);
            all = all.child(copy.on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(command.clone()));
            }));
        }
        let Some(issue) = one.issue.clone() else { return self.main(all, i, one, key, cx) };
        if one.answers {
            for (at, option) in one.options.iter().enumerate() {
                let short = option.split('\n').next().unwrap_or_default().to_owned();
                let choice = Button::new(("digest-option", i * 8 + at), &self.shared, short.clone())
                    .name(format!("{short}: {whose}"))
                    .back(c.hl2)
                    .disabled(busy)
                    .busy(going);
                let (key, issue, text) = (key.clone(), issue.clone(), option.clone());
                all = all.child(choice.on_click(cx.listener(move |this, _, _, cx| {
                    let act = Act::Answer { issue: issue.clone(), text: text.clone() };
                    this.errand(key.clone(), Some(issue.clone()), act, cx);
                })));
            }
            let reply = button("digest-reply", words::REPLY.into()).disabled(busy);
            all = all.child(reply.on_click(cx.listener(move |this, _, window, cx| {
                this.reply(issue.clone(), window, cx);
            })));
        }
        self.main(all, i, one, key, cx)
    }

    /// Главная кнопка дела — последней.
    fn main(&self, all: Div, i: usize, one: &Todo, key: String, cx: &mut Context<Self>) -> Div {
        let Some((of, act)) = one.act.clone() else { return all };
        let said = does(of);
        let main = Button::new(("digest-do", i), &self.shared, said)
            .name(format!("{said}: {}", name(one)))
            .primary()
            .busy(self.doing.going.as_ref() == Some(&key))
            .disabled(self.doing.going.is_some());
        let issue = one.issue.clone();
        all.child(main.on_click(cx.listener(move |this, _, _, cx| {
            this.errand(key.clone(), issue.clone(), act.clone(), cx);
        })))
    }
}
