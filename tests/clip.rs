//! Копирование: `pbcopy`, а без него — управляющая строка терминала.

use std::process::Command;

use bdvr::clip::copy;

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
