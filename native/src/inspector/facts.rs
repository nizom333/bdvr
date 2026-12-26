//! Ветка, модель, токены, изменённые файлы и лента задачи.
use crate::parts::reach;
use bdvr::view::{AskKind, By, Card};
use bdvr_desk::act::Act;
use gpui::Role;
use gpui::prelude::*;
use gpui::{ClickEvent, ClipboardItem, Context, Div, FontWeight, div, px};

use super::{Inspector, Seen, words};
use crate::parts::{Button, Choice, Icon, icon, progress};
use crate::theme::size;
use crate::words as say;

// Те же слова принимает `Act::Model`.
const MODELS: [&str; 4] = ["haiku", "sonnet", "opus", "fable"];
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

fn planned(card: &Card) -> String {
    let parts = [card.planned.model.as_deref(), card.planned.effort.as_deref()];
    let chosen = parts.into_iter().flatten().collect::<Vec<_>>().join(", ");
    if chosen.is_empty() { words::BY_SETTINGS.to_owned() } else { chosen }
}

impl Inspector {
    pub(super) fn facts(&mut self, seen: &Seen, cx: &mut Context<Self>) -> Option<Div> {
        let c = seen.c;
        let card = seen.card.as_ref().filter(|_| !seen.asking)?;
        let row = |glyph: Icon, name: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .min_h(px(24.))
                .child(icon(glyph, 14., c.dim))
                .child(div().flex_1().text_color(c.dim).child(name))
        };
        let mut block = div().flex().flex_col().gap(px(4.)).px(px(5.));
        if let Some(changes) = &card.changes {
            let branch = changes.branch.clone();
            block = block.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(icon(Icon::Branch, 14., c.dim))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family("Menlo")
                            .text_size(px(size::SMALL))
                            .child(changes.branch.clone()),
                    )
                    .child(
                        Button::new("copy-branch", &self.shared, "")
                            .icon(Icon::Copy)
                            .name(words::COPY_BRANCH)
                            .small()
                            .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(branch.clone()))),
                    ),
            );
        }
        let model = row(Icon::Robot, words::MODEL);
        block = block.child(if card.started {
            model.child(div().flex_none().child(card.model.clone().unwrap_or_else(|| planned(card))))
        } else {
            // Два коротких списка: все пары разом не помещаются в окно по высоте.
            let now = card.planned.model.as_deref();
            let effort = card.planned.effort.as_deref();
            model
                .child(self.pick_one("model", &MODELS, now, false, cx))
                .child(self.pick_one("effort", &EFFORTS, effort, true, cx))
        });
        if let Some(tokens) = card.tokens {
            let share = if tokens.cap == 0 { 0. } else { (tokens.spent as f32 / tokens.cap as f32).min(1.) };
            block = block
                .child(
                    row(Icon::Time, words::TOKENS)
                        .child(div().flex_none().child(words::spent(tokens.spent, tokens.cap))),
                )
                .child(progress(share, c.blue, c.hl2));
        }
        Some(block)
    }

    /// Список модели или усилия (`effort`). Поручение несёт только выбранное: второе остаётся за правилом.
    fn pick_one(
        &mut self,
        id: &'static str,
        list: &'static [&'static str],
        now: Option<&str>,
        effort: bool,
        cx: &mut Context<Self>,
    ) -> Choice {
        let mut names: Vec<String> = list.iter().map(ToString::to_string).collect();
        let chosen = list.iter().position(|n| Some(*n) == now).unwrap_or_else(|| {
            names.push(words::BY_SETTINGS.to_owned());
            list.len()
        });
        let this = cx.entity();
        Choice::new(id, &self.shared, names, chosen, move |i, _, cx| {
            let Some(picked) = list.get(i).map(ToString::to_string) else { return };
            let (model, effort) = if effort { (None, Some(picked)) } else { (Some(picked), None) };
            this.update(cx, |this, cx| {
                this.tell(id, false, |issue| Act::Model { issue, model, effort }, cx);
            });
        })
    }

    /// Свёрнуто — самый большой файл и сумма строк.
    pub(super) fn changed(&mut self, seen: &Seen, cx: &mut Context<Self>) -> Option<Div> {
        let c = seen.c;
        let changes = seen.card.as_ref()?.changes.as_ref()?;
        let first = changes.files.iter().max_by_key(|f| u64::from(f.added) + u64::from(f.removed))?;
        let open = self.files.as_ref() == Some(&seen.row.id);
        let (added, removed) =
            changes.files.iter().fold((0_u64, 0_u64), |(a, r), f| (a + u64::from(f.added), r + u64::from(f.removed)));
        let id = seen.row.id.clone();
        let name = if open { words::files(changes.files.len()) } else { first.path.clone() };
        let sum = format!("+{added} −{removed}");
        let head = reach(div().id("files"), Role::Button, sum.clone(), c.blue.opacity(0.7))
            .flex()
            .gap(px(8.))
            .cursor_pointer()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(!open, |d| d.font_family("Menlo").text_size(px(size::SMALL)))
                    .child(name),
            )
            .child(div().flex_none().underline().child(sum))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.files = (this.files.as_ref() != Some(&id)).then(|| id.clone());
                cx.notify();
            }));
        let list = open.then(|| {
            div().id("files-list").flex().flex_col().max_h(px(200.)).overflow_y_scroll().children(
                changes.files.iter().enumerate().map(|(i, f)| {
                    let path = f.path.clone();
                    reach(div().id(("changed", i)), Role::Button, f.path.clone(), c.blue.opacity(0.7))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                            this.open_read(Some(path.clone()), e.position(), window, cx);
                        }))
                        .flex()
                        .gap(px(8.))
                        .py(px(2.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_family("Menlo")
                                .text_size(px(size::SMALL))
                                .child(f.path.clone()),
                        )
                        .child(div().flex_none().text_color(c.dim).child(format!("+{} −{}", f.added, f.removed)))
                }),
            )
        });
        // У задачи на остановке «Изменения» уже стоят в карточке.
        let held =
            seen.asking && seen.card.as_ref().is_some_and(|k| k.ask.as_ref().is_some_and(|a| a.kind == AskKind::Held));
        let see = (!held).then(|| {
            div().flex().child(
                Button::new("see", &self.shared, crate::read::words::NAME).icon(Icon::Diff).small().on_click(
                    cx.listener(|this, e: &ClickEvent, window, cx| this.open_read(None, e.position(), window, cx)),
                ),
            )
        });
        Some(div().flex().flex_col().gap(px(4.)).px(px(5.)).child(head).children(list).children(see))
    }

    /// Прижата к низу, пока всё помещается.
    pub(super) fn feed(&self, seen: &Seen) -> Option<Div> {
        let c = seen.c;
        let card = seen.card.as_ref().filter(|k| !k.events.is_empty())?;
        let events = card.events.iter().map(|e| {
            let dot = match e.by {
                By::Program => c.btn,
                By::Agent => c.blue,
                By::You => c.you,
            };
            div()
                .flex()
                .gap(px(8.))
                .py(px(2.))
                .child(div().flex_none().text_color(c.dim).child(say::clock(e.at.as_second())))
                .child(div().flex_none().mt(px(5.)).size(px(8.)).rounded(px(2.5)).bg(dot))
                .child(div().flex_1().min_w_0().line_clamp(2).child(e.text.clone()))
        });
        let head = div()
            .text_size(px(size::SMALL))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c.dim)
            .pb(px(4.))
            .child(words::FEED);
        Some(
            div()
                .mt_auto()
                .flex()
                .flex_col()
                .pt(px(9.))
                .px(px(5.))
                .border_t_1()
                .border_color(c.line)
                .child(head)
                .children(events),
        )
    }
}
