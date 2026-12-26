//! Доска «Канбан»: нажимаем мышью и клавишами и смотрим, что стало с выбором и очередью. Окно не открывается.
#![cfg(target_os = "macos")]
mod common;

use anyhow::{Context, Result};
use bdvr::board::{Board, Demand};
use bdvr::engine::Queue;
use bdvr::forest::Target;
use bdvr::how::{self, How};
use bdvr::view::View;
use bdvr::{config, settings};
use bdvr_native::state::{Foresee, Pane, Place};
use common::{Desk, Screen};
use gpui::{AppContext as _, Keystroke};
use gpui::{ClipboardItem, MouseButton};
use jiff::Timestamp;

/// Середины карточек в окне 1428 × 866 — с образца макета.
// С настоящей очередью строка под путём короче, и всё под ней стоит выше, чем на образце.
const SIX: (f32, f32) = (338., 286.);
const SEVEN: (f32, f32) = (338., 343.);
const THREE: (f32, f32) = (487., 308.);
const FOUR: (f32, f32) = (487., 415.);
/// Кнопка сессии на карточке задачи 4.
const SESSION: (f32, f32) = (535., 447.);

fn id(number: u8) -> String {
    format!("shop-pay.{number}")
}

/// Доска с настоящей очередью, которая идёт: поручения ей видно на диске.
struct Stand {
    desk: Desk,
    view: View,
    board: Board,
    home: std::path::PathBuf,
    _led: Box<dyn std::any::Any>,
}

