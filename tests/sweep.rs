//! Какие законченные сессии убираются из списка Claude.

use std::collections::{HashMap, HashSet};

use bdvr::claude::Agent;
use bdvr::sessions::unneeded;

fn agent(id: &str, state: &str, pid: Option<u32>) -> Agent {
    Agent { id: id.into(), name: "shop-1 Схема".into(), state: state.into(), pid, ..Agent::default() }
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
    ];
    let board: HashMap<String, String> = [
        ("done", "shop-1"),
        ("asked", "shop-1"),
        ("stopped", "shop-1"),
        ("busy", "shop-1"),
        ("alive", "shop-1"),
        ("open", "shop-2"),
    ]
    .map(|(s, i)| (s.to_owned(), i.to_owned()))
    .into();
    let closed: HashSet<String> = ["shop-1".to_owned()].into();
    assert_eq!(unneeded(&listed, &board, &closed), ["done", "asked", "stopped"]);
    assert!(unneeded(&[], &board, &closed).is_empty());
}
