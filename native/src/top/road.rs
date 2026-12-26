//! Путь выбранной задачи по веткам: чего нет в настройках, того нет в шагах, и блока ветки тоже.
use bdvr::list::Mark;
use bdvr::view::{Row, State, Step, StepName, View};
use gpui::prelude::*;
use gpui::{Animation, AnimationExt, Div, FontWeight, SharedString, Window, canvas, div, px};

use super::words;
use crate::parts::motion::{O, STOP};
use crate::parts::{Icon, Shared, StepTile, draw, icon, tip};
use crate::theme::{Theme, radius, size};

/// Высота блока ветки.
pub(super) const HIGH: f32 = 73.;
/// Уже этого названия шагов короткие, а у подписи ветки меньше отступ.
const SHORT: f32 = 760.;
/// Совсем узко: подписан только нынешний шаг, у ветки из одного шага остаётся значок.
const BARE: f32 = 500.;

/// Первый непройденный шаг, а всё пройдено — последний.
pub(super) fn current(steps: &[Step]) -> usize {
    steps.iter().position(|s| s.state != State::Done).unwrap_or(steps.len().saturating_sub(1))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Branch {
    Task,
    Shared,
    Base,
    Release,
    Live,
}

/// Ветка, на которой идёт шаг; `shared` — у очереди есть общая ветка.
fn branch_of(name: StepName, shared: bool) -> Branch {
    match name {
        StepName::Code | StepName::Check | StepName::Accept => Branch::Task,
        StepName::Merge if !shared => Branch::Base,
        StepName::Merge | StepName::Review | StepName::Run => Branch::Shared,
        StepName::Base => Branch::Base,
        StepName::Release => Branch::Release,
        StepName::Live => Branch::Live,
    }
}

/// Шаги подряд, идущие на одной ветке.
pub(super) fn groups(steps: &[Step], shared: bool) -> Vec<(Branch, std::ops::Range<usize>)> {
    let mut out: Vec<(Branch, std::ops::Range<usize>)> = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let branch = branch_of(step.name, shared);
        match out.last_mut().filter(|(last, _)| *last == branch) {
            Some((_, range)) => range.end = i + 1,
            None => out.push((branch, i..i + 1)),
        }
    }
    out
}

fn name_of(branch: Branch, view: &View) -> (Icon, SharedString) {
    let road = &view.road;
    match branch {
        Branch::Task => (Icon::Branch, words::task_branch().into()),
        Branch::Shared => (Icon::Epic, words::shared_branch(road.epic).into()),
        Branch::Base => (Icon::Branch, road.base.clone().into()),
        Branch::Release => {
            (Icon::Release, words::release(view.version.as_ref().and_then(|v| v.next.as_deref())).into())
        }
        Branch::Live => (Icon::Main, road.live.clone().unwrap_or_default().into()),
    }
}

/// Где идёт шаг: значок ветки и её название.
pub(crate) fn place_of(step: StepName, view: &View) -> (Icon, SharedString) {
    name_of(branch_of(step, view.road.branch.is_some()), view)
}

/// Оранжевая черта перед шагом: тут очередь ждёт человека.
fn stop_mark(i: usize, c: Theme, window: &Window) -> gpui::AnyElement {
    let mark = div().absolute().left(px(-3.5)).top(px(4.)).w(px(4.)).h(px(22.)).rounded(px(2.)).bg(c.you);
    if !window.is_window_active() {
        return mark.into_any_element();
    }
    let grow = Animation::new(STOP).with_easing(|t| O.at(t));
    mark.with_animation(("stop", i), grow, |mark, t| {
        let tall = 22. * (0.3 + 0.7 * t);
        mark.h(px(tall)).top(px(4. + (22. - tall) / 2.))
    })
    .into_any_element()
}

/// Линия пути сквозь клетку: впереди точками, пройденное сплошной.
fn rail(state: State, first: bool, last: bool, c: Theme) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y) + 14.5);
            let wide = f32::from(bounds.size.width);
            let middle = x + wide / 2.;
            let left = if first { middle } else { x - 2. };
            let right = if last { middle } else { x + wide + 2. };
            draw::line(window, &[(left, y), (right, y)], 2., c.dim.opacity(0.45), Some([2., 2.]));
            if state != State::Ahead {
                let to = if state == State::Done { right } else { middle };
                draw::line(window, &[(left, y), (to, y)], 2., c.ink, None);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Всё, что нужно клеткам одного пути.
pub(super) struct Path<'a> {
    pub view: &'a View,
    pub row: &'a Row,
    pub shared: &'a Shared,
    /// Сколько точек есть у пути.
    pub width: f32,
}

