//! Колонка «Поправить до очереди»: пока ничего не выбрано из нескольких.
use std::path::Path;

use bdvr::check::Fix;
use bdvr::stale::Sign;
use bdvr::view::View;
use gpui::prelude::*;
use gpui::{App, ClickEvent, Context, Div, FontWeight, SharedString, Stateful, Window, div, px};

use super::fixes::{ALL, key_of};
use super::{Tasks, words};
use crate::parts::{Button, Icon, icon};
use crate::theme::{Theme, radius, size};

fn name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

fn title(view: Option<&View>, id: &str) -> String {
    let rows = view.into_iter().flat_map(|v| v.sections.iter().flat_map(|s| &s.rows).chain(&v.done));
    rows.into_iter().find(|r| r.id == id).map_or_else(|| id.to_owned(), |r| r.title.clone())
}

fn dim(c: Theme, text: impl Into<SharedString>) -> Div {
    div().px(px(5.)).text_color(c.dim).child(text.into())
}

impl Tasks {
    pub(super) fn fixes_panel(&mut self, c: Theme, cx: &mut Context<Self>) -> Div {
        let found = self.fixing.found.clone();
        let busy = self.fixing.busy.is_some();
        let none = match &found {
            None => Some(words::CHECKING),
            Some(found) if found.is_empty() => Some(words::NO_FIXES),
            Some(_) => None,
        };
        let cards: Vec<Stateful<Div>> =
            found.iter().flatten().enumerate().map(|(n, fix)| self.fix_card(n, fix, c, cx)).collect();
        let any = found.iter().flatten().any(|f| !matches!(f, Fix::Stale { .. }));
        let all = any.then(|| {
            let tasks = cx.entity();
            let button = Button::new("fix-all", &self.shared, words::FIX_ALL).primary().large().disabled(busy);
            button.on_click(move |_, _, cx| tasks.update(cx, |tasks, cx| tasks.fix_all(cx)))
        });
        let trouble = self.fixing.trouble.clone().map(|why| {
            let said = div().id("fix-refused").aria_label(SharedString::from(why.clone())).child(why);
            div().px(px(5.)).text_color(c.youtx).child(said)
        });
        let content = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(none.map(|none| dim(c, none)))
            .child(div().flex().flex_col().gap(px(6.)).children(cards))
            .children(trouble)
            .children(all);
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(14.))
            .py(px(12.))
            .rounded(px(radius::PANEL))
            .bg(c.side)
            .child(
                div()
                    .text_size(px(size::TITLE))
                    .line_height(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(words::FIXES),
            )
            .child(div().flex_1().min_h_0().child(self.fixes_scroll.area("fixes", &c, content)))
            .child(dim(c, words::HINT).text_size(px(size::SMALL)).line_height(px(size::SMALL_LINE)));
        div().flex_none().h_full().pr(px(crate::inspector::MARGIN)).py(px(crate::inspector::MARGIN)).child(body)
    }

