//! Находки ручной проверки: записать, показать, убрать.

mod common;

use bdvr::board::Board;
use bdvr::bug::HIDDEN;
use bdvr::found;
use common::*;
use jiff::Timestamp;

#[test]
fn a_finding_keeps_its_time_branch_and_commit_and_loses_secrets() {
    let s = Stand::new("found_board");
    let project = s.root.join("project");
    let head = s.git(&["rev-parse", "--short", "HEAD"]);
    let board = Board::open(&s.root.join("boards"), &project).unwrap();
    let now: Timestamp = "2026-12-24T10:00:00Z".parse().unwrap();
    let text = "кнопка молчит\npassword=hunter22\x1b[31m";
    assert_eq!(found::add(&board, &project, text, now).unwrap(), Some(1));
    assert_eq!(found::add(&board, &project, " \x07 \n", now).unwrap(), None, "пустая не сохраняется");
    assert_eq!(found::add(&board, &project, "вторая", now).unwrap(), Some(2));
    // `bdvr stop` забывает очередь, а не находки.
    board.clear().unwrap();
    let again = Board::open(&s.root.join("boards"), &project).unwrap();
    let all = again.found().unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].text, format!("кнопка молчит\n{HIDDEN}"));
    assert_eq!((all[0].at, all[0].branch.is_some()), (now, true));
    assert_eq!(all[0].commit.as_deref(), Some(head.trim()));
    // Номер убранной не достаётся новой.
    assert!(again.drop_found(2).unwrap());
    assert!(!again.drop_found(2).unwrap());
    assert_eq!(found::add(&again, &project, "третья", now).unwrap(), Some(3));
}
