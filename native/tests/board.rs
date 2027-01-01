//! Доски «Задач» и «Поправить до очереди»: нажимаем мышью и клавишами и смотрим, что стало.
#![cfg(target_os = "macos")]
mod common;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use bdvr::board::Board;
use bdvr::check::Fix;
use bdvr::engine::Queue;
use bdvr::forest::Target;
use bdvr::how::{self, How};
use bdvr::list::Mark;
use bdvr::store::Edit;
use bdvr::view::{Start, View};
use bdvr::{config, settings};
use bdvr_desk::act::Refusal;
use bdvr_native::state::{Foretell, Room};
use bdvr_native::tasks::Tasks;
use common::{Desk, Real, Screen, real};
use gpui::MouseButton;
use jiff::Timestamp;

/// Места в окне образца `TasksKanban`.
const EPICS: (f32, f32) = (580., 28.);
const GROUPS: (f32, f32) = (650., 28.);
const LATER: (f32, f32) = (1020., 75.);
const TAKE: (f32, f32) = (1165., 149.);
/// Колонки «Состояний», когда «Отложены» и «Сделано» сложены.
const YOURS: f32 = 340.;
const WORKS: f32 = 487.;

fn open() -> Result<Desk> {
    let mut desk = Desk::open(Screen::read("TasksKanban")?, false, (1440, 900))?;
    desk.boards()?;
    Ok(desk)
}

type Columns = Vec<(String, bool, Vec<String>)>;

fn board(desk: &mut Desk) -> Result<Columns> {
    desk.tasks(|tasks, cx| tasks.board(cx))
}

fn column(desk: &mut Desk, name: &str) -> Result<Vec<String>> {
    let found = board(desk)?.into_iter().find(|c| c.0 == name);
    Ok(found.with_context(|| format!("нет колонки {name}"))?.2)
}

fn narrow(desk: &mut Desk) -> Result<Vec<String>> {
    Ok(board(desk)?.into_iter().filter(|c| c.1).map(|c| c.0).collect())
}

fn chosen(desk: &mut Desk) -> Result<Vec<String>> {
    desk.tasks(|tasks, _| tasks.chosen().to_vec())
}

fn said(desk: &mut Desk) -> Result<Option<String>> {
    desk.tasks(|tasks, _| tasks.refused().map(str::to_owned))
}

fn spot(desk: &mut Desk, id: &str) -> Result<(f32, f32)> {
    desk.spot(id)?.with_context(|| format!("{id} не нарисована"))
}

/// Тащит карточку `id` в точку `to`.
fn carry(desk: &mut Desk, id: &str, to: (f32, f32)) -> Result<()> {
    let from = spot(desk, id)?;
    desk.drag(MouseButton::Left, from, (to.0 - from.0, to.1 - from.1))
}

#[test]
fn states_stand_in_columns_and_the_narrow_ones_open_on_a_click() -> Result<()> {
    let mut desk = open()?;
    let names: Vec<String> = board(&mut desk)?.into_iter().map(|c| c.0).collect();
    assert_eq!(names, ["Нужны вы", "В работе", "Делаете вы", "Можно начать", "Ждут других", "Отложены", "Сделано"]);
    assert_eq!(column(&mut desk, "Нужны вы")?, ["pay.3", "find.4"]);
    assert_eq!(narrow(&mut desk)?, ["Отложены", "Сделано"]);
    assert_eq!(column(&mut desk, "Отложены")?, ["60", "61", "62"]);
    desk.click(LATER.0, LATER.1)?;
    assert_eq!(narrow(&mut desk)?, ["Сделано"]);
    let head = spot(&mut desk, "shop-60")?;
    desk.click(head.0, LATER.1)?;
    assert_eq!(narrow(&mut desk)?, ["Отложены", "Сделано"]);
    Ok(())
}

#[test]
fn epics_and_groups_are_columns_too_and_the_rest_one_stays() -> Result<()> {
    let mut desk = open()?;
    for (at, rest) in [(EPICS, "Без эпика"), (GROUPS, "Без группы")] {
        desk.click(at.0, at.1)?;
        let columns = board(&mut desk)?;
        assert!(columns.iter().any(|c| c.0 == rest && !c.1), "{columns:?}");
        assert_eq!(columns.last().map(|c| (c.0.as_str(), c.1)), Some(("Сделано", true)), "{columns:?}");
    }
    Ok(())
}

