//! Копирование: `pbcopy`, а без него — управляющая строка терминала.

use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use bdvr::clip::{copy, picture};

#[test]
fn the_program_gets_the_text_and_the_terminal_gets_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("clipboard");
    let mut program = Command::new("sh");
    program.args(["-c", "cat > \"$0\""]).arg(&to);
    let mut terminal = Vec::new();
    copy(program, "shop-1.2", &mut terminal).unwrap();
    assert_eq!(std::fs::read_to_string(to).unwrap(), "shop-1.2");
    assert!(terminal.is_empty());
}

#[test]
fn without_the_program_the_terminal_is_asked_by_osc_52() {
    // base64 посчитан командой `printf %s <текст> | base64`: все три остатка.
    for (text, coded) in [("shop-1.2", "c2hvcC0xLjI="), ("shop-1", "c2hvcC0x"), ("shop", "c2hvcA==")] {
        for program in [Command::new("no-such-pbcopy"), Command::new("false")] {
            let mut terminal = Vec::new();
            copy(program, text, &mut terminal).unwrap();
            assert_eq!(String::from_utf8(terminal).unwrap(), format!("\u{1b}]52;c;{coded}\u{7}"));
        }
    }
}

#[test]
fn the_picture_of_the_clipboard_is_taken_from_the_hex_of_osascript() {
    let dir = tempfile::tempdir().unwrap();
    let osascript = |name: &str, script: &str| {
        let file = dir.path().join(name);
        std::fs::write(&file, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&file, Permissions::from_mode(0o755)).unwrap();
        file.display().to_string()
    };
    let taken = picture(&osascript("ok", "echo '«data PNGf89504E470D0A1A0A»'")).unwrap();
    assert_eq!(taken, b"\x89PNG\r\n\x1a\n");
    let why = |program: &str| format!("{:#}", picture(program).unwrap_err());
    let empty = osascript("empty", "echo 'execution error: Can’t make some data. (-1700)' >&2; exit 1");
    assert!(why(&empty).contains("нет картинки"), "{}", why(&empty));
    let broken = osascript("broken", "echo 'нет доступа' >&2; exit 1");
    assert!(why(&broken).contains("не вышло") && why(&broken).contains("нет доступа"), "{}", why(&broken));
    assert!(why("no-such-osascript").contains("не запускается"), "{}", why("no-such-osascript"));
    assert!(why(&osascript("odd", "echo '«data PNGf8»'")).contains("не вышло"));
}
