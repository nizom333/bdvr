//! Чтение изменений перед слиянием: лист поверх окна, «Прочитал» и «Влить» прочитанного коммита.

mod common;
mod stand;

use bdvr::board::Demand;
use bdvr::store::{Id, New};
use bdvr::tasks::{Door, Kind};
use common::{Desk, Screen};
use stand::{Stand, commit, git, held, landing, pick};

/// «Влить» внизу листа: он 960×660 посередине окна макета.
const LAND: (f32, f32) = (1150., 737.);

fn is_open(desk: &mut Desk) -> bool {
    let popups = desk.shared().expect("части").popups;
    desk.update(|cx| popups.read(cx).is_open())
}

/// Кто из файлов ветки `a` отмечен прочитанным: так это видит и очередь.
fn read(stand: &Stand, issue: &str) -> Vec<(String, bool)> {
    let review = bdvr_desk::diff::review(&stand.home, &stand.project, issue).expect("разница");
    review.files.into_iter().map(|f| (f.path, f.read)).collect()
}

fn marked(stand: &Stand, issue: &str) -> Vec<String> {
    read(stand, issue).into_iter().filter(|f| f.1).map(|f| f.0).collect()
}

/// Задача `a` на остановке, в ветке два файла, что читать самому.
fn two_places(stand: &Stand) -> Screen {
    let screen = held(stand);
    git(&stand.project, &["switch", "-q", "a"]);
    commit(&stand.project, "app/auth/token.rs", "deny()\n");
    git(&stand.project, &["switch", "-q", "develop"]);
    screen
}

/// Пути мест в том порядке, как их отдаёт разница.
fn places(stand: &Stand) -> Vec<String> {
    read(stand, "a").into_iter().map(|f| f.0).collect()
}

fn opened(stand: &Stand, screen: Screen) -> Desk {
    let mut desk = stand.open(screen);
    pick(&mut desk, "a");
    desk.read().expect("лист");
    desk
}

#[test]
fn space_marks_the_file_goes_to_the_next_and_land_waits_for_all_of_them() {
    let stand = Stand::new("sheet-space");
    let _lead = stand.board.lock().expect("замок");
    let mut desk = opened(&stand, two_places(&stand));
    let paths = places(&stand);

    desk.key("space").expect("«Прочитал»");
    assert_eq!(marked(&stand, "a"), [paths[0].clone()]);
    desk.click(LAND.0, LAND.1).expect("«Влить»");
    assert_eq!(stand.told(), [], "одно место не прочитано");

    desk.key("space").expect("«Прочитал» у следующего");
    assert_eq!(marked(&stand, "a"), paths);
    desk.click(LAND.0, LAND.1).expect("«Влить»");

    assert_eq!(stand.told(), [Demand::Retry { issue: "a".into() }]);
}

#[test]
fn arrows_walk_the_files_and_escape_gives_the_keys_back() {
    let stand = Stand::new("sheet-arrows");
    let _lead = stand.board.lock().expect("замок");
    let mut desk = opened(&stand, two_places(&stand));
    let paths = places(&stand);

    desk.key("down").expect("вниз");
    desk.key("space").expect("«Прочитал»");
    assert_eq!(marked(&stand, "a"), [paths[1].clone()]);

    desk.key("escape").expect("закрыть");
    desk.wait(400).expect("лист ушёл");
    assert!(!is_open(&mut desk));
    let window = desk.window();
    let back = desk.update(|cx| window.update(cx, |root, window, _| root.focus().is_focused(window)));
    assert!(back.expect("окно"), "клавиши вернулись тому, у кого лист их взял");
}

#[test]
fn a_click_on_a_place_in_the_inspector_opens_the_sheet_on_that_file() {
    let stand = Stand::new("sheet-place");
    let _lead = stand.board.lock().expect("замок");
    let mut desk = stand.open(two_places(&stand));
    pick(&mut desk, "a");
    let paths = places(&stand);

    // Вторая строка списка мест.
    desk.click(1256., 314.).expect("файл в инспекторе");
    desk.wait(400).expect("лист вырос");
    desk.key("space").expect("«Прочитал»");

    assert_eq!(marked(&stand, "a"), [paths[1].clone()]);
}

#[test]
fn the_changes_button_opens_the_sheet_and_another_task_closes_it() {
    let stand = Stand::new("sheet-button");
    let mut desk = stand.open(held(&stand));
    pick(&mut desk, "a");

    desk.click(1172., 358.).expect("«Изменения»");
    desk.wait(400).expect("лист вырос");
    assert!(is_open(&mut desk));

    pick(&mut desk, "shop-pay.3");
    desk.wait(400).expect("лист ушёл");
    assert!(!is_open(&mut desk), "лист был о прежней задаче");
}

