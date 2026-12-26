//! Прокручиваемая часть: рисуются только строки, что видны, — задач бывают тысячи.
use crate::parts::{named, reach};
use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, MouseButton, MouseDownEvent, Role, Svg, Transformation, Window,
    div, percentage, point, px,
};

use super::arrange::Line;
use super::row::{ROW, row, sign};
use super::{Tasks, menu, words};
use crate::parts::{Icon, icon};
use crate::theme::{Theme, size};

/// Заголовок раздела с отступом над ним.
const HEAD: f32 = 38.;
/// Сколько точек за краями рисуется про запас.
const SPARE: f32 = 4. * ROW;

fn high(line: &Line) -> f32 {
    match line {
        Line::Head { .. } => HEAD,
        Line::Row(_) => ROW,
    }
}

impl Tasks {
    pub(super) fn table(&mut self, c: Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let state = self.shared.state.read(cx);
        let view = state.view();
        let lines = view.map(|v| self.lines(v, cx)).unwrap_or_default();
        if lines.is_empty() {
            let none = match view {
                None => words::READING,
                Some(v) if v.reading => words::READING,
                Some(_) if !self.find.read(cx).text().trim().is_empty() => words::NOTHING,
                Some(_) => words::NO_TASKS,
            };
            self.drawn.clear();
            let note = div().flex().justify_center().pt(px(40.)).text_color(c.dim).child(none);
            return div().flex_1().min_h_0().child(note).into_any_element();
        }
        let tall: f32 = lines.iter().map(high).sum();
        let seen = f32::from(self.scroll.handle.bounds().size.height);
        // До первого кадра высота неизвестна: больше окна её не бывает.
        let seen = if seen > 0. { seen } else { f32::from(window.viewport_size().height) };
        let gone = (-f32::from(self.scroll.handle.offset().y)).clamp(0., (tall - seen).max(0.));
        let chosen: std::collections::HashSet<&str> = self.picked.chosen.iter().map(String::as_str).collect();
        let is = |line: Option<&Line>| matches!(line, Some(Line::Row(r)) if chosen.contains(r.id.as_str()));
        let (mut top, mut above, mut below) = (0., 0., 0.);
        let (mut shown, mut drawn): (Vec<AnyElement>, Vec<String>) = (Vec::new(), Vec::new());
        for (n, line) in lines.iter().enumerate() {
            let high = high(line);
            if top + high < gone - SPARE {
                above += high;
            } else if top > gone + seen + SPARE {
                below += high;
            } else {
                match line {
                    Line::Head { key, name, mark, count, open } => {
                        let key = key.clone();
                        let fold = cx.listener(move |tasks, _: &ClickEvent, _, cx| tasks.fold(&key, cx));
                        let glyph = mark.map_or(Icon::Group, |mark| sign(mark, c).0);
                        let head = head(glyph, name, *count, *open, c);
                        let head = reach(head.id(("head", n)), Role::Button, name.clone(), c.blue.opacity(0.7));
                        shown.push(head.on_click(fold).into_any_element());
                    }
                    Line::Row(task) => {
                        let on = is(Some(line));
                        let up = on && n > 0 && is(lines.get(n - 1));
                        let down = on && is(lines.get(n + 1));
                        let (id, menued) = (task.id.clone(), (*task).clone());
                        let click = cx.listener(move |tasks, e: &ClickEvent, _, cx| {
                            tasks.click(&id, e.modifiers(), cx);
                            tasks.shared.state.update(cx, |state, cx| state.clicked(&id, e, cx));
                        });
                        let open = cx.listener(move |tasks, e: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            menu::open(tasks, &menued, e.position, window, cx);
                        });
                        drawn.push(task.number.clone());
                        let said = format!("{} {}", task.number, task.title);
                        shown.push(
                            named(row(task, on, up, down, c, window).id(("task", n)), Role::Row, said)
                                .on_click(click)
                                .on_mouse_down(MouseButton::Right, open)
                                .into_any_element(),
                        );
                    }
                }
            }
            top += high;
        }
        self.drawn = drawn;
        let content = div()
            .flex()
            .flex_col()
            .child(div().flex_none().h(px(above)))
            .children(shown)
            .child(div().flex_none().h(px(below + 8.)));
        let area = self.scroll.area("tasks", &c, content);
        div().flex_1().min_h_0().child(area).into_any_element()
    }

    /// Подвигает таблицу, чтобы задача была на виду.
    pub(crate) fn reveal(&mut self, id: &str, cx: &Context<Self>) {
        let Some(view) = self.shared.state.read(cx).view() else { return };
        let mut top = 0.;
        for line in self.lines(view, cx) {
            if matches!(line, Line::Row(row) if row.id == id) {
                let handle = &self.scroll.handle;
                let (seen, at) = (f32::from(handle.bounds().size.height), -f32::from(handle.offset().y));
                let to = at.min(top).max(top + ROW - seen.max(ROW));
                handle.set_offset(point(handle.offset().x, px(-to)));
                return;
            }
            top += high(&line);
        }
    }
}

/// Открытый раздел — та же стрелка, повёрнутая вниз.
fn chevron(open: bool, c: Theme) -> Svg {
    let turn = if open { 0.25 } else { 0. };
    icon(Icon::Right, 13., c.dim).with_transformation(Transformation::rotate(percentage(turn)))
}

fn head(glyph: Icon, name: &str, count: usize, open: bool, c: Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .h(px(HEAD))
        .pt(px(10.))
        .mx(px(14.))
        .px(px(10.))
        .text_size(px(size::FONT))
        .child(chevron(open, c))
        .child(icon(glyph, 14., c.ink))
        .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(name.to_owned()))
        .child(div().flex_none().text_color(c.dim).child(count.to_string()))
}
