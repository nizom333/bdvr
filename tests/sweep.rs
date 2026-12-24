//! Какие законченные сессии убираются из списка Claude.

use std::collections::{HashMap, HashSet};

use bdvr::claude::Agent;
use bdvr::sessions::unneeded;

fn agent(id: &str, state: &str, pid: Option<u32>) -> Agent {
    let (kind, name) = ("background".into(), "shop-1 Схема".into());
    Agent { id: id.into(), kind, name, state: state.into(), pid, ..Agent::default() }
}

#[test]
fn only_ended_sessions_of_closed_tasks_from_the_board_go() {
    let listed = [
        agent("done", "done", None),
        agent("asked", "blocked", None),
        agent("stopped", "stopped", None),
        agent("busy", "working", None),
        agent("alive", "done", Some(1)),
        agent("open", "done", None),
        agent("foreign", "done", None),
        // Человек продолжил закончившую сессию в своём терминале.
        Agent { kind: "interactive".into(), session_id: "resumed-1234".into(), pid: Some(2), ..Agent::default() },
    ];
    let board: HashMap<String, String> = [
        ("done", "shop-1"),
        ("asked", "shop-1"),
        ("stopped", "shop-1"),
        ("busy", "shop-1"),
        ("alive", "shop-1"),
        ("open", "shop-2"),
        ("removed", "shop-1"),
        ("resumed", "shop-1"),
    ]
    .map(|(s, i)| (s.to_owned(), i.to_owned()))
    .into();
    let closed: HashSet<String> = ["shop-1".to_owned()].into();
    // Убранная из списка раньше остаётся: переписку ещё переносить.
    let gone = [("asked", true), ("done", true), ("removed", false), ("stopped", true)];
    assert_eq!(unneeded(&listed, &board, &closed), gone);
    assert!(unneeded(&listed, &board, &HashSet::new()).is_empty());
}
