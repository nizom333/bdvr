//! Правая сторона экрана: шапка, плашки, терминал со строкой ввода и подвал.
use super::*;

impl Session {
    /// Терминал, причина, по которой в него не пишут, и строка ввода.
    fn dark(&self, session: Option<&str>, cx: &mut Context<Self>) -> Div {
        let dim = rgb(tty::DIM);
        let dark = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .mx(px(6.))
            .rounded(px(radius::GROUP))
            .bg(rgb(tty::BACK))
            .text_color(rgb(tty::TEXT));
        let Some((_, terminal)) = self.open.as_ref().filter(|_| session.is_some()) else {
            let none = self.card(cx).is_some().then_some(words::NONE);
            return dark.items_center().justify_center().text_color(dim).children(none);
        };
        let read = terminal.read(cx);
        let said = read.trouble().or(read.ended()).map(str::to_owned);
        // Не ведёт очередь или программа кончилась — писать некуда.
        let shut = read.ended().is_some() || (read.trouble().is_some() && read.text().is_empty());
        let asks = self.card(cx).is_some_and(|c| c.ask.as_ref().is_some_and(|a| a.answers));
        let mono = || div().flex_none().font_family("Menlo").text_size(px(cells::FONT)).text_color(dim);
        let line = (!shut || asks).then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(9.))
                .h(px(35.))
                .mx(px(10.))
                .mb(px(10.))
                .px(px(11.))
                .rounded(px(radius::BUTTON_SMALL))
                .bg(white().opacity(tty::FIELD))
                .child(mono().child("❯"))
                .child(div().flex_1().min_w_0().child(self.line.clone()))
                .child(mono().child("Enter"))
        });
        dark.child(div().flex_1().min_h_0().px(px(18.)).pt(px(14.)).pb(px(10.)).child(terminal.clone()))
            .children(said.map(|said| div().flex_none().px(px(18.)).pb(px(8.)).text_color(dim).child(said)))
            .children(line)
    }

    pub(super) fn panel(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let back = if self.windowed { c.win } else { c.side };
        let panel = div().flex().flex_col().flex_1().min_w_0().min_h_0().bg(back);
        let panel = panel.when(!self.full && !self.windowed, |d| d.rounded(px(radius::PANEL)));
        let Some(card) = self.card(cx).cloned() else { return panel.child(self.dark(None, cx)).py(px(6.)) };
        let session = card.session.as_deref();
        panel.child(self.head(&card, c, cx)).children(self.banners(&card, c, cx)).child(self.dark(session, cx)).map(
            |d| match session {
                Some(session) => d.child(self.foot(&card, session, c)),
                None => d.pb(px(6.)),
            },
        )
    }
}
