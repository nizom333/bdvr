//! Следит за выбранным проектом и отдаёт странице снимок, только когда есть что сказать.
//! Проект читается один раз на все окна, что его показывают.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use bdvr::board::Board;
use bdvr::view::{Changes, View, changes, into_branch, released_at, released_version};
use bdvr::watch::{self, BoardWatch, WorldWatch};
use jiff::Timestamp;

/// Экран в терминале читает доску каждую секунду, а окну это стоит 3% ядра в покое вместо 2%
/// (замер `window-cost.sh` 25.12.2026).
const BOARD_EVERY: Duration = Duration::from_secs(2);
/// Задачи и сессии `WorldWatch` читает по своим срокам, это шаг проверки этих сроков.
const WORLD_EVERY: Duration = Duration::from_millis(500);
/// `git diff` выбранной задачи.
const CHANGES_EVERY: Duration = Duration::from_secs(10);

/// Что прервало ожидание.
pub enum Wake {
    /// Смотрят другую задачу: хватит того, что уже прочитано.
    Look(String),
    /// Доску меняли в этот миг: чтение, начатое раньше, устарело.
    Reread(Instant),
    /// Дочитался `git diff`: он уйдёт следующим снимком.
    Diffed,
}

/// Запас к сроку: поток, проснувшийся чуть раньше своего же чтения, не должен ждать ещё срок.
const SLACK: Duration = Duration::from_millis(200);

/// Прочитанное о проекте, общее для его окон.
pub struct Source {
    shot: watch::Shared,
    /// И когда доску читали в последний раз.
    board: Mutex<(BoardWatch, Option<Instant>)>,
    world: Mutex<WorldWatch>,
}

impl Source {
    fn new(home: &Path, project: &Path) -> Result<Self> {
        let root = home.join(".config/bdvr");
        Ok(Self {
            shot: watch::shot(project),
            board: Mutex::new((BoardWatch::new(home, project, &root)?, None)),
            world: Mutex::new(WorldWatch::new(home, project, &root)?),
        })
    }

    /// Читает доску, если последнее чтение начато раньше `since`; `true` — читал.
    fn board(&self, since: Instant) -> bool {
        let mut board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let (watch, at) = &mut *board;
        if at.is_some_and(|at| at >= since) {
            return false;
        }
        *at = Some(Instant::now());
        watch.step(&self.shot);
        true
    }

    /// Уже читает другое окно — ждать незачем.
    fn world(&self) {
        if let Ok(mut world) = self.world.try_lock() {
            world.step(&self.shot);
        }
    }
}

/// Открытые проекты: живут, пока их показывает хотя бы одно окно.
#[derive(Default)]
pub struct Sources(Mutex<HashMap<PathBuf, Weak<Source>>>);

impl Sources {
    pub fn of(&self, home: &Path, project: &Path) -> Result<Arc<Source>> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(source) = all.get(project).and_then(Weak::upgrade) {
            return Ok(source);
        }
        let source = Arc::new(Source::new(home, project)?);
        all.retain(|_, kept| kept.strong_count() > 0);
        all.insert(project.to_owned(), Arc::downgrade(&source));
        Ok(source)
    }
}

/// Что страница уже знает.
#[derive(Default)]
struct Feed {
    sent: Option<View>,
}

impl Feed {
    /// Невидимое окно ничего не читает; тот же снимок второй раз не уходит.
    fn turn(&mut self, visible: bool, read: impl FnOnce() -> View) -> Option<View> {
        if !visible {
            return None;
        }
        let view = read();
        if self.sent.as_ref() == Some(&view) {
            return None;
        }
        self.sent = Some(view.clone());
        Some(view)
    }
}

/// Задача и что прочитал о ней `git diff`.
type Read = (String, Option<Changes>);

/// `git diff` показанных задач. Читается своим потоком: карточка выбранной задачи его не ждёт.
struct Diffs {
    known: HashMap<String, Diff>,
    read: (Sender<Read>, Receiver<Read>),
}

#[derive(Default)]
struct Diff {
    reading: bool,
    at: Option<Instant>,
    changes: Option<Changes>,
}

impl Default for Diffs {
    fn default() -> Self {
        Self { known: HashMap::new(), read: mpsc::channel() }
    }
}

impl Diffs {
    /// Прочитанное о задаче `id` раньше; устаревшее читается заново, и о конце говорит `wake`.
    fn of(
        &mut self,
        id: &str,
        wake: &Sender<Wake>,
        read: impl FnOnce() -> Option<Changes> + Send + 'static,
    ) -> Option<Changes> {
        for (id, changes) in self.read.1.try_iter() {
            self.known.insert(id, Diff { reading: false, at: Some(Instant::now()), changes });
        }
        let diff = self.known.entry(id.to_owned()).or_default();
        if !diff.reading && diff.at.is_none_or(|at| at.elapsed() >= CHANGES_EVERY) {
            diff.reading = true;
            let (id, done, wake) = (id.to_owned(), self.read.0.clone(), wake.clone());
            thread::spawn(move || {
                // Окно уже закрыто — ответ никому не нужен.
                let _ = done.send((id, read()));
                let _ = wake.send(Wake::Diffed);
            });
        }
        diff.changes.clone()
    }
}

