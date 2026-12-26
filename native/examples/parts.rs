//! Страница образцов: все общие части в светлой и тёмной теме одной картинкой, без окна на экране.
//! `cargo run -p bdvr-native --example parts` — итог в target/native-look/parts.png.

use std::sync::Arc;

use anyhow::Result;
use bdvr::view::{State as Step, StepName};
use bdvr_native::parts::{
    self, Button, Choice, Icon, Input, Item, Place, Scroll, Segmented, Shared, StepTile, Switch, badge, icon, menu,
    progress, segments,
};
use bdvr_native::state::State;
use bdvr_native::theme::radius;
use gpui::prelude::*;
use gpui::{Bounds, Context, Entity, EntityInputHandler, HeadlessAppContext, Window, div, point, px, size};

struct Theme {
    shared: Shared,
    scroll: Scroll,
    /// Пустое, заполненное и в несколько строк с выделенным.
    inputs: [Entity<Input>; 3],
}

struct Page {
    themes: Vec<Theme>,
}

fn row(name: &'static str) -> gpui::Div {
    div().flex().items_center().gap_2().child(div().flex_none().w(px(110.)).child(name))
}

fn sample(i: usize, theme: &Theme, window: &Window) -> impl IntoElement {
    let Theme { shared, scroll, inputs } = theme;
    let c = shared.theme(window);
    let id = |name: &str| gpui::SharedString::from(format!("{name}{i}"));
    let buttons = row("Кнопка")
        .child(Button::new(id("plain"), shared, "Обычная"))
        .child(Button::new(id("main"), shared, "Открыть сессию").primary().icon(Icon::Code))
        .child(Button::new(id("busy"), shared, "Занята").busy(true))
        .child(Button::new(id("off"), shared, "Передать").primary().disabled(true))
        .child(Button::new(id("one"), shared, "").icon(Icon::Search).name("Найти"))
        .child(Button::new(id("small"), shared, "Малая").small())
        .child(Button::new(id("large"), shared, "Большая").large());
    let switches = row("Переключатель")
        .child(Switch::new(id("on"), shared, "Сама", true))
        .child(Switch::new(id("no"), shared, "Сама", false))
        .child(
            Segmented::new(id("seg"), shared, 0)
                .choice("Схема", Some(Icon::Scene))
                .choice("Канбан", Some(Icon::Board))
                .choice("Список", Some(Icon::Line)),
        );
    let tiles = [
        (StepName::Code, Step::Done, "Код"),
        (StepName::Check, Step::Now, "Проверка"),
        (StepName::Accept, Step::Now, "Приёмка"),
        (StepName::Merge, Step::You, "Слияние"),
        (StepName::Review, Step::Ahead, "Ревью"),
    ];
    let steps = row("Плитка шага").children(tiles.into_iter().enumerate().map(|(n, (step, state, words))| {
        let tile = StepTile::new((gpui::ElementId::from(id("tile")), n.to_string()), c, step, state, words);
        div().w(px(84.)).child(tile.program(n == 2).busy(n == 1))
    }));
    let marks = row("Метка")
        .child(badge("3", None, (c.you, c.yout)))
        .child(badge("агент", Some(Icon::Code), (c.blue, c.bluet)))
        .child(badge("программа", None, (c.btn, c.btnt)))
        .child(badge("ждёт", Some(Icon::Wait), (c.tile2, c.dim)));
    let bars =
        row("Отрезки").child(div().w(px(244.)).child(segments([c.ink, c.ink, c.you, c.blue, c.faint, c.hl2, c.hl2])));
    let ways = row("Полоса хода")
        .child(div().w(px(120.)).child(progress(0.42, c.blue, c.hl2)))
        .child(div().w(px(120.)).child(progress(0.8, c.ink, c.hl2)));
    let lines = (1..20).map(|n| div().px_2().py(px(2.)).child(format!("Строка списка {n}")));
    let scrolled =
        row("Прокрутка").child(div().w(px(244.)).h(px(90.)).rounded(px(radius::CARD)).bg(c.side).child(scroll.area(
            id("scroll"),
            &c,
            div().flex().flex_col().children(lines),
        )));
    let icons = div().flex().flex_wrap().gap(px(6.)).children(Icon::ALL.iter().map(|g| icon(*g, 16., c.ink)));
    let field = |input: &Entity<Input>| div().w(px(300.)).child(input.clone());
    let fields = row("Поле ввода").child(field(&inputs[0])).child(field(&inputs[1]));
    let note = row("В строки").child(field(&inputs[2])).child(Choice::new(
        id("choice"),
        shared,
        ["По правилу", "Сама"],
        0,
        |_, _, _| {},
    ));
    div()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(780.))
        .h_full()
        .p_4()
        .bg(c.win)
        .text_color(c.ink)
        .children([buttons, switches, steps, marks, bars, ways, scrolled])
        .child(icons)
        .children([fields, note])
        .child(shared.popups.clone())
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let columns = self.themes.iter().enumerate().map(|(i, theme)| sample(i, theme, window));
        div()
            .size_full()
            .flex()
            .text_size(px(bdvr_native::theme::size::FONT))
            .font_family(".SystemUIFont")
            .children(columns.collect::<Vec<_>>())
    }
}

