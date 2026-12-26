//! Значок в строке меню, число в Dock и жизнь без окна. Настоящего значка тесты не ставят: у них своё `Face`.
#![cfg(target_os = "macos")]

mod common;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result};
use bdvr::board::{Board, Demand};
use bdvr::digest::Rule;
use bdvr::engine::{Parked, Queue, Why, Words};
use bdvr::forest::Target;
use bdvr::settings::{self, Origin};
use bdvr::view::{Ask, AskKind, Land};
use bdvr_desk::act::Refusal;
use bdvr_desk::briefs::{Brief, Wait, What};
use bdvr_native::app::{Options, Root};
use bdvr_native::mac::menu::{Deed, Dot, Item, Line, Tray};
use bdvr_native::mac::{self, Face};
use bdvr_native::parts;
use bdvr_native::popped::{self, Reopen};
use common::settings::Home;
use common::{Desk, Screen};
use gpui::prelude::*;
use jiff::Timestamp;

fn ask(options: &[&str]) -> Ask {
    Ask {
        kind: AskKind::Question,
        retry: false,
        since: Some(Timestamp::UNIX_EPOCH),
        title: "Когда возвращать?".into(),
        details: String::new(),
        options: options.iter().map(|&o| o.into()).collect(),
        answers: true,
        stronger: None,
        criterion: None,
        auto: None,
    }
}

fn wait(number: &str, ask: Ask) -> Wait {
    let what = What::Task(Box::new(ask));
    Wait {
        issue: format!("shop-pay.{number}"),
        number: number.into(),
        title: format!("Возврат {number}"),
        sent: false,
        what,
    }
}

fn landing() -> Wait {
    let land = Land {
        id: "shop-pay".into(),
        title: "Оплата картой".into(),
        base: "develop".into(),
        rule: Rule::Ask,
        since: None,
        why: None,
        sent: false,
    };
    let what = What::Land(Box::new(land));
    Wait {
        issue: "shop-pay".into(), number: "shop-pay".into(), title: "Оплата картой".into(), sent: false, what
    }
}

fn brief(path: &str, progress: Option<(usize, usize)>, waits: Vec<Wait>) -> Brief {
    Brief { path: path.into(), running: progress.is_some(), paused: false, progress, waits }
}

/// Три проекта образца `MenuBar`.
fn sample() -> Vec<Brief> {
    vec![
        brief("/work/shop", Some((2, 7)), vec![wait("3", ask(&["Сразу", "После проверки\nНадёжнее"]))]),
        brief("/work/blog", Some((4, 9)), vec![]),
        brief("/work/crm", None, vec![]),
    ]
}

fn tray(briefs: Vec<Brief>) -> Tray {
    let mut tray = Tray::default();
    tray.know(briefs);
    tray
}

fn items(lines: Vec<Line>) -> Vec<Item> {
    let item = |line| match line {
        Line::Item(item) => Some(item),
        Line::Gap => None,
    };
    lines.into_iter().filter_map(item).collect()
}

fn said(lines: Vec<Line>) -> Vec<String> {
    let text = |line| match line {
        Line::Item(Item { name, tail: Some(tail), .. }) => format!("{name} | {tail}"),
        Line::Item(item) => item.name,
        Line::Gap => "—".into(),
    };
    lines.into_iter().map(text).collect()
}

fn deed(tray: &Tray, name: &str) -> Deed {
    let found = items(tray.menu()).into_iter().find(|i| i.name == name);
    found.and_then(|i| i.deed).unwrap_or_else(|| panic!("нет «{name}»: {:?}", said(tray.menu())))
}