    fn fix_card(&self, n: usize, fix: &Fix, c: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let view = self.shared.state.read(cx).view();
        let key = key_of(fix);
        let busy = self.fixing.busy.as_deref();
        let working = busy.is_some_and(|b| b == key || b == ALL);
        let offered = match fix {
            Fix::Criteria { id } => self.fixing.proposed.get(id).cloned(),
            _ => None,
        };
        let (glyph, head, text, action) = match fix {
            Fix::Criteria { id } => {
                let said = match () {
                    () if offered.is_some() => String::new(),
                    () if working => words::PROPOSING.to_owned(),
                    () => words::WILL_PROPOSE.to_owned(),
                };
                (Icon::Accept, words::no_criteria(&title(view, id)), said, words::TAKE)
            }
            Fix::Merge { keep, other, path } => {
                let head = words::together(&title(view, keep), &title(view, other));
                (Icon::Merge, head, words::together_why(&name(path)), words::MERGE)
            }
            Fix::Path { id, from, to } => {
                let said = match to {
                    Some(to) => words::moved(&name(from), to),
                    None => words::gone(from),
                };
                (Icon::Link, words::lost(&title(view, id)), said, words::REPAIR)
            }
            Fix::Stale { id, signs, .. } => {
                let said = signs.iter().map(bdvr::words::sign).collect::<Vec<_>>().join("; ");
                (Icon::Ask, words::needed(&title(view, id)), said, words::KEEP)
            }
        };
        let small = |id: SharedString, words: &'static str| {
            Button::new(id, &self.shared, words).small().disabled(busy.is_some())
        };
        let below: Div = match (fix, offered) {
            (Fix::Stale { id, signs, deferred }, _) => {
                let other = signs.iter().find_map(Sign::other).map(str::to_owned);
                let open = if other.is_some() { words::OPEN_BOTH } else { words::OPEN_ALIKE };
                let (tasks, of, seen) = (cx.entity(), id.clone(), signs.clone());
                let open = small(format!("open-{n}").into(), open)
                    .on_click(on(tasks, move |tasks, cx| tasks.open_stale(&of, &seen, cx)));
                let close = other.map(|other| {
                    let (tasks, of, deferred) = (cx.entity(), id.clone(), *deferred);
                    small(format!("dup-{n}").into(), words::CLOSE_DUPLICATE).on_click(on(tasks, move |tasks, cx| {
                        tasks.close_stale(of.clone(), other.clone(), deferred, cx);
                    }))
                });
                let (tasks, of, seen) = (cx.entity(), id.clone(), signs.clone());
                let keep = small(format!("keep-{n}").into(), action)
                    .on_click(on(tasks, move |tasks, cx| tasks.keep_stale(of.clone(), &seen, cx)));
                div().flex().flex_wrap().gap(px(6.)).child(open).children(close).child(keep)
            }
            (Fix::Criteria { id }, Some(lines)) => {
                let (tasks, of) = (cx.entity(), id.clone());
                let save = small(format!("save-{n}").into(), words::SAVE).on_click(on(tasks, move |tasks, cx| {
                    tasks.save(of.clone(), cx);
                }));
                let (tasks, of) = (cx.entity(), id.clone());
                let drop = small(format!("drop-{n}").into(), words::DISMISS).on_click(on(tasks, move |tasks, cx| {
                    tasks.dismiss(&of, cx);
                }));
                let lines = lines.into_iter().map(|line| div().child(format!("• {line}")));
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().flex().flex_col().line_height(px(18.)).children(lines))
                    .child(div().flex().gap(px(6.)).child(save).child(drop))
            }
            _ => {
                let (tasks, fix) = (cx.entity(), fix.clone());
                let button = small(format!("fix-{n}").into(), action)
                    .busy(working && busy != Some(ALL))
                    .on_click(on(tasks, move |tasks, cx| tasks.fix(fix.clone(), cx)));
                div().flex().child(button)
            }
        };
        let spoken = format!("{head}. {text}");
        let column = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .child(div().font_weight(FontWeight::MEDIUM).line_height(px(17.)).child(head))
            .when(!text.is_empty(), |d| d.child(div().line_height(px(17.)).text_color(c.dim).child(text)))
            .child(below.pt(px(4.)));
        div()
            .id(("fix", n))
            .aria_label(SharedString::from(spoken))
            .flex()
            .flex_none()
            .gap(px(8.))
            .px(px(12.))
            .py(px(11.))
            .rounded(px(radius::CARD))
            .bg(c.pop)
            .shadow(c.shs())
            .child(div().pt(px(1.)).child(icon(glyph, 15., c.ink)))
            .child(column)
    }
}

fn on(
    tasks: gpui::Entity<Tasks>,
    act: impl Fn(&mut Tasks, &mut Context<Tasks>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, _, cx| tasks.update(cx, |tasks, cx| act(tasks, cx))
}
