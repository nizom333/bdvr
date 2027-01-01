//! Все проекты разом и коротко: чей ход какой и кто ждёт человека. Для значка, что живёт без окна.
//! Доска перечитывается, только когда её меняли: в покое шаг стоит нескольких `stat` на проект.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Result;
use bdvr::board::{Board, Demand, Peek, led};
use bdvr::digest::{self, Landing};
use bdvr::engine::Queue;
use bdvr::hours::Habits;
use bdvr::how::{self, How};
use bdvr::list::Mark;
use bdvr::view::{Ask, Land, View};
use bdvr::watch;
use jiff::Timestamp;

use crate::projects::lasting;

/// Задачи не прочитались — попробовать ещё раз не сразу: `bd` может отвечать секунды.
const AGAIN: Duration = Duration::from_secs(30);

/// Один проект.
#[derive(Clone, PartialEq, Debug)]
pub struct Brief {
    pub path: PathBuf,
    /// Очередь есть, и её кто-то ведёт.
    pub running: bool,
    pub paused: bool,
    /// Очередь ведут молча (`queue.quiet`): уведомлений о её задачах нет.
    pub quiet: bool,
    /// Копит ли очередь вопросы, пока человека нет.
    pub habits: Habits,
    /// Сколько задач очереди готово и сколько всего; `None` — очереди нет.
    pub progress: Option<(usize, usize)>,
    pub waits: Vec<Wait>,
}

/// То, что ждёт человека.
#[derive(Clone, PartialEq, Debug)]
pub struct Wait {
    pub issue: String,
    /// ID без имени проекта.
    pub number: String,
    pub title: String,
    /// Ответ уже на доске, очередь его ещё не прочла.
    pub sent: bool,
    /// Это вопрос, который подождёт человека, а не беда.
    pub asks: bool,
    pub what: What,
}

#[derive(Clone, PartialEq, Debug)]
pub enum What {
    Task(Box<Ask>),
    /// Эпик или группа готовы и ждут «Влить».
    Land(Box<Land>),
}

/// Когда меняли файлы доски и вёл ли её кто-нибудь.
#[derive(PartialEq, Clone, Default)]
struct Stamp {
    files: [Option<SystemTime>; 2],
    led: bool,
}

/// От чего зависит [`Brief`]: доску пишут и ради другого.
#[derive(PartialEq)]
struct Basis {
    queue: Option<Queue>,
    demands: Vec<Demand>,
    landing: Option<Landing>,
    quiet: bool,
    habits: Habits,
}

struct Known {
    stamp: Stamp,
    basis: Option<Basis>,
    brief: Option<Brief>,
    /// Когда перечитать не прочитанное.
    again: Option<Instant>,
}

pub struct Briefs {
    root: PathBuf,
    home: PathBuf,
    known: HashMap<PathBuf, Known>,
    sent: Option<Vec<Brief>>,
}

impl Briefs {
    pub fn new(home: &Path) -> Self {
        Self { root: home.join(".config/bdvr"), home: home.to_owned(), known: HashMap::new(), sent: None }
    }

    /// Все проекты по имени папки; `None` — с прошлого раза ничего не изменилось.
    pub fn step(&mut self) -> io::Result<Option<Vec<Brief>>> {
        self.turn(|paths| lasting(paths, Path::is_dir))
    }