#[test]
fn arrows_walk_up_down_and_across() -> Result<()> {
    let mut desk = open()?;
    let at = spot(&mut desk, "shop-pay.3")?;
    desk.click(at.0, at.1)?;
    desk.key("down")?;
    assert_eq!(chosen(&mut desk)?, ["shop-find.4"]);
    desk.key("right")?;
    assert_eq!(chosen(&mut desk)?, ["shop-pay.4"]);
    desk.key("left")?;
    desk.key("up")?;
    desk.key("shift-down")?;
    assert_eq!(chosen(&mut desk)?, ["shop-pay.3", "shop-find.4"]);
    Ok(())
}

#[test]
fn the_queued_change_places_by_mouse_and_keys() -> Result<()> {
    let mut desk = open()?;
    let (real, view) = real(&mut desk, "order")?;
    desk.boards()?;
    // Порядок принимает только идущая очередь.
    let (home, project) = (&real.home, real.home.join("shop"));
    let queue = Board::open(&home.join(".config/bdvr"), &project)?;
    queue.save(&Queue::new(Target::Project, Timestamp::UNIX_EPOCH))?;
    let how = How::new(settings::Layer::flags([]), config::layers(home, &project).0);
    queue.put(how::KEY, &how)?;
    let _led = Board::hold(queue.dir()).context("очередь идёт")?;
    // Ждущих — две настоящие задачи, обе ведёт очередь.
    let mut ready = view.sections[0].clone();
    ready.mark = Mark::Ready;
    ready.rows.truncate(2);
    ready.rows.iter_mut().for_each(|r| (r.mark, r.step, r.waits_for) = (Mark::Ready, None, Vec::new()));
    let numbers: Vec<String> = ready.rows.iter().map(|r| r.number.clone()).collect();
    desk.show(View { queue: ready.rows.clone(), sections: vec![ready], done: Vec::new(), ..view })?;
    let turned: Vec<String> = numbers.iter().rev().cloned().collect();
    assert_eq!(column(&mut desk, "Можно начать")?, numbers);
    let (first, second) = (spot(&mut desk, &real.ids[0])?, spot(&mut desk, &real.ids[1])?);
    carry(&mut desk, &real.ids[0], (first.0, second.1 + 10.))?;
    assert_eq!(column(&mut desk, "Можно начать")?, turned, "{:?}", said(&mut desk)?);
    let at = spot(&mut desk, &real.ids[0])?;
    desk.click(at.0, at.1)?;
    desk.key("alt-up")?;
    assert_eq!(column(&mut desk, "Можно начать")?, numbers);
    // То же из меню: `Enter` открывает, первая буква выбирает.
    desk.key("enter")?;
    desk.type_text("Ниже")?;
    desk.key("enter")?;
    assert_eq!(column(&mut desk, "Можно начать")?, turned);
    // Очереди ушли все три перестановки.
    assert_eq!(queue.demands()?.len(), 3);
    Ok(())
}

#[test]
fn a_column_that_takes_nothing_says_why() -> Result<()> {
    let mut desk = open()?;
    let before = board(&mut desk)?;
    for (to, why) in [(WORKS, "В работу задачу берёт очередь"), (YOURS, "очередь о чём-то спросит")]
    {
        carry(&mut desk, "shop-pay.6", (to, 300.))?;
        let said = said(&mut desk)?.unwrap_or_default();
        assert!(said.contains(why), "{said}");
        assert_eq!(board(&mut desk)?, before);
    }
    // Перетащили и отпустили — это не щелчок.
    assert!(chosen(&mut desk)?.is_empty());
    Ok(())
}