impl Stand {
    fn open(name: &str, extent: (u32, u32), change: impl FnOnce(&mut View)) -> Result<Self> {
        let home = std::env::temp_dir().join(format!("bdvr-native-kanban-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let project = home.join("shop");
        std::fs::create_dir_all(&project)?;
        let board = Board::open(&home.join(".config/bdvr"), &project)?;
        board.save(&Queue::new(Target::Project, Timestamp::UNIX_EPOCH))?;
        // Хранилище задач — своё, и его нет: всё, что о них просят, кончается отказом.
        // С beads тест писал бы в настоящую базу из `BEADS_DIR` сессии.
        std::fs::write(home.join(".config/bdvr/config.json"), r#"{"tasks":{"store":"own"}}"#)?;
        let how = How::new(settings::Layer::flags([]), config::layers(&home, &project).0);
        board.put(how::KEY, &how)?;
        let led = Box::new(Board::hold(board.dir()).context("очередь идёт")?);
        let mut screen = Screen::read("Kanban")?;
        change(&mut screen.view);
        let view = screen.view.clone();
        let mut desk = Desk::open(screen, false, extent)?;
        let state = desk.shared()?.state;
        let place = Place { home: home.clone(), project };
        desk.update(|cx| state.update(cx, |state, _| state.moved(std::sync::mpsc::channel().0, place)));
        desk.show(view.clone())?;
        Ok(Self { desk, view, board, home, _led: led })
    }

    fn told(&self) -> Result<Vec<Demand>> {
        Ok(self.board.demands()?.into_iter().map(|(_, d)| d).collect())
    }

    fn order(&mut self) -> Result<Vec<String>> {
        let state = self.desk.shared()?.state;
        Ok(self.desk.update(|cx| state.read(cx).order().to_vec()))
    }

    fn pick(&mut self, number: u8) -> Result<()> {
        let state = self.desk.shared()?.state;
        self.desk.update(|cx| {
            state.update(cx, |state, cx| {
                state.pick(id(number));
                cx.notify();
            })
        });
        self.desk.settle()
    }

    fn picked(&mut self) -> Result<String> {
        Ok(self.desk.picked()?.unwrap_or_default())
    }
}

impl Drop for Stand {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

#[test]
fn alt_arrows_move_the_waiting_card_and_send_the_order() -> Result<()> {
    let mut stand = Stand::open("alt", (1428, 866), |_| {})?;
    stand.pick(7)?;
    stand.desk.key("alt-up")?;
    assert_eq!(stand.order()?, [id(7), id(6)]);
    assert_eq!(stand.told()?, [Demand::Order { issues: vec![id(7), id(6)] }]);

    // Выше первой некуда, а начатую не переставляют.
    stand.desk.key("alt-up")?;
    stand.pick(4)?;
    stand.desk.key("alt-down")?;
    assert_eq!(stand.told()?.len(), 1);

    // Снимок догнал: своего порядка окно больше не держит.
    stand.view.queue.swap(5, 6);
    let view = stand.view.clone();
    stand.desk.show(view)?;
    assert!(stand.order()?.is_empty());
    Ok(())
}

#[test]
fn a_card_is_dragged_and_a_plain_click_only_picks_it() -> Result<()> {
    let mut stand = Stand::open("drag", (1428, 866), |_| {})?;
    stand.desk.click(SEVEN.0, SEVEN.1)?;
    assert_eq!(stand.picked()?, id(7));
    assert_eq!(stand.told()?, []);

    stand.desk.click(THREE.0, THREE.1)?;
    stand.desk.drag(MouseButton::Left, SIX, (0., 80.))?;
    assert_eq!(stand.told()?, [Demand::Order { issues: vec![id(7), id(6)] }]);
    // Перетаскивание — не выбор.
    assert_eq!(stand.picked()?, id(3));

    // Начатую из «Код» мышью не увести.
    stand.desk.drag(MouseButton::Left, FOUR, (-150., -100.))?;
    assert_eq!(stand.told()?.len(), 1);
    Ok(())
}

#[test]
fn a_task_is_not_put_before_the_one_it_waits_for() -> Result<()> {
    let mut stand = Stand::open("blocked", (1428, 866), |view| view.queue[6].waits_for = vec![id(6)])?;
    stand.pick(7)?;
    stand.desk.key("alt-up")?;
    stand.pick(6)?;
    stand.desk.key("alt-down")?;
    stand.desk.drag(MouseButton::Left, SEVEN, (0., -80.))?;
    assert_eq!(stand.told()?, []);
    assert!(stand.order()?.is_empty());
    Ok(())
}

#[test]
fn arrows_walk_the_cards_of_the_board() -> Result<()> {
    let mut stand = Stand::open("arrows", (1428, 866), |_| {})?;
    let mut walked = Vec::new();
    // Со спросившей: вниз по «Коду», в «Проверку», обратно, в «Ждут» и по ней.
    for key in ["down", "right", "right", "left", "left", "down", "down", "up"] {
        stand.desk.key(key)?;
        walked.push(stand.picked()?);
    }
    assert_eq!(walked, [4, 5, 5, 3, 6, 7, 7, 6].map(id));
    Ok(())
}

#[test]
fn the_session_button_and_the_card_menu_copy_the_command() -> Result<()> {
    let mut stand = Stand::open("menu", (1428, 866), |_| {})?;
    let copied = |stand: &mut Stand| -> Result<String> {
        stand.desk.settle()?;
        let text = stand.desk.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
        stand.desk.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(String::new())));
        Ok(text.unwrap_or_default())
    };
    stand.desk.click(SESSION.0, SESSION.1)?;
    assert!(copied(&mut stand)?.contains("cd34"));

    stand.desk.drag(MouseButton::Right, THREE, (0., 0.))?;
    assert_eq!(stand.picked()?, id(3));
    // У спросившей из образца сессии нет: в меню выбирать нечего.
    stand.desk.key("enter")?;
    stand.desk.key("escape")?;
    // Меню ещё закрывается и нажатия забирает себе.
    stand.desk.wait(1000)?;
    assert_eq!(copied(&mut stand)?, "");

    stand.desk.drag(MouseButton::Right, FOUR, (0., 0.))?;
    assert_eq!(stand.picked()?, id(4));
    stand.desk.key("down")?;
    stand.desk.key("enter")?;
    assert!(copied(&mut stand)?.contains("cd34"));
    Ok(())
}

#[test]
fn a_narrow_board_scrolls_sideways_and_a_long_column_down() -> Result<()> {
    let mut narrow = Stand::open("narrow", (720, 866), |_| {})?;
    // До прокрутки под этой точкой колонка «Ждут».
    let point = (210., 312.);
    narrow.desk.scroll((400., 500.), (0., -200.), false)?;
    narrow.desk.click(point.0, point.1)?;
    assert_eq!(narrow.picked()?, id(6), "колесо по высоте доску вбок не двигает");
    narrow.desk.scroll((400., 500.), (-200., 0.), false)?;
    narrow.desk.click(point.0, point.1)?;
    assert_eq!(narrow.picked()?, id(5));

    let mut long = Stand::open("long", (1428, 866), |view| {
        for number in 8..40u8 {
            let mut row = view.queue[5].clone();
            (row.id, row.number) = (id(number), number.to_string());
            view.queue.push(row);
        }
    })?;
    long.desk.scroll((SIX.0, 500.), (0., -400.), false)?;
    long.desk.click(SIX.0, SIX.1)?;
    assert!(![id(3), id(6)].contains(&long.picked()?), "список ждущих прокручен");
    long.desk.click(THREE.0, THREE.1)?;
    assert_eq!(long.picked()?, id(3), "соседняя колонка стоит на месте");
    Ok(())
}

#[test]
fn a_card_that_went_further_travels_from_its_old_place() -> Result<()> {
    let mut stand = Stand::open("fly", (1428, 866), |_| {})?;
    stand.desk.activate()?;
    stand.desk.wait(1000)?;
    let mut moved = stand.view.clone();
    moved.queue[3].step = Some(2);
    stand.desk.show(moved)?;
    stand.pick(6)?;
    // Только что: ещё на старом месте.
    stand.desk.click(FOUR.0, FOUR.1)?;
    assert_eq!(stand.picked()?, id(4));
    stand.pick(6)?;
    stand.desk.wait(700)?;
    stand.desk.click(FOUR.0, FOUR.1)?;
    assert_eq!(stand.picked()?, id(6), "доехала, старое место пусто");
    Ok(())
}

impl Stand {
    fn refused(&mut self) -> Result<Option<String>> {
        let state = self.desk.shared()?.state;
        Ok(self.desk.update(|cx| state.read(cx).refused().map(str::to_owned)))
    }
}

/// Отказ виден под шапкой и тогда, когда панель слева свёрнута: в узком окне её слова нет.
#[test]
fn a_refused_item_of_the_card_menu_is_said_under_the_header() -> Result<()> {
    // Вернуть и отложить: первые два пункта, что можно выбрать.
    for (name, downs) in [("retry", 1), ("defer", 2)] {
        let mut stand = Stand::open(name, (1428, 866), |view| {
            view.queue.iter_mut().filter(|r| r.id == id(6)).for_each(|r| {
                (r.session, r.retry, r.defer) = (None, Some(Timestamp::UNIX_EPOCH), true);
            });
        })?;

        stand.desk.drag(MouseButton::Right, SIX, (0., 0.))?;
        for _ in 0..downs {
            stand.desk.key("down")?;
        }
        stand.desk.key("enter")?;

        assert!(stand.refused()?.is_some(), "{name}");
    }
    Ok(())
}

#[test]
fn a_refused_new_task_of_the_board_is_said_under_the_header() -> Result<()> {
    let mut stand = Stand::open("adding", (1428, 866), |_| {})?;

    stand.desk.click(314., 389.)?;
    stand.desk.type_text("Чек")?;
    stand.desk.key("enter")?;

    assert!(stand.refused()?.is_some());
    Ok(())
}

#[test]
fn a_new_task_of_the_board_is_sent_again_after_an_answer_lost_to_another_project() -> Result<()> {
    let mut stand = Stand::open("switched", (1428, 866), |_| {})?;
    stand.desk.click(314., 389.)?;
    stand.desk.type_text("Чек")?;

    let window = stand.desk.window();
    let enter = Keystroke::parse("enter")?;
    stand.desk.update(|cx| window.update(cx, |_, window, cx| window.dispatch_keystroke(enter, cx)))?;
    let state = stand.desk.shared()?.state;
    let go = |desk: &mut Desk, project: std::path::PathBuf, home: std::path::PathBuf| {
        let place = Place { home, project };
        desk.update(|cx| state.update(cx, |state, _| state.moved(std::sync::mpsc::channel().0, place)));
    };
    go(&mut stand.desk, stand.home.join("blog"), stand.home.clone());
    stand.desk.settle()?;
    go(&mut stand.desk, stand.home.join("shop"), stand.home.clone());
    stand.desk.show(stand.view.clone())?;
    assert!(stand.refused()?.is_none());

    stand.desk.key("enter")?;

    assert!(stand.refused()?.is_some());
    Ok(())
}

/// Задачи доски, в которые можно записать.
fn stored(stand: &Stand) -> Result<()> {
    let shop = stand.home.join("shop");
    anyhow::ensure!(std::process::Command::new("git").args(["init", "-q"]).current_dir(&shop).status()?.success());
    bdvr::store::Store::create(&stand.home.join(".config/bdvr"), &shop, "shop", "t")?;
    Ok(())
}

fn titles(stand: &Stand) -> Result<Vec<String>> {
    let door = bdvr::tasks::Door::of(&stand.home, &stand.home.join("shop"))?;
    Ok(door.list()?.into_iter().map(|i| i.title).collect())
}

#[test]
fn enter_while_time_is_moved_does_not_lock_the_field_of_the_board() -> Result<()> {
    let mut stand = Stand::open("moved", (1428, 866), |_| {})?;
    stored(&stand)?;
    stand.desk.click(314., 389.)?;
    stand.desk.type_text("Чек")?;
    let state = stand.desk.shared()?.state;
    let same: Foresee = |view, _, _| view.clone();
    stand.desk.update(|cx| state.update(cx, |state, _| state.see(Some((Timestamp::UNIX_EPOCH, same)))));
    stand.desk.key("enter")?;
    assert_eq!(titles(&stand)?, Vec::<String>::new());

    stand.desk.update(|cx| state.update(cx, |state, _| state.see(None)));
    stand.desk.key("enter")?;
    assert_eq!(titles(&stand)?, ["Чек"]);
    Ok(())
}

#[test]
fn an_accepted_title_of_the_board_leaves_the_field_and_a_newer_text_stays() -> Result<()> {
    let cases =
        [("sent-here", false, ""), ("sent-away", true, ""), ("more-here", false, " 2"), ("more-away", true, " 2")];
    for (name, away, more) in cases {
        let mut stand = Stand::open(name, (1428, 866), |_| {})?;
        stored(&stand)?;
        stand.desk.click(314., 389.)?;
        stand.desk.type_text("Чек")?;

        let window = stand.desk.window();
        let key = |key: Keystroke| {
            move |cx: &mut gpui::App| {
                cx.update_window(window.into(), |_, window, cx| window.dispatch_keystroke(key, cx))
            }
        };
        stand.desk.update(key(Keystroke::parse("enter")?))?;
        for letter in more.chars() {
            let letter = Keystroke { key: letter.into(), key_char: Some(letter.into()), ..Default::default() };
            stand.desk.update(key(letter))?;
        }
        let state = stand.desk.shared()?.state;
        let go = |desk: &mut Desk, project: &str| {
            let place = Place { home: stand.home.clone(), project: stand.home.join(project) };
            desk.update(|cx| state.update(cx, |state, _| state.moved(std::sync::mpsc::channel().0, place)));
        };
        if away {
            go(&mut stand.desk, "blog");
        }
        stand.desk.settle()?;
        go(&mut stand.desk, "shop");
        stand.desk.show(stand.view.clone())?;

        stand.desk.key("enter")?;

        let newer = format!("Чек{more}");
        let written = if more.is_empty() { vec!["Чек"] } else { vec!["Чек", newer.as_str()] };
        assert_eq!(titles(&stand)?, written, "{name}");
    }
    Ok(())
}

/// Дочитали, а поля, что ждало курсор, на экране нет: клавиши — снова окну.
#[test]
fn keys_work_after_the_board_is_read_and_the_field_has_not_returned() -> Result<()> {
    let mut stand = Stand::open("gone", (1428, 866), |_| {})?;
    stand.desk.click(314., 389.)?;
    stand.desk.type_text("Чек")?;
    let state = stand.desk.shared()?.state;
    let place = Place { home: stand.home.clone(), project: stand.home.join("blog") };
    stand.desk.update(|cx| state.update(cx, |state, _| state.moved(std::sync::mpsc::channel().0, place)));
    stand.desk.settle()?;
    let mut view = stand.view.clone();
    view.queue.clear();
    view.reading = false;
    stand.desk.show(view)?;
    stand.desk.key("cmd-3")?;
    assert_eq!(stand.desk.update(|cx| state.read(cx).pane()), Pane::List);
    Ok(())
}