/// Меню, список выбора, панель и выделенное в поле — открытыми.
fn samples(i: usize, (shared, note): (Shared, Entity<Input>), window: &mut Window, cx: &mut gpui::App) {
    let left = 780. * i as f32;
    note.update(cx, |input, cx| {
        let text = "Покупатель вошёл с телефона и видит корзину, которую собрал на компьютере. Ўзбекча: o‘zbek.";
        input.set_text(text, cx);
        input.set_selected_text_range(11..48, window, cx);
    });
    let items = vec![
        Item::new("Открыть сессию агента").icon(Icon::Term).hint("⌘T"),
        Item::new("Взять следующей").disabled(true).hint("⌥⌘↑"),
        Item::new("Начать заново…").disabled(true),
        Item::new("Убрать из очереди").line().icon(Icon::Trash).hint("⌘⌫"),
    ];
    menu(&shared, Place::At(point(px(left + 16.), px(640.))), items, |_, _, _| {}, window, cx);
    let items = ["По правилу", "Сама", "С остановкой"].into_iter().map(|w| Item::new(w).chosen(w == "Сама")).collect();
    menu(&shared, Place::At(point(px(left + 300.), px(640.))), items, |_, _, _| {}, window, cx);
    let panel = cx.new(|_| Panel(shared.clone()));
    let sheet = Bounds::new(point(px(left + 460.), px(500.)), size(px(300.), px(480.)));
    shared.popups.update(cx, |popups, cx| popups.open(Place::Bottom(sheet), panel, None, window, cx));
}

struct Panel(Shared);

impl Render for Panel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .w(px(260.))
            .p_4()
            .child("Панель с любым содержимым")
            .child(Button::new("panel", &self.0, "Готово").primary())
    }
}

fn main() -> Result<()> {
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(gpui_platform_apple::AppleTextSystem::new()),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let window = cx.open_window(size(px(1560.), px(1000.)), |_, cx| {
        let themes = [false, true].map(|dark| {
            let shared = parts::Shared::new(State::default(), Some(dark), cx);
            let inputs = [
                cx.new(|cx| Input::new(&shared, "Критерий", cx).placeholder("Свой критерий, потом Enter")),
                cx.new(|cx| Input::new(&shared, "Название", cx)),
                cx.new(|cx| Input::new(&shared, "Описание", cx).lines(3, 5)),
            ];
            inputs[1].update(cx, |input, cx| input.set_text("Корзина одна на всех устройствах 👍", cx));
            Theme { shared, scroll: Scroll::default(), inputs }
        });
        cx.new(|_| Page { themes: themes.into() })
    })?;
    cx.update_window(window.into(), |page, window, cx| {
        let Ok(page) = page.downcast::<Page>() else { return };
        for (i, theme) in
            page.read(cx).themes.iter().map(|t| (t.shared.clone(), t.inputs[2].clone())).enumerate().collect::<Vec<_>>()
        {
            samples(i, theme, window, cx);
        }
    })?;
    cx.simulate_window_scale_factor_change(window.into(), 2.);
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })?;
    }
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/native-look/parts.png");
    std::fs::create_dir_all(file.parent().unwrap_or(&file))?;
    cx.capture_screenshot(window.into())?.save(&file)?;
    println!("{}", file.display());
    Ok(())
}