#[test]
fn a_drop_on_later_defers_and_on_a_group_joins_it() -> Result<()> {
    let mut desk = open()?;
    let (real, mut view) = real(&mut desk, "drop")?;
    desk.boards()?;
    carry(&mut desk, &real.ids[0], LATER)?;
    let task = |id: &str| -> Result<bdvr::model::Issue> {
        real.door.list()?.into_iter().find(|t| t.id == id).context("задача пропала")
    };
    assert_eq!(task(&real.ids[0])?.status, bdvr::model::Status::Deferred, "{:?}", said(&mut desk)?);
    view.sections[0].rows[0].groups = vec!["search".into()];
    view.sections[0].rows[1].groups.clear();
    desk.show(view)?;
    desk.click(GROUPS.0, GROUPS.1)?;
    // Карточка в колонке группы называется вместе с колонкой.
    let to = spot(&mut desk, &format!("of:search/{}", real.ids[0]))?;
    carry(&mut desk, &real.ids[1], to)?;
    assert!(task(&real.ids[1])?.labels.iter().any(|l| l.contains("search")), "{:?}", task(&real.ids[1])?.labels);
    // То же с клавиатуры: меню карточки под курсором.
    let mut view = Screen::read("TasksKanban")?.view;
    view.sections.truncate(1);
    view.sections[0].rows[0].id.clone_from(&real.ids[0]);
    view.sections[0].rows[0].groups = vec!["api".into()];
    view.sections[0].rows[1].id.clone_from(&real.ids[1]);
    desk.show(view)?;
    let at = spot(&mut desk, &format!("rest/{}", real.ids[1])).or_else(|_| spot(&mut desk, &real.ids[1]))?;
    desk.click(at.0, at.1)?;
    desk.key("enter")?;
    desk.type_text("В группу")?;
    desk.key("enter")?;
    assert!(task(&real.ids[1])?.labels.iter().any(|l| l.contains("api")), "{:?}", task(&real.ids[1])?.labels);
    Ok(())
}

#[test]
fn the_button_under_a_column_writes_a_task_in_one_line() -> Result<()> {
    let mut desk = open()?;
    let (real, _) = real(&mut desk, "add")?;
    desk.boards()?;
    // Образец без ждущих запуска: кнопка стоит сразу под заголовком «Можно начать».
    let view = Screen::read("TasksKanban")?.view;
    desk.show(View { sections: Vec::new(), done: Vec::new(), ..view })?;
    desk.click(ADD_EMPTY.0, ADD_EMPTY.1)?;
    desk.type_text("Третья")?;
    desk.key("enter")?;
    let titles: Vec<String> = real.door.list()?.into_iter().map(|t| t.title).collect();
    assert!(titles.contains(&"Третья".into()), "{titles:?}");
    Ok(())
}

const ADD_EMPTY: (f32, f32) = (640., 110.);

#[test]
fn the_column_on_the_right_lists_what_the_check_found() -> Result<()> {
    let mut desk = open()?;
    let found = desk.tasks(|tasks, _| tasks.fixing().0.map(<[Fix]>::to_vec))?;
    assert_eq!(found.map(|f| f.len()), Some(3));
    desk.click(TAKE.0, TAKE.1)?;
    let offered = desk.tasks(|tasks, _| tasks.proposed("shop-find.4").map(<[String]>::to_vec))?;
    assert_eq!(offered, Some(vec!["Подсказки после второй буквы, не больше 8".to_owned()]));
    // Одна выбранная колонку не уносит, несколько — меняют её на действия над ними.
    let at = spot(&mut desk, "shop-pay.3")?;
    desk.click(at.0, at.1)?;
    desk.click(TAKE.0, TAKE.1)?;
    assert_eq!(chosen(&mut desk)?, ["shop-pay.3"]);
    Ok(())
}

/// Настоящая проверка настоящего хранилища; вместо модели — готовый ответ.
struct Checked(PathBuf, PathBuf);

impl Foretell for Checked {
    fn form(&self) -> bdvr_desk::create::Form {
        unimplemented!("доска форму не открывает")
    }

    fn check(&self, _: &bdvr::compose::Draft) -> bdvr_desk::create::Check {
        unimplemented!("доска форму не открывает")
    }

    fn draft(&self, _: &bdvr::compose::Draft) -> Result<bdvr::compose::Proposal, bdvr_desk::act::Refusal> {
        unimplemented!("доска форму не открывает")
    }

    fn slice(&self, _: &bdvr::compose::Draft) -> Result<Vec<bdvr::compose::Part>, bdvr_desk::act::Refusal> {
        unimplemented!("доска форму не открывает")
    }

    fn start(&self, _: &Target, _: Option<Timestamp>) -> Option<Start> {
        None
    }

    fn propose(&self, issue: &str) -> Result<Vec<String>, Refusal> {
        Ok(vec![format!("Готово: {issue}")])
    }

