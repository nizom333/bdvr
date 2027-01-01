//! Вкладка «Мусор»: по видам, с вопросом перед уборкой и с тем, что осталось.
use bdvr::clean::{Entry, Heap, Kind};
use bdvr::words::{clean_freed, space};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, div, px};

use super::parts::{badge, head, tile, two};
use super::{Clean, Done, words};
use crate::parts::{Button, Icon, Switch, icon, named, reach};
use crate::theme::{Theme, radius, size};

fn glyph(kind: Kind) -> Icon {
    match kind {
        Kind::Copies => Icon::Copy,
        Kind::Branches => Icon::Branch,
        Kind::Logs => Icon::Doc,
        Kind::Shots => Icon::Scene,
        Kind::Servers => Icon::Server,
        Kind::Boards => Icon::Board,
    }
}

/// Сколько займёт вид: у серверов базы — память, у веток без копии — только их число.
fn weight(heap: &Heap) -> String {
    match (heap.size, heap.memory, heap.count) {
        (_, _, 0) => "—".into(),
        (0, 0, n) => n.to_string(),
        (0, memory, _) => words::memory(&space(memory)),
        (size, ..) => space(size),
    }
}

impl Clean {
    pub(super) fn junk(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let Some(seen) = &self.seen else { return div() };
        let kinds = &seen.overview.kinds;
        let count: usize = kinds.iter().map(|h| h.count).sum();
        let title = match (count, self.total(), &self.done) {
            (0, _, Some(done)) if done.freed > 0 => words::freed(&space(done.freed)),
            (0, ..) => words::SPOTLESS.into(),
            (n, 0, _) => words::can_remove(n),
            (_, size, _) => words::can_free(&space(size)),
        };
        let all = (count > 0 && self.confirm.is_none()).then(|| {
            let to = cx.entity();
            Button::new("clean-all", &self.shared, words::REMOVE_ALL)
                .track(&self.asker)
                .icon(Icon::Trash)
                .primary()
                .large()
                .busy(self.busy == Some("wipe"))
                .disabled(self.busy.is_some())
                .on_click(move |_, _, cx| {
                    to.update(cx, |this, cx| {
                        this.confirm = this.seen.as_ref().map(|s| s.found.clone());
                        this.done = None;
                        cx.notify();
                    })
                })
        });
        let on = kinds.iter().filter(|h| h.auto).count();
        let rows = kinds.iter().enumerate().map(|(at, heap)| self.heap(c, at, kinds.len(), heap, cx));
        let rows: Vec<Div> = rows.collect();
        let notes = seen.overview.notes.iter().map(|n| div().pb(px(6.)).text_color(c.youtx).child(n.clone()));
        div()
            .flex()
            .flex_col()
            .child(head(&c, Some(title), words::JUNK_SUB).children(all))
            .children(self.confirming(c, cx))
            .children(self.outcome(c))
            .children(notes)
            .child(div().flex().flex_col().gap(px(3.)).children(rows))
            .child(div().pt(px(14.)).font_weight(FontWeight::MEDIUM).child(words::footer(on, kinds.len())))
    }

    /// Вопрос перед уборкой: сколько и чего.
    fn confirming(&self, c: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let items = self.confirm.as_ref()?;
        let kinds = &self.seen.as_ref()?.overview.kinds;
        let parts: Vec<(&str, usize)> = kinds
            .iter()
            .map(|h| (h.title, items.iter().filter(|i| i.kind() == h.kind).map(|i| i.count()).sum()))
            .filter(|(_, n)| *n > 0)
            .collect();
        let size: u64 = items.iter().map(|i| i.size).sum();
        let asked = words::ask(&parts, &if size > 0 { space(size) } else { String::new() });
        let (yes, no) = (cx.entity(), cx.entity());
        let yes = Button::new("clean-yes", &self.shared, words::REMOVE).primary().on_click(move |_, _, cx| {
            yes.update(cx, |this, cx| this.wipe(cx));
        });
        let no = Button::new("clean-no", &self.shared, words::KEEP_ALL).on_click(move |_, window, cx| {
            no.update(cx, |this, cx| {
                this.confirm = None;
                window.focus(&this.asker, cx);
                cx.notify();
            })
        });
        let text = named(div().id("clean-ask"), Role::Alert, asked.clone()).flex_1().min_w(px(240.)).child(asked);
        let strip = div().flex().flex_wrap().items_center().gap(px(8.)).p(px(12.)).mb(px(10.));
        Some(strip.rounded(px(radius::BLOCK)).bg(c.tile2).child(text).child(yes).child(no))
    }

