//! Следит за выбранным проектом и отдаёт странице снимок, только когда есть что сказать.

use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Weak};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use bdvr::board::Board;
use bdvr::view::{Changes, View, changes, released_at, released_version};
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
    /// Доску только что меняли.
    Reread,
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

/// Читает проект в двух потоках, пока жив `alive`.
pub fn follow(
    home: &Path,
    project: &Path,
    alive: &Arc<()>,
    visible: impl Fn() -> bool + Clone + Send + 'static,
    send: impl Fn(View) + Send + 'static,
) -> Result<(Sender<Wake>, watch::Shared)> {
    let root = home.join(".config/bdvr");
    let mut board = BoardWatch::new(home, project, &root)?;
    let mut world = WorldWatch::new(home, project, &root)?;
    let shot = watch::shot(project);
    let (seen, alive, shown) = (Arc::clone(&shot), Arc::downgrade(alive), visible.clone());
    let kept = Arc::clone(&shot);
    let same = Weak::clone(&alive);
    let (wake, woken) = mpsc::channel();
    let dir = Board::place(&root, project);
    let project = project.to_owned();
    thread::spawn(move || {
        let mut feed = Feed::default();
        let (mut looked, mut reread) = (String::new(), true);
        // Ветку и изменения читает git: о той же задаче — не чаще раза в `CHANGES_EVERY`.
        let mut known: Option<(String, Instant, Option<Changes>)> = None;
        let mut released: Option<(Instant, Option<Timestamp>, Option<String>)> = None;
        while alive.strong_count() > 0 {
            let read = || {
                if reread {
                    board.step(&shot);
                }
                // Не прочиталось — карточка скажет об ответе на следующем шаге.
                let demands = Board::peek(&dir).map(|p| p.demands).unwrap_or_default();
                let (shot, now) = (watch::see(&shot), Timestamp::now());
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
                    let fresh =
                        known.as_ref().is_some_and(|(id, at, _)| *id == card.id && at.elapsed() < CHANGES_EVERY);
                    if !fresh {
                        known = Some((card.id.clone(), Instant::now(), changes(&shot, &project, &card.id)));
                    }
                    card.changes = known.as_ref().and_then(|(_, _, changes)| changes.clone());
                }
                view
            };
            if let Some(view) = feed.turn(visible(), read) {
                send(view);
            }
            match woken.recv_timeout(BOARD_EVERY) {
                Ok(Wake::Look(id)) => (looked, reread) = (id, false),
                Ok(Wake::Reread) | Err(RecvTimeoutError::Timeout) => reread = true,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    // Свой поток: ответы `claude` и задач ждут секунды.
    thread::spawn(move || {
        while same.strong_count() > 0 {
            if shown() {
                world.step(&seen);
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
}