    fn fixes(&self) -> Result<Vec<Fix>, Refusal> {
        bdvr_desk::fixes::check(&self.0, &self.1)
    }
}

fn checked(desk: &mut Desk, real: &Real, view: View) -> Result<()> {
    let state = desk.shared()?.state;
    let source = Arc::new(Checked(real.home.clone(), real.home.join("shop")));
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.foresee_by(source);
            state.go_to(Room::Tasks);
            cx.notify();
        })
    });
    desk.show(view)
}

#[test]
fn fix_all_proposes_and_taking_writes_the_criteria() -> Result<()> {
    let mut desk = open()?;
    let (real, view) = real(&mut desk, "fixes")?;
    checked(&mut desk, &real, View { edited: 1, ..view })?;
    let found = |desk: &mut Desk| desk.tasks(|t, _| t.fixing().0.unwrap_or_default().len());
    assert_eq!(found(&mut desk)?, 2, "{:?}", desk.tasks(|t, _| t.fixing().2.map(str::to_owned))?);
    // Пока модель пишет, это видно: занятость стоит до ответа.
    let window = desk.window();
    let busy = desk.update(|cx| {
        window.update(cx, |root, _, cx| {
            root.tasks().clone().update(cx, |tasks, cx| {
                tasks.fix_all(cx);
                tasks.fixing().1.map(str::to_owned)
            })
        })
    })?;
    assert_eq!(busy.as_deref(), Some("all"));
    desk.settle()?;
    assert_eq!(desk.tasks(|t, _| t.fixing().1.map(str::to_owned))?, None);
    let id = real.ids[0].clone();
    let written = || -> Result<String> {
        let task = real.door.list()?.into_iter().find(|t| t.id == real.ids[0]).context("задача пропала")?;
        Ok(task.acceptance_criteria)
    };
    // Предложенные сами не записываются.
    assert_eq!(written()?, "");
    desk.update(|cx| {
        window.update(cx, |root, _, cx| root.tasks().clone().update(cx, |tasks, cx| tasks.save(id.clone(), cx)))
    })?;
    desk.settle()?;
    assert!(written()?.contains("Готово:"), "{}", written()?);
    assert_eq!(found(&mut desk)?, 1);
    Ok(())
}

/// Настоящий проект с парой похожих задач и задачей, чей файл пропал.
fn two_findings(desk: &mut Desk, name: &str) -> Result<(Real, String)> {
    let (real, view) = real(desk, name)?;
    let project = real.home.join("shop");
    std::fs::write(project.join("images.js"), "")?;
    std::process::Command::new("git").args(["add", "images.js"]).current_dir(&project).status()?;
    let ready = "- [ ] готово";
    for title in ["Сжать картинки", "Ленивая загрузка"] {
        let id = real.door.add(&Target::Project, title, "## Where to look\n\n- `images.js`")?;
        real.door.edit(&id, &Edit { acceptance: Some(ready), ..Default::default() })?;
    }
    let lost = real.door.add(&Target::Project, "Страница", "## Where to look\n\n- `gone/search.php`")?;
    real.door.edit(&lost, &Edit { acceptance: Some(ready), ..Default::default() })?;
    checked(desk, &real, View { edited: 1, ..view })?;
    Ok((real, lost))
}

#[test]
fn fix_all_writes_one_finding_after_another() -> Result<()> {
    let mut desk = open()?;
    let (real, lost) = two_findings(&mut desk, "all")?;
    let written = |f: &Fix| matches!(f, Fix::Merge { .. } | Fix::Path { .. });
    let left = |desk: &mut Desk| desk.tasks(|t, _| t.fixing().0.unwrap_or_default().to_vec());
    assert_eq!(left(&mut desk)?.iter().filter(|f| written(f)).count(), 2);
    let window = desk.window();
    desk.update(|cx| window.update(cx, |root, _, cx| root.tasks().clone().update(cx, |tasks, cx| tasks.fix_all(cx))))?;
    desk.settle()?;
    let why = desk.tasks(|t, _| t.fixing().2.map(str::to_owned))?;
    assert!(!left(&mut desk)?.iter().any(written), "{:?} {why:?}", left(&mut desk)?);
    assert_eq!(desk.tasks(|t, _| t.fixing().1.map(str::to_owned))?, None);
    let after = real.door.list()?.into_iter().find(|t| t.id == lost).context("задача пропала")?;
    assert!(!after.description.contains("gone/search.php"), "{}", after.description);
    Ok(())
}