impl Path<'_> {
    fn cell(&self, i: usize, c: Theme, window: &Window) -> Div {
        let step = &self.row.steps[i];
        let at = current(&self.row.steps);
        let here = i == at;
        let live = self.view.road.live.is_some();
        let stops = self.view.road.stops.contains(&step.name) || self.row.stops.contains(&step.name);
        let name = words::step(step.name, live);
        let shown = if self.width <= SHORT { words::short(step.name, live) } else { name };
        // Пройденное и нынешнее — цветом того, кто это делал или делает.
        let program = step.state == State::Now && (self.row.program || i > 0);
        let mut said: Vec<SharedString> = vec![name.into(), words::state(step.state).into()];
        if stops {
            said.push(words::STOP_BEFORE.into());
        }
        let tile = StepTile::new(("step", i), c, step.name, step.state, shown)
            .program(program)
            .held(here && self.row.paused.is_some())
            .busy(step.state == State::Now && self.row.mark == Mark::Works && self.row.paused.is_none())
            .bare(self.width <= BARE && !here);
        let cell = div()
            .id(("cell", i))
            .aria_label(said.join(", "))
            .relative()
            .size_full()
            .child(rail(step.state, i == 0, i + 1 == self.row.steps.len(), c))
            .child(tile)
            .children(stops.then(|| stop_mark(i, c, window)));
        div().flex_1().min_w_0().child(tip::hint(cell, &self.shared.tip, said))
    }

    pub(super) fn render(&self, window: &Window) -> Div {
        let c = self.shared.theme(window);
        let at = current(&self.row.steps);
        let groups = groups(&self.row.steps, self.view.road.branch.is_some());
        div().flex().gap(px(3.)).children(groups.into_iter().map(|(branch, range)| {
            let here = range.contains(&at);
            let (glyph, words) = name_of(branch, self.view);
            let ink = if here { c.ink } else { c.dim };
            let alone = range.len() == 1;
            let label = div()
                .flex()
                .items_center()
                .gap(px(5.))
                .h(px(18.))
                .pl(px(if self.width <= SHORT { 6. } else { 11. }))
                .pr_1()
                .text_size(px(size::SMALL))
                .line_height(px(size::SMALL_LINE))
                .when(here, |d| d.font_weight(FontWeight::MEDIUM))
                .child(icon(glyph, 12., ink))
                .when(!(alone && self.width <= BARE), |d| d.child(div().min_w_0().truncate().child(words)));
            div()
                // Ветке из одного шага тесно под её название: ей места чуть больше.
                .flex_basis(px(if alone && self.width <= SHORT && self.width > BARE { 50. } else { 32. }))
                .flex_grow(range.len() as f32)
                .min_w_0()
                .h(px(HIGH))
                .pt(px(4.))
                .rounded(px(if here { radius::BLOCK } else { 4. }))
                .bg(if here { c.tile2 } else { c.tile })
                .text_color(ink)
                .child(label)
                .child(div().flex().children(range.map(|i| self.cell(i, c, window))))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_grouped_by_the_branches_the_project_has() {
        let steps = |names: &[StepName]| -> Vec<Step> {
            let step = |&name| Step { name, state: State::Ahead, from: None, to: None, time: Default::default() };
            names.iter().map(step).collect()
        };
        use StepName as S;
        let full = steps(&[S::Code, S::Check, S::Merge, S::Review, S::Base]);
        assert_eq!(groups(&full, true), [(Branch::Task, 0..2), (Branch::Shared, 2..4), (Branch::Base, 4..5)]);
        // Без общей ветки задача вливается прямо в основную.
        assert_eq!(groups(&steps(&[S::Code, S::Merge]), false), [(Branch::Task, 0..1), (Branch::Base, 1..2)]);
        assert!(groups(&[], true).is_empty());
    }
}
