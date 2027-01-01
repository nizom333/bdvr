//! «Что делает по расписанию»: дела очереди с выключателем, временем или частотой.
use bdvr::hours::{self, AUTO_START, AWAKE, DIGEST_AT, HOLD_QUESTIONS, HOURS, PLUGGED, PRESENT, Week};
use bdvr::settings::Value;
use gpui::prelude::*;
use gpui::{Context, Div, Entity, Focusable, FontWeight, Role, Subscription, Window, div, px};

use super::when::piece;
use super::{Auto, words};
use crate::parts::{Icon, Input, Switch, Typed, icon, named, reach};
use crate::theme::{Theme, radius, size};

/// Время, в которое приходят итоги, пока своего не написали.
const MORNING: &str = "08:30";
/// Через сколько эпиков ищут и напоминают после включения.
const EVERY: u32 = 3;

/// Поле времени и подписки на него.
pub(super) struct Field {
    input: Entity<Input>,
    _typed: Subscription,
    _left: Subscription,
}

/// Что меняется на месте, кроме выключателя.
enum Detail {
    No,
    Time,
    /// Место расписания в `Seen::every` и само число.
    Every(usize, u32),
}

/// Что сделает выключатель.
enum Flip {
    Keys(Vec<(&'static str, Option<Value>)>),
    Every(usize, u32),
}

struct Chore {
    glyph: Icon,
    title: &'static str,
    said: String,
    on: bool,
    detail: Detail,
    flip: Flip,
}

impl Auto {
    fn chores_list(&self) -> Vec<Chore> {
        let on = |key| self.value(key).on();
        let every = self.seen.as_ref().map_or([0, 0], |s| s.every);
        let chore =
            |glyph, title, said: &str, on, detail, flip| Chore { glyph, title, said: said.into(), on, detail, flip };
        let switched = |glyph, title, said: &str, key| {
            let flip = Flip::Keys(vec![(key, Some(Value::Bool(!on(key))))]);
            chore(glyph, title, said, on(key), Detail::No, flip)
        };
        let scheduled = |glyph, title, at: usize, and: &str| {
            let n = every[at];
            let flip = Flip::Every(at, if n > 0 { 0 } else { EVERY });
            chore(glyph, title, &words::every(n, and), n > 0, Detail::Every(at, n), flip)
        };
        let layers = self.seen.as_ref().map_or(&[][..], |s| &s.layers);
        let never = Week::of(HOURS, layers) == Week::ALWAYS;
        let start = if never { words::START_NEVER } else { words::START_SAID };
        let idle = self.value(PRESENT) == Value::Unset;
        let hold = if idle { words::HOLD_IDLE } else { words::HOLD_SAID };
        let digest = self.value(DIGEST_AT) != Value::Unset;
        let time = (!digest).then(|| Value::Text(MORNING.into()));
        let digest_flip = Flip::Keys(vec![(DIGEST_AT, time)]);
        let clean = ["clean.copies", "clean.branches"];
        let cleans = clean.into_iter().any(on);
        let clean_flip = Flip::Keys(clean.map(|key| (key, Some(Value::Bool(!cleans)))).into());
        vec![
            switched(Icon::Play, words::START, start, AUTO_START),
            chore(Icon::Digest, words::DIGEST, words::DIGEST_SAID, digest, Detail::Time, digest_flip),
            chore(Icon::Clean, words::TIDY_UP, words::TIDY_UP_SAID, cleans, Detail::No, clean_flip),
            scheduled(Icon::Search, words::SEARCH, 0, "до 5 задач"),
            scheduled(Icon::Cube, words::ARCH, 1, "строкой в ленте"),
            switched(Icon::Bell, words::HOLD, hold, HOLD_QUESTIONS),
            switched(Icon::Sun, words::AWAKE, words::AWAKE_SAID, AWAKE),
            switched(Icon::Power, words::PLUGGED, words::PLUGGED_SAID, PLUGGED),
        ]
    }

    /// Поле времени итогов: пока в нём не набирают, в нём записанное.
    fn digest_field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Input> {
        let input = match &self.digest_at {
            Some(field) => field.input.clone(),
            None => {
                let input = cx.new(|cx| Input::new(&self.shared, words::DIGEST_TIME, cx).bare());
                let typed = cx.subscribe(&input, |this: &mut Self, _, event: &Typed, cx| {
                    if *event == Typed::Submit {
                        this.commit_time(cx);
                    }
                });
                let left = cx.on_blur(&input.focus_handle(cx), window, |this, _, cx| this.commit_time(cx));
                self.digest_at = Some(Field { input: input.clone(), _typed: typed, _left: left });
                input
            }
        };
        let now = self.value(DIGEST_AT).text().unwrap_or_default().to_owned();
        if !input.focus_handle(cx).is_focused(window) && input.read(cx).text() != now {
            input.update(cx, |input, cx| input.set_text(now, cx));
        }
        input
    }

    fn commit_time(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.digest_at.as_ref().map(|f| f.input.clone()) else { return };
        let now = self.value(DIGEST_AT).text().unwrap_or_default().to_owned();
        let text = input.read(cx).text().trim().to_owned();
        // Выключенное мышью поле теряет фокус позже: старый текст не должен включить итоги обратно.
        if now.is_empty() || text == now {
            return;
        }
        if !text.is_empty() && hours::clock(&text).is_none() {
            self.error = Some(words::BAD_TIME.into());
            input.update(cx, |input, cx| input.set_text(now, cx));
            return cx.notify();
        }
        let value = (!text.is_empty()).then(|| Value::Text(text.into()));
        self.set_all(words::DIGEST_TIME.into(), vec![(DIGEST_AT, value)], cx);
    }

    pub(super) fn chores(&mut self, c: Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let chores = self.chores_list();
        let columns = match self.room {
            room if room >= 900. => 3,
            room if room >= 600. => 2,
            _ => 1,
        };
        let of = chores.len();
        let mut rows: Vec<Div> = Vec::new();
        for (at, chore) in chores.into_iter().enumerate() {
            let (row, column) = (at / columns, at % columns);
            if column == 0 {
                rows.push(div().flex().gap(px(3.)));
            }
            let sides = (column == 0, column + 1 == columns || at + 1 == of);
            let ends = (row == 0, at + columns >= of);
            let card = self.chore(piece(c, sides, ends), c, at, chore, window, cx);
            if let Some(last) = rows.pop() {
                // Пустые места держат ширину соседей.
                let empty = if at + 1 == of { columns - 1 - column } else { 0 };
                rows.push(last.child(card).children((0..empty).map(|_| div().flex_1().px(px(12.)))));
            }
        }
        let title = named(div().id("auto-schedule"), Role::Heading, words::SCHEDULE).child(words::SCHEDULE);
        let title = title.mt(px(22.)).mb(px(8.)).text_size(px(size::TITLE)).font_weight(FontWeight::SEMIBOLD);
        div().flex().flex_col().child(title).child(div().flex().flex_col().gap(px(3.)).children(rows))
    }

    fn chore(
        &mut self,
        card: Div,
        c: Theme,
        at: usize,
        chore: Chore,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let Chore { glyph, title, said, on, detail, flip } = chore;
        let keys: Vec<_> = match &flip {
            Flip::Keys(all) => all.iter().map(|(key, _)| *key).collect(),
            Flip::Every(..) => Vec::new(),
        };
        let theirs = keys.iter().any(|key| self.by_project(key));
        let can = match &flip {
            Flip::Keys(all) => all.iter().any(|(key, value)| value.as_ref().is_none_or(|v| self.acts(key, v))),
            Flip::Every(..) => true,
        };
        let badge = div().flex_none().size(px(26.)).rounded(px(7.)).bg(c.win).flex().items_center().justify_center();
        let note = || div().text_size(px(size::SMALL)).line_height(px(15.)).text_color(c.dim);
        let label = named(div().id(("auto-chore", at)), Role::Label, format!("{title}. {said}"));
        let text = label.flex_1().min_w_0().flex().flex_col();
        let text = text.child(div().font_weight(FontWeight::MEDIUM).child(title)).child(note().child(said));
        let text = text.children(theirs.then(|| {
            let note = note().child(words::BY_PROJECT);
            named(div().id(("auto-chore-theirs", at)), Role::Label, words::BY_PROJECT).child(note)
        }));
        let detail = match detail {
            Detail::Time if on => {
                let field = self.digest_field(window, cx);
                let chip = div().flex_none().w(px(66.)).h(px(24.)).px(px(14.)).py(px(3.));
                Some(chip.rounded(px(radius::BUTTON_SMALL)).bg(c.tile2).child(field).into_any_element())
            }
            Detail::Every(which, n) if on => {
                let stepper = div().flex().flex_none().items_center().w(px(66.)).rounded(px(radius::BUTTON_SMALL));
                let down = (n > 1).then(|| n - 1);
                let down = self.step(c, (which * 2, Icon::Less), words::fewer(title), which, down, cx);
                let up = self.step(c, (which * 2 + 1, Icon::Plus), words::more(title), which, n.checked_add(1), cx);
                let value = div().flex_1().text_center().font_weight(FontWeight::MEDIUM).child(n.to_string());
                Some(stepper.bg(c.tile2).child(down).child(value).child(up).into_any_element())
            }
            _ => None,
        };
        let mut switch = Switch::new(("auto-chore-switch", at), &self.shared, title, on);
        if can {
            let to = cx.entity();
            switch = switch.on_change(move |next, _, cx| {
                let said = words::flipped(title, next);
                to.update(cx, |this, cx| match &flip {
                    Flip::Keys(all) => this.set_all(said, all.clone(), cx),
                    Flip::Every(which, n) => this.every(*which, said, *n, cx),
                });
            });
        }
        card.flex_1()
            .min_w_0()
            .min_h(px(58.))
            .gap(px(11.))
            .px(px(12.))
            .py(px(8.))
            .child(badge.child(icon(glyph, 15., c.ink)))
            .child(text)
            .children(detail)
            .child(div().when(!can, |d| d.opacity(0.4)).child(switch))
    }

    /// «−» или «+» у частоты; `to` — что запишет, `None` — дальше некуда.
    fn step(
        &self,
        c: Theme,
        (id, glyph): (usize, Icon),
        name: String,
        which: usize,
        to: Option<u32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let title = name.clone();
        let button = reach(div().id(("auto-every", id)), Role::Button, name, c.blue.opacity(0.7));
        let button = button.flex().items_center().justify_center().w(px(22.)).h(px(24.));
        let button = button.rounded(px(radius::BUTTON_SMALL)).child(icon(glyph, 12., c.ink));
        match to {
            None => button.opacity(0.4),
            Some(n) => button.hover(move |d| d.bg(c.hl)).on_click(cx.listener(move |this, _, _, cx| {
                this.every(which, title.clone(), n, cx);
            })),
        }
    }
}