#[test]
fn similar_tasks_are_merged_and_a_lost_file_is_repaired() -> Result<()> {
    let mut desk = open()?;
    let (real, lost) = two_findings(&mut desk, "merge")?;
    let kinds = |desk: &mut Desk| -> Result<Vec<Fix>> { desk.tasks(|t, _| t.fixing().0.unwrap_or_default().to_vec()) };
    let found = kinds(&mut desk)?;
    let merge = found.iter().find(|f| matches!(f, Fix::Merge { .. })).with_context(|| format!("{found:?}"))?.clone();
    let path = found.iter().find(|f| matches!(f, Fix::Path { .. })).with_context(|| format!("{found:?}"))?.clone();
    let window = desk.window();
    for fix in [merge, path] {
        desk.update(|cx| {
            window.update(cx, |root, _, cx| root.tasks().clone().update(cx, |tasks, cx| tasks.fix(fix.clone(), cx)))
        })?;
        desk.settle()?;
        let left = kinds(&mut desk)?;
        assert!(!left.contains(&fix), "{left:?} {:?}", desk.tasks(|t, _| t.fixing().2.map(str::to_owned))?);
    }
    let after = real.door.list()?.into_iter().find(|t| t.id == lost).context("задача пропала")?;
    assert!(!after.description.contains("gone/search.php"), "{}", after.description);
    Ok(())
}

#[test]
fn a_task_that_may_be_stale_is_opened_closed_as_a_duplicate_and_kept() -> Result<()> {
    let mut desk = open()?;
    let (real, view) = real(&mut desk, "stale")?;
    let older = real.door.add(&Target::Project, "Лимиты по неделям", "")?;
    // Время записи хранится с точностью до секунды, а «давней» называется ровно одна из пары.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let newer = real.door.add(&Target::Project, "Лимиты по неделям", "")?;
    checked(&mut desk, &real, View { edited: 1, ..view.clone() })?;
    let stale = |desk: &mut Desk| {
        desk.tasks(|t, _| {
            let found = t.fixing().0.unwrap_or_default().iter();
            found
                .filter_map(|f| match f {
                    Fix::Stale { id, signs, .. } => Some((id.clone(), signs.clone())),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
    };
    let before = stale(&mut desk)?;
    let [(id, signs)] = before.as_slice() else { anyhow::bail!("{before:?}") };
    assert_eq!(id, &older);
    let (id, signs) = (id.clone(), signs.clone());
    let status = |id: &str| -> Result<String> {
        let task = real.door.list()?.into_iter().find(|t| t.id == id).context("задача пропала")?;
        Ok(format!("{:?}", task.status))
    };

    // «Исправить всё» такую задачу не трогает.
    press(&mut desk, |tasks, cx| tasks.fix_all(cx))?;
    assert_eq!(status(&older)?, "Open");

    press(&mut desk, |tasks, cx| tasks.open_stale(&id, &signs, cx))?;
    assert_eq!(desk.update(|cx| bdvr_native::popped::windows(cx)).len(), 2);

    press(&mut desk, |tasks, cx| tasks.close_stale(id.clone(), newer.clone(), false, cx))?;
    assert_eq!(status(&older)?, "Closed");
    assert_eq!(stale(&mut desk)?, Vec::new());
    desk.key("cmd-z")?;
    assert_eq!(status(&older)?, "Open");
    // В образце отметка правки задач сама не меняется; настоящий снимок приносит новую.
    checked(&mut desk, &real, View { edited: 2, ..view })?;
    assert_eq!(stale(&mut desk)?, before);

    press(&mut desk, |tasks, cx| tasks.keep_stale(id.clone(), &signs, cx))?;
    assert_eq!(status(&older)?, "Open");
    assert_eq!(stale(&mut desk)?, Vec::new());
    Ok(())
}

/// Кнопка в колонке справа: вызов того, что она делает.
fn press(desk: &mut Desk, act: impl FnOnce(&mut Tasks, &mut gpui::Context<Tasks>)) -> Result<()> {
    let window = desk.window();
    desk.update(|cx| window.update(cx, |root, _, cx| root.tasks().clone().update(cx, act)))?;
    desk.settle()
}