#[test]
fn the_menu_asks_with_ready_answers_and_tells_every_project() {
    let tray = tray(sample());
    assert_eq!(tray.waiting(), 1);
    assert_eq!(
        said(tray.menu()),
        [
            "shop: «Возврат 3» спрашивает",
            "Когда возвращать?",
            "Сразу",
            "После проверки",
            "—",
            "shop | ждёт вас · 2 из 7",
            "blog | 4 из 9",
            "crm | нет очереди",
            "—",
            "Поставить на паузу: shop",
            "—",
            "Открыть окно",
            "Завершить bdvr",
        ]
    );
    let dots: Vec<_> = items(tray.menu()).into_iter().filter_map(|i| i.dot).collect();
    assert_eq!(dots, [Dot::You, Dot::Agent, Dot::Idle]);
    let show = Deed::Show { project: "/work/shop".into(), issue: Some("shop-pay.3".into()) };
    assert_eq!(deed(&tray, "Когда возвращать?"), show);
    assert_eq!(deed(&tray, "shop: «Возврат 3» спрашивает"), show);
}

#[test]
fn the_calm_menu_has_only_projects_and_an_empty_one_still_opens_the_window() {
    let mut calm = sample();
    calm[0].waits.clear();
    assert_eq!(tray(calm.clone()).waiting(), 0);
    assert_eq!(said(tray(calm).menu())[0], "shop | 2 из 7");

    let nothing = tray(Vec::new());
    assert_eq!(said(nothing.menu()), ["Поставить на паузу", "—", "Открыть окно", "Завершить bdvr"]);
    assert_eq!(items(nothing.menu())[0].deed, None, "останавливать нечего");
}

#[test]
fn many_waiting_are_named_with_their_project_and_do_not_fill_the_screen() {
    let mut briefs = sample();
    briefs[0].waits.insert(0, landing());
    briefs[0].waits.push(wait("4", ask(&[])));
    briefs[1].waits.push(wait("5", ask(&[])));
    let tray = tray(briefs);
    assert_eq!(tray.waiting(), 4);
    let said = said(tray.menu());
    assert_eq!(said[0], "shop: «Оплата картой» ждёт «Влить»");
    assert!(said.contains(&"Ещё ждут вас: 1".to_owned()), "{said:?}");
    assert!(!said.iter().any(|s| s.contains("Возврат 5")), "{said:?}");

    let alone = self::tray(sample().drain(..1).collect());
    assert_eq!(self::said(alone.menu())[0], "«Возврат 3» спрашивает", "проект один, и спутать не с чем");
}

#[test]
fn an_answer_leaves_once_and_waits_again_only_when_it_was_not_taken() {
    let mut tray = tray(sample());
    let shop = PathBuf::from("/work/shop");
    let Deed::Answer { key, at, .. } = deed(&tray, "После проверки") else { panic!("это ответ") };
    assert!(tray.answer(&shop, &key, at).is_some());
    assert!(tray.answer(&shop, &key, at).is_none(), "второй раз не уходит");
    assert_eq!((tray.waiting(), said(tray.menu())[0].as_str()), (0, "shop | 2 из 7"));
    // Доска ещё не перечитана: вопрос на ней прежний.
    tray.know(sample());
    assert_eq!(tray.waiting(), 0);

    tray.refused(&shop, &key, &Refusal::NoQueue);
    assert_eq!((tray.waiting(), said(tray.menu())[0].as_str()), (1, "Не вышло: очереди нет"));
    // Ответили из окна раньше: спрашивать снова не о чем.
    assert!(tray.answer(&shop, &key, at).is_some());
    tray.refused(&shop, &key, &Refusal::AlreadyTold { issue: "shop-pay.3".into() });
    assert_eq!(tray.waiting(), 0);
}

#[test]
fn an_answer_to_a_question_that_changed_does_not_leave() {
    let mut tray = tray(sample());
    let Deed::Answer { project, key, at } = deed(&tray, "Сразу") else { panic!("это ответ") };
    let mut next = sample();
    next[0].waits = vec![wait("3", Ask { title: "Какой цвет?".into(), ..ask(&["Синий", "Красный"]) })];
    tray.know(next);
    assert!(tray.answer(&project, &key, at).is_none());
    assert_eq!(said(tray.menu())[0], "Не вышло: на этот вопрос уже ответили или он сменился");
    assert_eq!(tray.waiting(), 1);
}

