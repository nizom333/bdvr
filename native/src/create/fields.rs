//! Левая колонка: название, подробности, критерии, предложенное моделью, задачи и вложения.
use bdvr::compose::Proposal;
use gpui::prelude::*;
use gpui::{Context, Div, ElementId, Entity, FontWeight, SharedString, div, px};

use super::{Create, Kind, Open, words};
use crate::parts::{Button, Icon, Input, Switch, icon};
use crate::theme::{Theme, radius, size};

/// Ширина колонки с формой в образце.
const WIDE: f32 = 720.;

fn head(words: &'static str) -> Div {
    div().mt(px(10.)).text_size(px(size::TITLE)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(words)
}

/// Строка списка в плитке.
fn row(c: Theme) -> Div {
    div().flex().items_center().gap(px(8.)).min_h(px(36.)).px(px(9.)).rounded(px(radius::CARD)).bg(c.tile)
}

fn grow(child: impl IntoElement) -> Div {
    div().flex_1().min_w_0().child(child)
}

impl Create {
    fn button(&self, id: impl Into<ElementId>, words: impl Into<SharedString>) -> Button {
        Button::new(id, &self.shared, words).small()
    }

    /// Крестик строки: что убрать — вслух.
    fn cross(
        &self,
        id: impl Into<ElementId>,
        what: &str,
        cx: &Context<Self>,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Button {
        let create = cx.weak_entity();
        self.button(id, "").icon(Icon::X).quiet().name(words::remove(what)).on_click(move |_, _, cx| {
            // Формы уже нет — убирать нечего.
            let _ = create.update(cx, |create, cx| act(create, cx));
        })
    }

    pub(super) fn act(
        &self,
        cx: &Context<Self>,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        let create = cx.weak_entity();
        move |_, _, cx| {
            // Формы уже нет — нажимать нечего.
            let _ = create.update(cx, |create, cx| act(create, cx));
        }
    }

    pub(super) fn fields(&mut self, c: Theme, cx: &mut Context<Self>) -> Div {
        let kind = self.draft.kind;
        let mut column = div().flex().flex_col().gap(px(10.)).w_full().max_w(px(WIDE + 28.)).px(px(14.)).pb(px(16.));
        let title = div().mt(px(4.)).font_weight(FontWeight::SEMIBOLD).child(self.draft.title.clone());
        column = column.child(title);
        column = column.children(self.duplicate(c, cx));
        if kind != Kind::Bug {
            column = column.child(self.draft.details.clone()).child(self.enough(c, cx));
        }
        column = column.children(self.draft.trouble.clone().map(|t| div().text_color(c.youtx).child(t)));
        column = column
            .children(self.draft.proposal.clone().filter(|_| kind == Kind::Task).map(|p| self.proposed(&p, c, cx)));
        match kind {
            Kind::Task => column = self.criteria(column, c, cx),
            Kind::Big => column = self.parts(column, c, cx),
            Kind::Bug => {}
        }
        if kind != Kind::Big {
            column = column.child(self.attached(c, cx));
        }
        column
    }

    /// «Такая уже есть»: пока не сказано, что это другое, не записывается.
    fn duplicate(&self, c: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let alike = self.draft.alike(cx)?;
        let (id, said) = (alike.id.clone(), words::alike(&format!("{} {}", alike.id, alike.title), alike.done));
        let open = self.button("alike-open", words::OPEN_ALIKE);
        let open = open.on_click(self.act(cx, move |_, cx| cx.emit(Open(id.clone()))));
        let other = self.button("alike-other", words::OTHER).on_click(self.act(cx, Self::agree));
        let banner = div().flex().flex_col().gap(px(8.)).p(px(12.)).rounded(px(radius::CARD)).bg(c.yousoft);
        Some(
            banner
                .text_color(c.youtx)
                .child(said)
                .child(div().flex().gap(px(8.)).child(open).child(self.spot("alike-other", other))),
        )
    }

    /// Плашка с поручением модели.
    fn enough(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let big = self.draft.kind == Kind::Big;
        let (said, ask) = if big { (words::ENOUGH_BIG, words::SLICE) } else { (words::ENOUGH, words::FILL) };
        let asking = self.draft.asking();
        let button = Button::new("fill", &self.shared, if asking { words::FILLING } else { ask })
            .icon(Icon::Robot)
            .agent()
            .busy(asking)
            .disabled(self.draft.named(cx).is_empty())
            .on_click(self.act(cx, Self::ask));
        let banner = div().flex().items_center().gap(px(12.)).min_h(px(46.)).pl(px(14.)).pr(px(9.)).py(px(8.));
        banner.rounded(px(radius::CARD)).bg(c.bluesoft).child(grow(said)).child(self.spot("fill", button))
    }

    fn proposed(&self, proposal: &Proposal, c: Theme, cx: &mut Context<Self>) -> Div {
        let all = self.button("take-all", words::TAKE_ALL).on_click(self.act(cx, |create, cx| create.take(None, cx)));
        let top = div()
            .flex()
            .items_center()
            .child(grow(words::PROPOSED).font_weight(FontWeight::SEMIBOLD))
            .child(self.spot("take-all", all));
        let mut card =
            div().flex().flex_col().gap(px(6.)).p(px(9.)).rounded(px(radius::BLOCK)).bg(c.bluesoft).child(top);
        let criteria = proposal.criteria.iter().enumerate().map(|(i, t)| (false, i, t));
        let files = proposal.files.iter().enumerate().map(|(i, t)| (true, i, t));
        for (file, i, text) in criteria.chain(files) {
            let take = self.button((if file { "take-file" } else { "take" }, i), words::TAKE);
            let take = take.on_click(self.act(cx, move |create, cx| create.take(Some((file, i)), cx)));
            let glyph = if file { Icon::Doc } else { Icon::Check };
            let id = if file { format!("take-file-{i}") } else { format!("take-{i}") };
            let line =
                row(c).bg(c.pop).child(icon(glyph, 13., c.dim)).child(grow(text.clone())).child(self.spot(id, take));
            card = card.child(line);
        }
        card
    }

    fn line(&self, c: Theme, field: &Entity<Input>, glyph: Icon) -> Div {
        row(c).child(icon(glyph, 13., c.dim)).child(grow(field.clone()))
    }

    fn criteria(&self, mut column: Div, c: Theme, cx: &mut Context<Self>) -> Div {
        column = column.child(head(words::READY));
        for (i, field) in self.draft.criteria.iter().enumerate() {
            let what = field.read(cx).text().to_owned();
            let cross = self.cross(("drop", i), &what, cx, move |create, cx| {
                create.draft.criteria.remove(i);
                cx.notify();
            });
            column = column.child(self.line(c, field, Icon::Check).child(cross));
        }
        column = column.child(self.spot("own", self.line(c, &self.draft.own, Icon::Plus)));
        if self.draft.files.is_empty() {
            return column;
        }
        column = column.child(head(words::FILES));
        for (i, file) in self.draft.files.iter().enumerate() {
            let cross = self.cross(("unfile", i), file, cx, move |create, cx| {
                create.draft.files.remove(i);
                cx.notify();
            });
            column = column.child(row(c).child(icon(Icon::Doc, 13., c.dim)).child(grow(file.clone())).child(cross));
        }
        column
    }

    fn parts(&self, mut column: Div, c: Theme, cx: &mut Context<Self>) -> Div {
        if self.draft.parts.is_empty() {
            return column;
        }
        column = column.child(head(words::PARTS));
        for (i, part) in self.draft.parts.iter().enumerate() {
            let after: Vec<_> = part.after.iter().map(|a| (a + 1).to_string()).collect();
            let after = (!after.is_empty()).then(|| words::after(&after.join(", ")));
            let cross =
                self.cross(("drop-part", i), &words::part(i + 1), cx, move |create, cx| create.drop_part(i, cx));
            let top = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_none().text_color(c.dim).child(words::part(i + 1)))
                .child(grow(part.title.clone()).font_weight(FontWeight::SEMIBOLD))
                .children(after.map(|a| div().flex_none().text_color(c.dim).child(a)))
                .child(self.spot(format!("drop-part-{i}"), cross));
            let mut card = div().flex().flex_col().gap(px(6.)).p(px(9.)).rounded(px(radius::BLOCK)).bg(c.tile);
            card = card.child(top).child(part.what.clone());
            for field in &part.criteria {
                card = card.child(self.line(c, field, Icon::Check).bg(c.pop));
            }
            column = column.child(card);
        }
        column
    }

    /// Строка вложения: значок, что это, и выключатель или крестик.
    fn attachment(&self, c: Theme, glyph: Icon, title: String, sub: String, end: impl IntoElement) -> Div {
        let tile = div().flex().flex_none().items_center().justify_center().size(px(30.)).rounded(px(radius::BUTTON));
        let text = div()
            .flex()
            .flex_col()
            .child(div().truncate().child(title))
            .child(div().truncate().text_size(px(size::SMALL)).text_color(c.dim).child(sub));
        let line = div().flex().items_center().gap(px(10.)).py(px(8.)).border_b_1().border_color(c.line);
        line.child(tile.bg(c.tile).child(icon(glyph, 15., c.ink))).child(grow(text)).child(end)
    }

    fn attached(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let bug = self.draft.kind == Kind::Bug;
        let mut list = div().flex().flex_col();
        if let Some(log) = self.draft.form.log.as_ref().filter(|_| bug && self.draft.dropped.is_none()) {
            let create = cx.weak_entity();
            let title = words::last_error(&log.name);
            let toggle = Switch::new("with-log", &self.shared, title.clone(), self.draft.with_log);
            let toggle = toggle.on_change(move |on, _, cx| {
                // Формы уже нет — прикладывать некуда.
                let _ = create.update(cx, |create, cx| {
                    create.draft.with_log = on;
                    cx.notify();
                });
            });
            let sub = words::logged(&log.error, &crate::words::clock(log.at.as_second()));
            list = list.child(self.attachment(c, Icon::Doc, title, sub, toggle));
        }
        let file =
            |path: &std::path::Path| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(path) = &self.draft.dropped {
            let name = file(path);
            let cross = self.cross("undrop", &name, cx, |create, cx| {
                create.draft.dropped = None;
                cx.notify();
            });
            list = list.child(self.attachment(c, Icon::Doc, words::LOG_FILE.into(), name, cross));
        }
        let shot = self.draft.shot.as_deref().map(file);
        if bug || shot.is_some() {
            let create = cx.weak_entity();
            let toggle = Switch::new("with-shot", &self.shared, words::SHOT, shot.is_some());
            let toggle = toggle.on_change(move |on, _, cx| {
                // Формы уже нет — прикладывать некуда.
                let _ = create.update(cx, |create, cx| create.shot(on, cx));
            });
            let sub = shot.unwrap_or_else(|| words::SHOT_HINT.into());
            list = list.child(self.attachment(c, Icon::Image, words::SHOT.into(), sub, toggle));
        }
        if bug {
            let create = cx.weak_entity();
            let toggle = Switch::new("urgent", &self.shared, words::URGENT, self.draft.urgent);
            let toggle = toggle.on_change(move |on, _, cx| {
                // Формы уже нет — помечать нечего.
                let _ = create.update(cx, |create, cx| {
                    create.draft.urgent = on;
                    create.recheck(cx);
                    cx.notify();
                });
            });
            let toggle = self.spot("urgent", toggle);
            list = list.child(self.attachment(c, Icon::Hot, words::URGENT.into(), words::URGENT_HINT.into(), toggle));
        }
        list
    }
}