    fn turn(&mut self, place: impl Fn(Vec<PathBuf>) -> Option<PathBuf>) -> io::Result<Option<Vec<Brief>>> {
        let dirs: Vec<PathBuf> = match fs::read_dir(&self.root) {
            Ok(all) => all.flatten().map(|d| d.path()).filter(|d| d.join("board.db").is_file()).collect(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        self.known.retain(|dir, _| dirs.contains(dir));
        for dir in dirs {
            self.look(dir, &place);
        }
        let mut all: Vec<Brief> = self.known.values().filter_map(|k| k.brief.clone()).collect();
        all.sort_by(|a, b| a.path.file_name().cmp(&b.path.file_name()).then_with(|| a.path.cmp(&b.path)));
        if self.sent.as_ref() == Some(&all) {
            return Ok(None);
        }
        self.sent = Some(all.clone());
        Ok(Some(all))
    }

    fn look(&mut self, dir: PathBuf, place: &impl Fn(Vec<PathBuf>) -> Option<PathBuf>) {
        let known = self.known.get(&dir);
        let queued = known.is_none_or(|k| k.basis.as_ref().is_some_and(|b| b.queue.is_some()));
        // До чтения: записанное, пока читали, увидит следующий шаг.
        let stamp = stamp(&dir, queued);
        let due = known.and_then(|k| k.again).is_some_and(|at| at <= Instant::now());
        if known.is_some_and(|k| k.stamp == stamp) && !due {
            return;
        }
        let was = self.known.remove(&dir);
        let next = match self.read(&dir, was.as_ref().filter(|_| !due), place) {
            Ok((basis, brief)) => Known { stamp, basis: Some(basis), brief, again: None },
            // Прежнее лучше пустоты: о ждущем человеку уже сказано.
            Err(_) => {
                Known { stamp, basis: None, brief: was.and_then(|k| k.brief), again: Some(Instant::now() + AGAIN) }
            }
        };
        self.known.insert(dir, next);
    }

    fn read(
        &self,
        dir: &Path,
        was: Option<&Known>,
        place: &impl Fn(Vec<PathBuf>) -> Option<PathBuf>,
    ) -> Result<(Basis, Option<Brief>)> {
        let Peek { projects, queue, demands, running } = Board::peek(dir)?;
        let Some(path) = place(projects) else {
            return Ok((Basis { queue: None, demands, landing: None, quiet: false, habits: Habits::default() }, None));
        };
        if queue.is_none() {
            let brief = Brief {
                path,
                running: false,
                paused: false,
                quiet: false,
                habits: Habits::default(),
                progress: None,
                waits: Vec::new(),
            };
            return Ok((Basis { queue, demands, landing: None, quiet: false, habits: Habits::default() }, Some(brief)));
        }
        let board = Board::open(&self.root, &path)?;
        let landing = digest::landing(&board)?;
        let (quiet, habits) = board.note::<How>(how::KEY)?.map(|how| (how.quiet, how.habits)).unwrap_or_default();
        let basis = Basis { queue, demands, landing, quiet, habits };
        // Очередь пишет доску и без перемен для человека: задачи ради этого не читают.
        if let Some(Known { basis: Some(old), brief: Some(brief), .. }) = was
            && *old == basis
            && brief.path == path
        {
            return Ok((basis, Some(Brief { running, ..brief.clone() })));
        }
        let shot = watch::once(&self.home, &path, &self.root)?;
        let view = View::of(&shot, Timestamp::now());
        let asking: Vec<String> = view.queue.iter().filter(|r| r.mark == Mark::Yours).map(|r| r.id.clone()).collect();
        let land = view.land.clone().map(|land| Wait {
            issue: land.id.clone(),
            number: land.id.clone(),
            title: land.title.clone(),
            sent: land.sent || basis.demands.iter().any(|d| matches!(d, Demand::Resume { .. })),
            asks: true,
            what: What::Land(Box::new(land)),
        });
        let brief = Brief {
            running,
            paused: view.paused,
            quiet,
            habits,
            progress: view.progress.as_ref().map(|p| (p.parts[0], p.parts.iter().sum())),
            path,
            waits: land.into_iter().chain(asking.iter().filter_map(|id| wait(&view, &shot, id, &basis))).collect(),
        };
        Ok((basis, Some(brief)))
    }
}

fn wait(view: &View, shot: &bdvr::screen::Shot, id: &str, basis: &Basis) -> Option<Wait> {
    let card = view.clone().about(shot, id, &basis.demands).card?;
    let told = basis.demands.iter().any(|d| {
        matches!(d, Demand::Answer { issue, .. } | Demand::Retry { issue } | Demand::Stronger { issue }
            | Demand::Check { issue } if issue == id)
    });
    Some(Wait {
        issue: card.id,
        number: card.number,
        title: card.title,
        sent: card.sent || told,
        asks: basis.queue.as_ref().and_then(|q| q.parked(id)).is_some_and(|p| p.why.asks()),
        what: What::Task(Box::new(card.ask?)),
    })
}

fn stamp(dir: &Path, queued: bool) -> Stamp {
    let changed = |name| fs::metadata(dir.join(name)).and_then(|m| m.modified()).ok();
    // Замок спрашивают только там, где есть что вести: проба на миг держит его сама.
    Stamp { files: [changed("board.db"), changed("board.db-wal")], led: queued && led(dir) }
}

#[cfg(test)]
mod tests {
    use bdvr::engine::{Parked, Why, Words};
    use bdvr::forest::Target;
    use bdvr::store::{New, Store};
    use bdvr::tasks::Kind;

    use super::*;
    use crate::act::{Act, perform};
    use crate::diff::tests::git;

    /// Дом с двумя проектами: в `shop` агент спрашивает, в `crm` очереди нет.
    fn stand(name: &str) -> (PathBuf, PathBuf, String) {
        let home = std::env::temp_dir().join(format!("bdvr-briefs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let (shop, crm) = (home.join("shop"), home.join("crm"));
        fs::create_dir_all(&shop).expect("папка проекта");
        fs::create_dir_all(&crm).expect("папка проекта");
        git(&shop, &["init", "-q"]);
        let root = home.join(".config/bdvr");
        let store = Store::create(&root, &shop, "shop", "тест").expect("задачи");
        let id = store.add(&New { title: "Возврат денег", ..New::default() }).expect("задача");
        store.add(&New { title: "Чек по почте", ..New::default() }).expect("задача");
        let board = Board::open(&root, &shop).expect("доска");
        let mut queue = Queue::new(Target::Project, Timestamp::UNIX_EPOCH);
        let why = Why::Question { text: "Когда возвращать?".into() };
        let since = Timestamp::UNIX_EPOCH;
        queue.parked.push(Parked { issue: id.clone(), session: None, since, why, words: Words::GoOn });
        board.save(&queue).expect("очередь");
        // Очередь без этой записи вела бы beads, а его видно и из временной папки.
        let mut how = How::default();
        how.store = Kind::Own;
        board.put(how::KEY, &how).expect("настройки очереди");
        Board::open(&root, &crm).expect("доска");
        (home, shop, id)
    }

    fn turn(briefs: &mut Briefs) -> Option<Vec<Brief>> {
        briefs.turn(|paths| paths.into_iter().next_back()).expect("доски")
    }

    #[test]
    fn every_project_tells_its_progress_and_who_waits() {
        let (home, shop, id) = stand("all");
        let mut briefs = Briefs::new(&home);

        let all = turn(&mut briefs).expect("первый раз");

        let names: Vec<_> = all.iter().filter_map(|b| b.path.file_name()).collect();
        assert_eq!(names, ["crm", "shop"]);
        assert_eq!((all[0].progress, all[0].waits.len(), all[0].running), (None, 0, false));
        assert_eq!(all[1].path, shop);
        assert_eq!(all[1].progress, Some((0, 2)));
        let [wait] = all[1].waits.as_slice() else { panic!("ждёт одна: {:?}", all[1].waits) };
        assert_eq!((wait.issue.as_str(), wait.title.as_str(), wait.sent), (id.as_str(), "Возврат денег", false));
        let What::Task(ask) = &wait.what else { panic!("спрашивает задача") };
        assert_eq!((ask.title.as_str(), ask.answers), ("Когда возвращать?", true));

        assert_eq!(turn(&mut briefs), None, "без перемен говорить нечего");
        fs::remove_dir_all(&home).expect("уборка");
    }

    #[test]
    fn an_answer_is_seen_as_sent_and_a_led_queue_as_running() {
        let (home, shop, id) = stand("sent");
        let mut briefs = Briefs::new(&home);
        turn(&mut briefs);

        perform(&home, &shop, Act::Answer { issue: id, text: "Сразу".into() }).expect("ответ");
        let all = turn(&mut briefs).expect("доску меняли");
        assert!(all[1].waits[0].sent);
        assert!(!all[1].running && !all[1].quiet);

        let board = Board::open(&home.join(".config/bdvr"), &shop).expect("доска");
        // `run --quiet` и `resume` меняют это у идущей очереди.
        let mut how = How::default();
        (how.store, how.quiet) = (Kind::Own, true);
        board.put(how::KEY, &how).expect("настройки очереди");
        assert!(turn(&mut briefs).expect("стала тихой")[1].quiet);
        let led = board.lock().expect("замок");
        assert!(turn(&mut briefs).expect("очередь повели")[1].running);
        drop(led);
        fs::remove_dir_all(&home).expect("уборка");
    }

    #[test]
    fn what_could_not_be_read_keeps_the_last_known() {
        let (home, shop, _) = stand("broken");
        let mut briefs = Briefs::new(&home);
        turn(&mut briefs);
        let dir = Board::place(&home.join(".config/bdvr"), &shop);

        fs::write(dir.join("board.db"), "не база").expect("порча");
        let _ = fs::remove_file(dir.join("board.db-wal"));

        assert_eq!(turn(&mut briefs), None, "ждущий не пропадает из меню");
        fs::remove_dir_all(&home).expect("уборка");
    }
}