#[test]
fn pause_is_for_the_shown_project_and_else_for_a_running_one() {
    let mut briefs = sample();
    briefs[1].paused = true;
    let mut tray = tray(briefs);
    tray.showing("/work/blog".into());
    assert_eq!(deed(&tray, "Продолжить: blog"), Deed::Pause { project: "/work/blog".into(), on: false });
    tray.showing("/work/crm".into());
    assert_eq!(deed(&tray, "Поставить на паузу: shop"), Deed::Pause { project: "/work/shop".into(), on: true });

    // Очередь одна, и она же в окне: называть её незачем.
    tray.know(sample().into_iter().take(1).collect());
    tray.showing("/work/shop".into());
    assert_eq!(deed(&tray, "Поставить на паузу"), Deed::Pause { project: "/work/shop".into(), on: true });
    // Ждёт «Влить»: продолжает её только согласие.
    tray.know(vec![brief("/work/shop", Some((7, 7)), vec![landing()])]);
    assert!(items(tray.menu()).iter().all(|i| !matches!(i.deed, Some(Deed::Pause { .. }))));
}

#[test]
fn the_dock_menu_marks_the_shown_project_and_offers_the_pause() {
    let mut tray = tray(sample());
    tray.showing("/work/shop".into());
    let ticked: Vec<_> = items(tray.dock()).into_iter().filter(|i| i.on).map(|i| i.name).collect();
    assert_eq!(ticked, ["shop"]);
    let last = said(tray.dock()).pop();
    assert_eq!(last.as_deref(), Some("Поставить на паузу: shop"));
}

type Painted = Rc<RefCell<Vec<(usize, bool, Vec<String>)>>>;
type Logins = Arc<Mutex<Vec<bool>>>;

/// Окно с жизнью вне его: что нарисовал бы значок и что сказали бы системе о входе.
fn alive(home: &Home, person: &str) -> Result<(Desk, Painted, Logins)> {
    let mut desk = Desk::open(Screen::read("Main")?, false, (1440, 900))?;
    let (painted, logins) = (Painted::default(), Logins::default());
    let (paint, login) = (painted.clone(), logins.clone());
    let face = Face {
        paint: Box::new(move |tray, icon, _| paint.borrow_mut().push((tray.waiting(), icon, said(tray.menu())))),
        login: Arc::new(move |on| {
            login.lock().map_err(|e| e.to_string())?.push(on);
            Ok(())
        }),
    };
    let layer = settings::layer(Origin::Person, person).0;
    let (root, shop) = (home.0.clone(), home.place().project);
    desk.update(|cx| {
        parts::wear(&[layer], cx);
        mac::install(root, face, cx);
        mac::showing(shop, cx);
    });
    desk.settle()?;
    Ok((desk, painted, logins))
}

fn last(painted: &Painted) -> Result<(usize, bool, Vec<String>)> {
    painted.borrow().last().cloned().context("значок не рисовали")
}