    fn wipe(&mut self, cx: &mut Context<Self>) {
        let Some(items) = self.confirm.take() else { return };
        self.ask(
            "wipe",
            cx,
            move |source| source.wipe(&items),
            |this, removed| {
                let said = clean_freed(removed.count, removed.freed);
                this.done = Some(Done { said, freed: removed.freed, stayed: removed.kept });
            },
        );
    }

    /// Чем кончилась уборка и что осталось.
    fn outcome(&self, c: Theme) -> Option<Div> {
        let done = self.done.as_ref()?;
        let seen = self.seen.as_ref()?;
        let mut stayed = done.stayed.clone();
        for why in seen.overview.kinds.iter().flat_map(|h| &h.kept) {
            if !stayed.contains(why) {
                stayed.push(why.clone());
            }
        }
        let left = (!stayed.is_empty()).then(|| {
            let lines = stayed.into_iter().map(|line| div().text_color(c.dim).child(line));
            div().pt(px(6.)).child(words::STAYED).children(lines)
        });
        let card = div().flex().flex_col().p(px(12.)).mb(px(10.)).rounded(px(radius::BLOCK)).bg(c.tile2);
        let said = named(div().id("clean-done"), Role::Status, done.said.clone()).child(done.said.clone());
        Some(card.child(said).children(left))
    }

    fn heap(&self, c: Theme, at: usize, of: usize, heap: &Heap, cx: &mut Context<Self>) -> Div {
        let kind = heap.kind;
        let open = self.open.contains(&kind);
        let to = cx.entity();
        let fold = reach(div().id(("heap", at)), Role::Button, heap.title, c.blue.opacity(0.7))
            .aria_expanded(open)
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(12.))
            .rounded(px(radius::BUTTON))
            .child(icon(if open { Icon::Chevron } else { Icon::Right }, 12., c.dim))
            .child(badge(&c, glyph(kind)))
            .child(two(&c, heap.title, words::hint(kind, heap.count)))
            .child(div().flex_none().font_weight(FontWeight::MEDIUM).child(weight(heap)))
            .on_click(move |_, _, cx| {
                to.update(cx, |this, cx| {
                    if !this.open.remove(&kind) {
                        this.open.insert(kind);
                    }
                    cx.notify();
                })
            });
        let to = cx.entity();
        let switch = Switch::new(("auto", at), &self.shared, words::auto_name(heap.title), heap.auto).on_change(
            move |on, _, cx| {
                to.update(cx, |this, cx| this.ask("auto", cx, move |source| source.auto(kind, on), |_, ()| {}));
            },
        );
        // В узкой середине подпись уступает место названию: имя переключателя её повторяет.
        let label = (self.room >= 560.).then(|| div().flex_none().text_color(c.dim).child(words::AUTO));
        let row = div().flex().items_center().gap(px(10.)).min_h(px(48.)).px(px(12.)).py(px(4.));
        let row = row.child(fold).children(label).child(switch);
        let list = open.then(|| {
            let entries = heap.items.iter().map(|e| self.entry(c, e));
            let kept = heap.kept.iter().map(|why| div().text_color(c.dim).child(why.clone()));
            div().flex().flex_col().pl(px(36.)).pr(px(14.)).pb(px(10.)).children(entries).children(kept)
        });
        tile(&c, at, of).child(row).children(list)
    }

    fn entry(&self, c: Theme, entry: &Entry) -> Div {
        let file = || entry.path.as_deref().and_then(|p| p.rsplit(['/', '\\']).next()).map(str::to_owned);
        let name = entry.branch.clone().or_else(file).filter(|_| self.room >= 560.);
        // Рядом с именем — где это лежит; целая фраза ядра нужна, когда имени нет или ему нет места.
        let told = match &name {
            Some(_) => entry.path.clone().unwrap_or_default(),
            None => entry.text.clone(),
        };
        let size = if entry.size > 0 { space(entry.size) } else { String::new() };
        let name = name.map(|name| div().w(px(200.)).flex_shrink(1.).min_w_0().truncate().child(name));
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .min_h(px(26.))
            .text_size(px(size::SMALL))
            .children(name)
            .child(div().flex_1().min_w_0().truncate().text_color(c.dim).child(told))
            .child(div().flex_none().child(size))
    }
}