/// Следит за проектом для одного окна в двух потоках, пока жив `alive`.
pub fn follow(
    sources: &Sources,
    home: &Path,
    project: &Path,
    alive: &Arc<()>,
    visible: impl Fn() -> bool + Clone + Send + 'static,
    send: impl Fn(View) + Send + 'static,
) -> Result<(Sender<Wake>, watch::Shared)> {
    let root = home.join(".config/bdvr");
    let source = sources.of(home, project)?;
    let (seen, alive, shown) = (Arc::clone(&source), Arc::downgrade(alive), visible.clone());
    let kept = Arc::clone(&source.shot);
    let same = Weak::clone(&alive);
    let (wake, woken) = mpsc::channel();
    let dir = Board::place(&root, project);
    let diffed = wake.clone();
    let project = project.to_owned();
    thread::spawn(move || {
        let mut feed = Feed::default();
        // Новое окно берёт уже прочитанное, если оно свежее.
        let (mut looked, mut since) = (String::new(), Some(Instant::now() - BOARD_EVERY));
        // Ветку и изменения читает git: о той же задаче — не чаще раза в `CHANGES_EVERY`.
        let mut diffs = Diffs::default();
        let mut released: Option<(Instant, Option<Timestamp>, Option<String>)> = None;
        while alive.strong_count() > 0 {
            let read = || {
                if let Some(since) = since {
                    source.board(since);
                }
                // Не прочиталось — карточка скажет об ответе на следующем шаге.
                let demands = Board::peek(&dir).map(|p| p.demands).unwrap_or_default();
                let (shot, now) = (watch::see(&source.shot), Timestamp::now());
                let mut view = View::of(&shot, now).at(&project).about(&shot, &looked, &demands);
                if let Some(live) = &view.road.live {
                    if released.as_ref().is_none_or(|(at, ..)| at.elapsed() >= CHANGES_EVERY) {
                        let (at, tag) = (released_at(&project, live), released_version(&project, live));
                        released = Some((Instant::now(), at, tag));
                    }
                    let (at, tag) = released.as_ref().map(|(_, at, tag)| (*at, tag.clone())).unwrap_or_default();
                    view = view.unreleased(&shot, at).version(tag);
                }
                if let Some(card) = &mut view.card {
                    let (into, project, id) = (into_branch(&shot), project.clone(), card.id.clone());
                    card.changes = diffs.of(&card.id, &diffed, move || changes(&project, &into?, &id));
                }
                view
            };
            if let Some(view) = feed.turn(visible(), read) {
                send(view);
            }
            match woken.recv_timeout(BOARD_EVERY) {
                Ok(Wake::Look(id)) => (looked, since) = (id, None),
                Ok(Wake::Reread(changed)) => since = Some(changed),
                Ok(Wake::Diffed) => since = None,
                Err(RecvTimeoutError::Timeout) => since = Some(Instant::now() - (BOARD_EVERY - SLACK)),
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    // Свой поток: ответы `claude` и задач ждут секунды.
    thread::spawn(move || {
        while same.strong_count() > 0 {
            if shown() {
                seen.world();
            }
            thread::sleep(WORLD_EVERY);
        }
    });
    Ok((wake, kept))
}

#[cfg(test)]
mod tests {
    use bdvr::screen::Shot;

    use super::*;

    fn view(project: &str) -> View {
        View::of(&Shot { project: project.into(), ..Shot::default() }, Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn an_unchanged_board_sends_nothing() {
        let mut feed = Feed::default();

        assert_eq!(feed.turn(true, || view("shop")), Some(view("shop")));
        assert_eq!(feed.turn(true, || view("shop")), None);
        assert_eq!(feed.turn(true, || view("bank")), Some(view("bank")));
    }

    #[test]
    fn a_hidden_window_reads_nothing_and_is_fresh_on_return() {
        let mut feed = Feed::default();
        feed.turn(true, || view("shop"));

        assert_eq!(feed.turn(false, || panic!("доску перечитали")), None);
        assert_eq!(feed.turn(true, || view("bank")), Some(view("bank")));
    }

    #[test]
    fn a_card_does_not_wait_for_git_diff() {
        let (mut diffs, (wake, woken)) = (Diffs::default(), mpsc::channel());
        let (finish, git) = mpsc::channel::<()>();
        let found = Changes { branch: "shop.1".into(), files: Vec::new() };
        let (read, wait) = (found.clone(), Duration::from_secs(5));

        let first = diffs.of("shop.1", &wake, move || git.recv_timeout(wait).ok().map(|()| read));
        assert_eq!(first, None, "ответ не ждёт git");
        assert_eq!(diffs.of("shop.2", &wake, || None), None, "и выбор следующей тоже");

        finish.send(()).expect("git ещё идёт");
        // Два чтения — два сигнала: после обоих ответ точно получен.
        for _ in 0..2 {
            assert!(matches!(woken.recv_timeout(wait), Ok(Wake::Diffed)));
        }
        assert_eq!(diffs.of("shop.1", &wake, || panic!("свежее перечитали")), Some(found));
    }

    #[test]
    fn windows_of_one_project_share_one_reading_of_the_board() {
        let home = std::env::temp_dir().join(format!("bdvr-window-feed-{}", std::process::id()));
        let (shop, sources) = (home.join("shop"), Sources::default());
        std::fs::create_dir_all(&shop).expect("папка");

        let first = sources.of(&home, &shop).expect("первое окно");
        let second = sources.of(&home, &shop).expect("второе окно");

        assert!(Arc::ptr_eq(&first, &second));
        let opened = Instant::now();
        assert!(first.board(opened));
        assert!(!second.board(opened), "свежее чтение не повторяют");
        let changed = Instant::now() + Duration::from_millis(1);
        thread::sleep(Duration::from_millis(2));
        assert!(second.board(changed), "после поручения читают заново");
        assert!(!first.board(changed));

        drop((first, second));
        let again = sources.of(&home, &shop).expect("окно открыли снова");
        assert!(again.board(opened), "без окон прочитанное не хранят");
        std::fs::remove_dir_all(&home).expect("уборка");
    }
}
