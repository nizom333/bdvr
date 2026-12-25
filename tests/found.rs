//! Находки ручной проверки: записать, показать, убрать.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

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
    assert_eq!(found::add(&board, &project, text, &[], Path::new("sips"), now).unwrap(), Some(1));
    assert_eq!(
        found::add(&board, &project, " \x07 \n", &[], Path::new("sips"), now).unwrap(),
        None,
        "пустая не сохраняется"
    );
    assert_eq!(found::add(&board, &project, "вторая", &[], Path::new("sips"), now).unwrap(), Some(2));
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
    assert_eq!(found::add(&again, &project, "третья", &[], Path::new("sips"), now).unwrap(), Some(3));
}

/// Начало PNG и что угодно дальше: картинку узнают по нему.
fn png(tail: &[u8]) -> Vec<u8> {
    [b"\x89PNG\r\n\x1a\n".as_slice(), tail].concat()
}

/// `sips`, у которого любая картинка шириной `width`; уменьшенная — слово `small`.
fn sips(dir: &Path, width: u32) -> PathBuf {
    let file = dir.join(format!("sips{width}"));
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = -g ]; then echo \"  pixelWidth: {width}\"; echo '  pixelHeight: 10'; exit; fi\n\
         for last; do :; done\nprintf small > \"$last\"\n"
    );
    fs::write(&file, script).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    file
}

#[test]
fn a_shot_is_copied_for_the_owner_only_and_kept_once() {
    let s = Stand::new("found_shots");
    let project = s.root.join("project");
    let board = Board::open(&s.root.join("boards"), &project).unwrap();
    let now = Timestamp::now();
    let source = s.root.join("снимок.png");
    fs::write(&source, png(b"one")).unwrap();
    let shot = found::open(&source).unwrap();
    fs::remove_file(&source).unwrap();
    let none = Path::new("no-such-sips");
    // Только из снимка, без текста.
    assert_eq!(found::add(&board, &project, "", std::slice::from_ref(&shot), none, now).unwrap(), Some(1));
    found::add(&board, &project, "снова", &[shot], none, now).unwrap();
    let all = board.found().unwrap();
    let kept = &all[0].shots[0];
    assert_eq!(all[1].shots[0], *kept);
    assert!(kept.path.starts_with(board.dir()));
    assert_eq!(fs::read(&kept.path).unwrap(), png(b"one"));
    // Посчитано `printf '\x89PNG\r\n\x1a\none' | shasum -a 256`.
    assert_eq!((kept.size, kept.hash.len()), (11, 64));
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&kept.path), mode(kept.path.parent().unwrap())), (0o600, 0o700));
    assert_eq!(fs::read_dir(kept.path.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn a_shot_wider_than_2000_points_is_made_smaller() {
    let s = Stand::new("found_small");
    let project = s.root.join("project");
    let board = Board::open(&s.root.join("boards"), &project).unwrap();
    for (width, tail, kept) in [(2001, b"big".as_slice(), b"small".to_vec()), (2000, b"fit", png(b"fit"))] {
        let shot = found::image(png(tail)).unwrap();
        found::add(&board, &project, "x", &[shot], &sips(&s.root, width), Timestamp::now()).unwrap();
        let shot = board.found().unwrap().pop().unwrap().shots.remove(0);
        assert_eq!(fs::read(&shot.path).unwrap(), kept, "{width}");
        assert_eq!(shot.size, kept.len() as u64);
        assert_eq!(fs::metadata(&shot.path).unwrap().permissions().mode() & 0o777, 0o600);
    }
    assert_eq!(fs::read_dir(board.dir().join(found::SHOTS)).unwrap().count(), 2, "черновиков не осталось");
}

#[test]
fn what_is_not_a_picture_or_too_big_is_refused_with_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let why = |file: &Path| format!("{:#}", found::open(file).unwrap_err());
    let text = dir.path().join("a.png");
    fs::write(&text, "просто текст").unwrap();
    assert!(why(&text).contains("не картинка") && why(&text).contains("a.png"), "{}", why(&text));
    let big = dir.path().join("big.png");
    let mut bytes = png(b"");
    bytes.resize(20 * 1024 * 1024 + 1, 0);
    fs::write(&big, &bytes).unwrap();
    assert!(why(&big).contains("больше 20 МБ"), "{}", why(&big));
    assert!(found::image(bytes[..20 * 1024 * 1024].to_vec()).is_ok(), "ровно 20 МБ берётся");
    assert!(found::open(&dir.path().join("нет.png")).is_err());
    assert!(found::open(dir.path()).is_err());
}

#[test]
fn dragged_files_are_told_from_typed_text() {
    let dir = tempfile::tempdir().unwrap();
    let spaced = dir.path().join("Снимок экрана (1)\u{202f}PM.PNG");
    let other = dir.path().join("it's.webp");
    let log = dir.path().join("a.log");
    [&spaced, &other, &log].iter().for_each(|f| fs::write(f, "x").unwrap());
    let plain = spaced.display().to_string();
    let escaped = plain.replace(' ', "\\ ").replace('(', "\\(").replace(')', "\\)");
    for pasted in [plain.clone(), format!("{escaped} "), format!("'{plain}'"), format!("\"{plain}\"")] {
        assert_eq!(found::dropped(&pasted), Some(vec![spaced.clone()]), "{pasted}");
    }
    let both = format!("{escaped} {}", other.display().to_string().replace('\'', "\\'"));
    assert_eq!(found::dropped(&both), Some(vec![spaced.clone(), other.clone()]));
    let mixed = format!("{escaped} и текст");
    let missing = dir.path().join("нет.png").display().to_string();
    for pasted in ["", "обычный текст", "shot.png", &log.display().to_string(), &missing, &mixed] {
        assert_eq!(found::dropped(pasted), None, "{pasted}");
    }
}

#[test]
fn a_running_sort_is_seen_by_others_and_a_second_one_is_refused() {
    let s = Stand::new("found_lock");
    let project = s.root.join("project");
    let board = Board::open(&s.root.join("boards"), &project).unwrap();
    assert!(!found::sorting(&board));
    let held = found::claim_sort(&board).unwrap();
    let other = Board::open(&s.root.join("boards"), &project).unwrap();
    assert!(found::sorting(&other));
    assert!(found::claim_sort(&other).unwrap_err().to_string().contains("уже идёт"));
    drop(held);
    assert!(!found::sorting(&other));
    found::claim_sort(&other).unwrap();
}