#[test]
fn a_moved_branch_refuses_the_merge_from_the_sheet_and_is_read_again() {
    let stand = Stand::new("sheet-moved");
    let _lead = stand.board.lock().expect("замок");
    let mut desk = opened(&stand, held(&stand));
    desk.key("space").expect("«Прочитал»");

    git(&stand.project, &["switch", "-q", "a"]);
    commit(&stand.project, "app/auth/token.rs", "deny()\n");
    git(&stand.project, &["switch", "-q", "develop"]);
    desk.click(LAND.0, LAND.1).expect("«Влить»: отказ");
    assert_eq!(stand.told(), [], "ушёл бы коммит, которого человек не видел");
    assert!(is_open(&mut desk));

    desk.key("down").expect("к новому файлу");
    desk.key("space").expect("«Прочитал»");
    desk.click(LAND.0, LAND.1).expect("«Влить»");

    assert_eq!(stand.told(), [Demand::Retry { issue: "a".into() }]);
}

#[test]
fn the_sheet_of_an_epic_lands_it() {
    let stand = Stand::new("sheet-epic");
    let _lead = stand.board.lock().expect("замок");
    let mut desk = stand.open(landing(&stand));
    pick(&mut desk, "shop-pay");
    desk.read().expect("лист");

    desk.key("space").expect("«Прочитал»");
    desk.click(LAND.0, LAND.1).expect("«Влить»");

    assert!(matches!(stand.told()[..], [Demand::Resume { .. }]), "{:?}", stand.told());
}

#[test]
fn a_file_of_ten_thousand_lines_scrolls_to_its_end() {
    let stand = Stand::new("sheet-long");
    let screen = held(&stand);
    git(&stand.project, &["switch", "-q", "a"]);
    let text: String = (1..=10_000).map(|n| format!("check({n});\n")).collect();
    commit(&stand.project, "app/auth.rs", &text);
    git(&stand.project, &["switch", "-q", "develop"]);
    let mut desk = opened(&stand, screen);
    let top = desk.picture().expect("снимок");
    let drawn = desk.frames.len();

    desk.scroll((700., 400.), (0., -1_000_000.), false).expect("колесо");

    assert_ne!(desk.picture().expect("снимок"), top);
    let slowest = desk.frames[drawn..].iter().map(|f| f.took).max().expect("кадры");
    println!("самый долгий кадр: {slowest:?}");
}

#[test]
fn a_remark_returns_the_epic_with_the_commit_that_was_read() {
    let stand = Stand::new("sheet-remark");
    let _lead = stand.board.lock().expect("замок");
    let screen = landing(&stand);
    let tasks = Door::named(Kind::Own, &stand.home, &stand.project);
    let epic =
        New { id: Id::Named("pay"), title: "Оплата картой", acceptance: "готово", ..New::default() };
    tasks.create(&epic).expect("эпик");
    let mut desk = stand.open(screen);
    pick(&mut desk, "shop-pay");

    desk.click(1200., 250.).expect("поле замечания");
    desk.type_text("fix").expect("замечание");
    desk.key("enter").expect("передать");

    assert!(matches!(stand.told()[..], [Demand::Resume { .. }]), "очередь берётся за доделку: {:?}", stand.told());
    let tasks = Door::named(Kind::Own, &stand.home, &stand.project);
    let made = format!("{:?}", tasks.list().expect("список").iter().map(|i| &i.title).collect::<Vec<_>>());
    assert!(made.contains("fix"), "{made}");
}

#[test]
fn lines_of_a_moved_branch_are_marked_only_after_the_changes_are_read_again() {
    let stand = Stand::new("sheet-stale");
    let _lead = stand.board.lock().expect("замок");
    let mut desk = opened(&stand, two_places(&stand));
    let second = places(&stand)[1].clone();
    git(&stand.project, &["switch", "-q", "a"]);
    commit(&stand.project, &second, "allow()\n");
    git(&stand.project, &["switch", "-q", "develop"]);

    // Строки второго файла придут уже с нового коммита.
    desk.key("down").expect("вниз");
    desk.key("space").expect("«Прочитал»");

    assert_eq!(marked(&stand, "a"), [second], "отмечен тот код, что на экране");
}

#[test]
fn keys_stay_with_the_sheet_after_its_pressed_button_is_gone() {
    let stand = Stand::new("sheet-keys");
    let _lead = stand.board.lock().expect("замок");
    let mut desk = opened(&stand, two_places(&stand));
    let paths = places(&stand);

    // Tab до «Прочитал»: «Закрыть», «Открыть в редакторе», если он найден, и две строки файлов перед ним.
    let editor = bdvr_desk::diff::review(&stand.home, &stand.project, "a").expect("разница").editor.is_some();
    for _ in 0..4 + usize::from(editor) {
        desk.key("tab").expect("Tab");
    }
    desk.key("enter").expect("«Прочитал» с клавиатуры");
    desk.key_up("enter").expect("нажата на отпускании");
    assert_eq!(marked(&stand, "a"), [paths[0].clone()]);

    desk.key("down").expect("к следующему файлу");
    desk.key("space").expect("«Прочитал»");
    assert_eq!(marked(&stand, "a"), paths);

    desk.key("escape").expect("закрыть");
    desk.wait(400).expect("лист ушёл");
    assert!(!is_open(&mut desk));
}