#[test]
fn an_answer_from_the_menu_reaches_the_board_of_its_project_once() -> Result<()> {
    let home = Home::new("mac-answer", "{}")?;
    let shop = home.place().project;
    let board = Board::open(&home.0.join(".config/bdvr"), &shop)?;
    let mut queue = Queue::new(Target::Project, Timestamp::UNIX_EPOCH);
    let why = Why::Question { text: "Когда возвращать?".into() };
    let since = Timestamp::UNIX_EPOCH;
    queue.parked.push(Parked { issue: "shop-pay.3".into(), session: None, since, why, words: Words::GoOn });
    board.save(&queue)?;

    let (mut desk, painted, _) = alive(&home, "{}")?;
    let waits = vec![wait("3", ask(&["Сразу"]))];
    let brief = Brief { path: shop.clone(), running: true, paused: false, progress: Some((2, 7)), waits };
    desk.update(|cx| mac::know(vec![brief.clone()], cx));
    assert_eq!((last(&painted)?.0, last(&painted)?.1), (1, true));

    let answer = deed(&tray(vec![brief]), "Сразу");
    // Двойное нажатие.
    desk.update(|cx| mac::act(answer.clone(), cx));
    desk.update(|cx| mac::act(answer, cx));
    desk.settle()?;
    let told: Vec<_> = board.demands()?.into_iter().map(|(_, d)| d).collect();
    assert_eq!(told, [Demand::Answer { issue: "shop-pay.3".into(), text: "Сразу".into() }]);
    assert_eq!(last(&painted)?.0, 0);

    // Очередь никто не ведёт: отказ виден в меню.
    desk.update(|cx| mac::act(Deed::Pause { project: shop, on: true }, cx));
    desk.settle()?;
    let first = last(&painted)?.2.into_iter().next().unwrap_or_default();
    assert!(first.starts_with("Не вышло: "), "{first}");
    Ok(())
}

fn mains(desk: &mut Desk) -> usize {
    desk.update(|cx| cx.windows().iter().filter(|w| w.downcast::<Root>().is_some()).count())
}

fn told(desk: &mut Desk) -> bool {
    desk.update(|cx| mac::farewell(cx).is_some())
}

#[test]
fn a_closed_window_is_explained_once_and_comes_back_on_its_project() -> Result<()> {
    let home = Home::new("mac-closed", "{}")?;
    let (mut desk, _, _) = alive(&home, "{}")?;
    let asked = Rc::new(RefCell::new(Vec::new()));
    let seen = asked.clone();
    desk.update(|cx| {
        let reopen: Reopen = Rc::new(move |project, cx| {
            seen.borrow_mut().push(project.to_owned());
            mac::showing(project.to_owned(), cx);
            cx.open_window(Default::default(), |_, cx| cx.new(|cx| Root::new(None, Options::default(), cx)))
        });
        popped::share(Arc::default(), reopen, cx);
    });
    desk.close()?;
    desk.settle()?;
    assert!(told(&mut desk), "сказано, что программа осталась");
    let window = desk.update(|cx| mac::farewell(cx)).context("окна нет")?;
    desk.update(|cx| window.update(cx, |_, window, _| window.remove_window()))?;

    // Просят дважды подряд, открывается одно.
    desk.update(mac::reopen);
    desk.update(mac::reopen);
    desk.settle()?;
    assert_eq!((mains(&mut desk), asked.borrow().as_slice()), (1, [home.place().project].as_slice()));

    let main = desk.update(|cx| cx.windows().into_iter().find_map(|w| w.downcast::<Root>())).context("окна нет")?;
    desk.update(|cx| main.update(cx, |_, window, _| window.remove_window()))?;
    desk.settle()?;
    assert_eq!((mains(&mut desk), told(&mut desk)), (0, false), "второй раз не говорят");
    Ok(())
}

#[test]
fn without_the_icon_nothing_is_said_and_login_changes_only_when_asked() -> Result<()> {
    let home = Home::new("mac-off", "{}")?;
    let (mut desk, painted, logins) = alive(&home, r#"{"window":{"icon":false}}"#)?;
    assert!(!last(&painted)?.1);
    let heard = || logins.lock().map(|all| all.clone()).unwrap_or_default();
    assert_eq!(heard(), [false], "вход в Mac по умолчанию выключен");

    let on = settings::layer(Origin::Person, r#"{"window":{"icon":false,"login":true}}"#).0;
    desk.update(|cx| parts::wear(&[on], cx));
    desk.settle()?;
    assert_eq!(heard(), [false, true]);

    desk.close()?;
    desk.settle()?;
    assert!(!told(&mut desk));
    Ok(())
}
