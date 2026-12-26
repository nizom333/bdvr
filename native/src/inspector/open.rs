//! «Открыть сессию» и команда к ней.
use gpui::prelude::*;
use gpui::{ClipboardItem, Context, Div, div, px};

use super::{Inspector, Seen, note, white, words};
use crate::parts::{Button, Icon};
use crate::popped::Kind;
use crate::theme::size;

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
                    let (to, aside) = (this.shared.state.clone(), this.aside);
                    to.update(cx, |state, cx| {
                        // В окне задачи сессии открыться негде: у неё своё окно.
                        if aside {
                            state.popout(&id, Kind::Session, cx);
                        } else {
                            state.show_session(id.clone(), cx);
                        }
                        cx.notify();
                    });
                }));
            let copy = Button::new("copy-command", &self.shared, words::COPY_COMMAND)
                .icon(Icon::Copy)
                .tight()
                .on_click(cx.listener(|this, _, _, cx| this.copy_command(cx)));
            let buttons = match self.aside {
                true => div().flex().flex_col().gap(px(5.)).child(open.wide()).child(copy.wide()),
                false => div().flex().flex_wrap().gap(px(5.)).child(open).child(copy),
            };
            block = block.child(buttons);
        }
        Some(block)
    }
}
