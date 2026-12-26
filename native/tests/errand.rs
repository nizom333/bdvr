//! Поручение очереди из нового окна.

use std::sync::mpsc;

use bdvr::board::{Board, Demand};
use bdvr::engine::{Parked, Queue, Why, Words};
use bdvr::forest::Target;
use bdvr_desk::act::Act;
use bdvr_native::feed;
use bdvr_native::state::{Errand, Place, State};
use gpui::{AppContext, TestAppContext};
use jiff::Timestamp;

#[gpui::test]
fn an_answer_to_the_agent_reaches_the_board(cx: &mut TestAppContext) {
    let home = std::env::temp_dir().join(format!("bdvr-native-errand-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let project = home.join("shop");
    std::fs::create_dir_all(&project).expect("папка проекта");
    let board = Board::open(&home.join(".config/bdvr"), &project).expect("доска");
    let mut queue = Queue::new(Target::Project, Timestamp::UNIX_EPOCH);
    let why = Why::Question { text: "Синий?".into() };
    let since = Timestamp::UNIX_EPOCH;
    queue.parked.push(Parked { issue: "a".into(), session: None, since, why, words: Words::GoOn });
    board.save(&queue).expect("очередь");

    let (wake, woken) = mpsc::channel();
    let place = Place { home: home.clone(), project };
    let state = cx.new(|_| State::new(Some(wake), Some(place), None));
    let answer = |issue: &str, text: &str| Act::Answer { issue: issue.into(), text: text.into() };
    let told = || board.demands().expect("поручения").into_iter().map(|(_, d)| d).collect::<Vec<_>>();

    state.update(cx, |state, cx| {
        assert!(state.send(answer("a", "синий"), cx));
        assert_eq!(state.errand(), Some(&Errand::Waiting));
        assert!(!state.send(answer("a", "зелёный"), cx));
    });
    cx.run_until_parked();

    assert_eq!(state.read_with(cx, |state, _| state.errand().cloned()), Some(Errand::Accepted));
    assert_eq!(told(), [Demand::Answer { issue: "a".into(), text: "синий".into() }]);
    assert!(matches!(woken.try_recv(), Ok(feed::Wake::Reread(_))), "доску читают заново");

    state.update(cx, |state, cx| state.send(answer("b", "да"), cx));
    cx.run_until_parked();

    let refused = Errand::Refused("b: такой задачи нет в очереди проекта".into());
    assert_eq!(state.read_with(cx, |state, _| state.errand().cloned()), Some(refused));
    assert_eq!(told().len(), 1);
    std::fs::remove_dir_all(&home).expect("уборка");
}
