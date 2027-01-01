//! Учебный проект с настоящим git, доской и очередью: общее для тестов инспектора и чтения изменений.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, mpsc};

use bdvr::board::{Board, Demand};
use bdvr::digest;
use bdvr::engine::{Parked, Pause, Queue, Why, Words};
use bdvr::finish::Flaw;
use bdvr::forest::Target;
use bdvr::how::{self, How};
use bdvr::store::Store;
use bdvr::view::AskKind;
use bdvr::{config, settings};
use bdvr_native::app::Live;
use bdvr_native::inspector::Panel;
use bdvr_native::state::Place;
use jiff::Timestamp;

use crate::common::{Desk, Screen};

/// Размер образцов макета: инспектор занимает правые 336 точек.
pub const EXTENT: (u32, u32) = (1428, 866);

pub struct Stand {
    pub home: PathBuf,
    pub project: PathBuf,
    pub board: Board,
}

impl Stand {
    pub fn new(name: &str) -> Self {
        let home = std::env::temp_dir().join(format!("bdvr-native-inspector-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let project = home.join("shop");
        std::fs::create_dir_all(&project).expect("папка проекта");
        let board = Board::open(&home.join(".config/bdvr"), &project).expect("доска");
        Self { home, project, board }
    }

    /// Очередь, в которой задача `issue` ждёт ответа на вопрос.
    pub fn ask(&self, issue: &str) {
        let mut queue = Queue::new(Target::Project, Timestamp::UNIX_EPOCH);
        let why = Why::Question { text: "?".into() };
        let since = Timestamp::UNIX_EPOCH;
        queue.parked.push(Parked { issue: issue.into(), session: None, since, why, words: Words::GoOn });
        self.board.save(&queue).expect("очередь");
    }

    pub fn open(&self, screen: Screen) -> Desk {
        let (wake, woken) = mpsc::channel();
        // Приёмник живёт вместе с тестом: будить есть кого.
        std::mem::forget(woken);
        let place = Place { home: self.home.clone(), project: self.project.clone() };
        let live = Live { wake, alive: Arc::new(()), place, source: None };
        let memory = Some(self.home.join("window"));
        Desk::open_with(screen, false, EXTENT, Some(live), memory).expect("окно")
    }

    pub fn told(&self) -> Vec<Demand> {
        self.board.demands().expect("поручения").into_iter().map(|(_, d)| d).collect()
    }

    pub fn panel(&self) -> Panel {
        Panel::load(Some(self.home.join("native-inspector")))
    }
}

impl Drop for Stand {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

pub fn pick(desk: &mut Desk, id: &str) {
    let state = desk.shared().expect("части").state;
    let id = id.to_owned();
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.pick(id);
            cx.notify();
        })
    });
    desk.settle().expect("кадр");
}

pub fn git(project: &Path, args: &[&str]) {
    let who = ["-c", "user.name=t", "-c", "user.email=t@t"];
    let out = Command::new("git").arg("-C").arg(project).args(who).args(args).output().expect("git");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

pub fn commit(project: &Path, path: &str, text: &str) {
    let at = project.join(path);
    std::fs::create_dir_all(at.parent().expect("папка")).expect("папка");
    std::fs::write(at, text).expect("файл");
    git(project, &["add", "-A"]);
    git(project, &["commit", "-qm", "правка"]);
}

/// Задача `a` стоит перед слиянием: в ветке рискованный файл.
pub fn held(stand: &Stand) -> Screen {
    let (home, project) = (&stand.home, &stand.project);
    let settings = home.join(".config/bdvr");
    std::fs::write(settings.join("config.json"), r#"{"tasks":{"store":"own"}}"#).expect("настройки");
    git(project, &["init", "-q", "-b", "develop"]);
    commit(project, "src/total.rs", "one\n");
    git(project, &["switch", "-q", "-c", "shop-e-integration"]);
    git(project, &["switch", "-q", "-c", "a"]);
    commit(project, "app/auth.rs", "check()\n");
    git(project, &["switch", "-q", "develop"]);
    Store::create(&settings, project, "shop", "t").expect("хранилище");
    let how = How::new(settings::Layer::flags([]), config::layers(home, project).0);
    stand.board.put(how::KEY, &how).expect("настройки очереди");
    let mut queue = Queue::new(Target::Epic("shop-e".into()), Timestamp::UNIX_EPOCH);
    let mark = bdvr_desk::diff::review(home, project, "a").map(|r| r.tip).unwrap_or_default();
    let why = Why::Check { flaw: Flaw::Held { mark, before: bdvr::kinds::Before::Merge }, repeated: false };
    let since = Timestamp::UNIX_EPOCH;
    queue.parked.push(Parked { issue: "a".into(), session: None, since, why, words: Words::GoOn });
    stand.board.save(&queue).expect("очередь");

    let mut screen = Screen::read("Stopped").expect("экран");
    let mut card = screen.cards.remove("shop-pay.4").expect("карточка");
    card.id = "a".into();
    let ask = card.ask.as_mut().expect("вопрос");
    ask.kind = AskKind::Held;
    ask.since = Some(since);
    ask.answers = false;
    ask.retry = true;
    screen.view.queue.iter_mut().filter(|r| r.id == "shop-pay.4").for_each(|r| r.id = "a".into());
    screen.cards.insert("a".into(), card);
    screen
}

/// Эпик `shop-pay` проверен и ждёт «Влить»: в общей ветке рискованный файл.
pub fn landing(stand: &Stand) -> Screen {
    let (home, project) = (&stand.home, &stand.project);
    let settings = home.join(".config/bdvr");
    std::fs::write(settings.join("config.json"), r#"{"tasks":{"store":"own"}}"#).expect("настройки");
    git(project, &["init", "-q", "-b", "develop"]);
    commit(project, "src/total.rs", "one\n");
    git(project, &["switch", "-q", "-c", "shop-pay-integration"]);
    commit(project, "app/auth.rs", "check()\n");
    git(project, &["switch", "-q", "develop"]);
    Store::create(&settings, project, "shop", "t").expect("хранилище");
    let how = How::new(settings::Layer::flags([]), config::layers(home, project).0);
    stand.board.put(how::KEY, &how).expect("настройки очереди");
    let range = (head(project, "develop"), head(project, "shop-pay-integration"));
    let held = digest::Landing { name: "shop-pay".into(), range, rule: digest::Rule::Ask, why: None };
    digest::set_landing(&stand.board, Some(&held)).expect("запись");
    let mut queue = Queue::new(Target::Epic("shop-pay".into()), Timestamp::UNIX_EPOCH);
    queue.pause = Some(Pause::Whole { error: "ждёт".into() });
    stand.board.save(&queue).expect("очередь");
    Screen::read("Land").expect("экран")
}

pub fn head(project: &Path, branch: &str) -> String {
    let out = Command::new("git").arg("-C").arg(project).args(["rev-parse", branch]).output().expect("git");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// Открывает лист на первом непрочитанном, отмечает его и закрывает.
pub fn read_one(desk: &mut Desk) {
    desk.read().expect("лист");
    desk.key("space").expect("«Прочитал»");
    desk.key("escape").expect("закрыть");
    desk.wait(400).expect("лист ушёл");
}
