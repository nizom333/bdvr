//! Своё окошко терминала: разбор вывода — на записи, остальное — на настоящем `sh`.

use std::process::Command;
use std::time::{Duration, Instant};

use bdvr::pane::Pane;
use bdvr::pane::picture::{Look, Paint, Picture, Run};
use bdvr::proc::{Cmd, alive};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier};

/// Начало первого экрана Claude Code 2.1.358 в терминале 80×30, снятое 25.12.2026: вопросы терминалу, цвета,
/// жирный, сдвиги курсора вместо пробелов.
const CLAUDE: &str = "\x1b7\x1b[r\x1b8\x1b[?25h\x1b[?25l\x1b[?2004h\x1b[?2031h\x1b[?1004h\
    \x1b]11;?\x07\x1b[c\x1b[>0q\x1b[?u\x1b]7501;?\x07\x1b[c\x1b[2GLet's\x1b[8Gget\x1b[12Gstarted.\r\r\n\r\r\n\
    \x1b[2G\x1b[1mChoose\x1b[9Gthe\x1b[13Gtext\x1b[18Gstyle\x1b[22m\r\r\n\r\r\n\
    \x1b[2G\x1b[38;2;177;185;249m\u{276f}\x1b[4G\x1b[38;2;78;186;101m\u{2714}\x1b[6G\x1b[38;2;177;185;249mAuto\
    \x1b[11G(match\x1b[18Gterminal)\x1b[39m\r\r\n\
    \x1b[2G\x1b[2m 1\x1b[6G\x1b[22m\x1b[38;2;102;217;239mfunction\x1b[15G\x1b[38;2;166;226;46mgreet\x1b[39m()\x1b[23G{\r\r\n\
    \x1b[2G\x1b[38;2;225;115;115m\x1b[48;2;61;1;0m 2 -\x1b[38;2;248;248;242m  console.log(\"Hello, \
    \x1b[48;2;92;2;0mWorld\x1b[48;2;61;1;0m!\");\x1b[49m\x1b[39m\r\r\n\x1b[1C\x1b[3A";

fn drawn(picture: &Picture, cols: u16, rows: u16) -> (Buffer, Option<Position>) {
    let mut buf = Buffer::empty(Rect::new(0, 0, cols, rows));
    let cursor = picture.draw(buf.area, &mut buf);
    (buf, cursor)
}

/// Строки картинки без пробелов в конце; вторая половина широкого знака не в счёт.
fn lines(buf: &Buffer) -> Vec<String> {
    let row = |y| {
        let mut skip = 0;
        let mut line = String::new();
        for x in 0..buf.area.width {
            let symbol = buf[(x, y)].symbol();
            if skip == 0 {
                line.push_str(symbol);
                skip = ratatui::text::Span::raw(symbol).width().max(1);
            }
            skip -= 1;
        }
        line.trim_end().to_owned()
    };
    (0..buf.area.height).map(row).collect()
}

fn shown(rows: u16, cols: u16, output: &str) -> Vec<String> {
    let mut picture = Picture::new(rows, cols);
    picture.feed(output.as_bytes());
    lines(&drawn(&picture, cols, rows).0)
}

#[test]
fn recorded_claude_code_looks_as_it_did_however_its_output_is_cut() {
    for step in [1, 3, 7, CLAUDE.len()] {
        let mut picture = Picture::new(12, 40);
        let answers: Vec<u8> = CLAUDE.as_bytes().chunks(step).flat_map(|part| picture.feed(part)).collect();
        assert_eq!(answers, b"\x1b[?1;2c\x1b[?1;2c", "на остальные вопросы окошко молчит");
        let (buf, cursor) = drawn(&picture, 40, 12);
        let want = [
            " Let's get started.",
            "",
            " Choose the text style",
            "",
            " ❯ ✔ Auto (match terminal)",
            "  1  function greet() {",
            "  2 -  console.log(\"Hello, World!\");",
        ];
        assert_eq!(lines(&buf)[..7], want, "по {step}");
        assert_eq!(cursor, None, "курсор спрятан");
        assert_eq!(buf[(1, 2)].modifier, Modifier::BOLD);
        assert_eq!(buf[(1, 4)].fg, Color::Rgb(177, 185, 249));
        assert_eq!(buf[(2, 5)].modifier, Modifier::DIM);
        assert_eq!((buf[(27, 6)].symbol(), buf[(27, 6)].bg), ("W", Color::Rgb(92, 2, 0)));
        assert_eq!(buf[(0, 0)].fg, Color::Reset);
    }
}

#[test]
fn colours_marks_and_the_cursor_are_kept() {
    let mut picture = Picture::new(3, 20);
    picture.feed(b"\x1b[31mr\x1b[92mg\x1b[38;5;200mp\x1b[0;3mi\x1b[0;4mu\x1b[0;7mv\x1b[0m.");
    let mut buf = Buffer::filled(Rect::new(0, 0, 30, 6), ratatui::buffer::Cell::new("#"));
    assert_eq!(picture.draw(Rect::new(5, 2, 20, 3), &mut buf), Some(Position::new(12, 2)));
    let cell = |x: u16| &buf[(5 + x, 2)];
    assert_eq!([cell(0).fg, cell(1).fg, cell(2).fg], [1, 10, 200].map(Color::Indexed));
    let marks = [3, 4, 5].map(|x| cell(x).modifier);
    assert_eq!(marks, [Modifier::ITALIC, Modifier::UNDERLINED, Modifier::REVERSED]);
    assert_eq!((cell(7).symbol(), buf[(4, 2)].symbol(), buf[(25, 2)].symbol()), (" ", "#", "#"));
    picture.feed(b"\r01234567890123456789");
    assert_eq!(drawn(&picture, 20, 3).1, Some(Position::new(19, 0)), "курсор за краем ждёт на краю");
    picture.feed(b"\x1b[6n");
    assert_eq!(picture.feed(b"\x1b[6n\x1b[5n"), b"\x1b[1;20R\x1b[0n");
}

#[test]
fn a_line_is_runs_of_one_look_without_escapes_and_links() {
    let mut picture = Picture::new(3, 12);
    picture.feed(
        "a\x1b[1;31mбв\x1b[0m \x1b]8;;http://evil\x07漢\x1b]8;;\x07e\u{301}.\r\n\x1b[44m  \x1b[0m\x1b[2;5H".as_bytes(),
    );
    let run = |text: &str, look, sign| Run { text: text.into(), look, sign };
    let (no, red) = (Look::default(), Look { fg: Paint::Index(1), bold: true, ..Look::default() });
    let first = [
        run("a", no, None),
        run("бв", red, None),
        run(" ", no, None),
        run("漢", no, Some(2)),
        run("e\u{301}", no, Some(1)),
        run(".", no, None),
    ];
    let blue = Look { bg: Paint::Index(4), ..no };
    assert_eq!(picture.lines(), [first.to_vec(), vec![run("  ", blue, None)], vec![]]);
    assert_eq!(picture.cursor(), Some((1, 4)));
    let json = serde_json::to_value(&picture.lines()[0][1]).unwrap();
    assert_eq!(json, serde_json::json!({"text": "бв", "look": {"fg": {"index": 1}, "bold": true}}));
    picture.feed(b"\x1b[?25l");
    assert_eq!(picture.cursor(), None);
}

#[test]
fn wide_signs_and_emoji_take_two_columns_each() {
    assert_eq!(shown(1, 20, "漢字|Ёж|e\u{301}|"), ["漢字|Ёж|e\u{301}|"]);
    for emoji in ["👍", "👍🏽", "👨‍👩‍👧", "👩🏽‍💻", "🏴󠁧󠁢󠁳󠁣󠁴󠁿", "✔️", "🏳️‍🌈", "🇷🇺"]
    {
        for step in [1, 64] {
            let mut picture = Picture::new(1, 20);
            format!("{emoji}|").as_bytes().chunks(step).for_each(|part| drop(picture.feed(part)));
            let (buf, cursor) = drawn(&picture, 20, 1);
            assert_eq!((buf[(2, 0)].symbol(), cursor), ("|", Some(Position::new(3, 0))), "{emoji} по {step}");
        }
    }
    assert_eq!(shown(1, 9, "a🏽|"), ["a🏽|"], "цвет кожи сам по себе виден");
    // Широкому знаку на краю места нет: внешний терминал перенёс бы его на другую строку.
    let mut picture = Picture::new(1, 20);
    picture.feed("ab漢字".as_bytes());
    assert_eq!(lines(&drawn(&picture, 3, 1).0), ["ab"]);
}

#[test]
fn alternate_screen_gives_the_main_one_back() {
    let mut picture = Picture::new(3, 20);
    picture.feed(b"before\r\n\x1b[?1049h\x1b[2J\x1b[Hinside");
    assert_eq!(lines(&drawn(&picture, 20, 3).0), ["inside", "", ""]);
    picture.feed(b"\x1b[?1049lafter");
    assert_eq!(lines(&drawn(&picture, 20, 3).0), ["before", "after", ""]);
}

#[test]
fn nothing_from_inside_reaches_the_outer_terminal() {
    let mut picture = Picture::new(4, 60);
    let evil = "\x1b]52;c;c2VjcmV0\x07\x1b]52;c;?\x07\x1b]0;title\x07\x1b]8;;http://evil\x07link\x1b]8;;\x07\
        \x1bP+q544e\x1b\\\x1b_Gf=100;AAAA\x1b\\\x1b[8;1;1t\x1b[21t\x1bc\x07\u{9b}2J\u{202e}tail\x1b[5i\x1b[?1003h";
    assert_eq!(picture.feed(evil.as_bytes()), b"", "заголовок и буфер обмена команде не отдаются");
    let mut out = Vec::new();
    let mut terminal = Terminal::with_options(
        CrosstermBackend::new(&mut out),
        ratatui::TerminalOptions { viewport: ratatui::Viewport::Fixed(Rect::new(0, 0, 60, 4)) },
    )
    .unwrap();
    terminal
        .draw(|frame| {
            picture.draw(frame.area(), frame.buffer_mut());
        })
        .unwrap();
    drop(terminal);
    let out = String::from_utf8(out).unwrap();
    assert!(out.contains("tail"), "{out:?}");
    // Наружу идут только места, цвета и видимость курсора, а не чужие последовательности.
    for part in out.split('\x1b').skip(1) {
        let end = part.find(|c: char| c.is_ascii_alphabetic()).unwrap();
        let known = part.starts_with('[') && matches!(&part[end..=end], "H" | "m") || part.starts_with("[?25");
        assert!(known, "{part:?}");
    }
    assert!(!out.contains(['\u{7}', '\u{9b}', '\u{202e}']), "{out:?}");
}

#[test]
fn hostile_output_and_any_size_do_not_break_the_picture() {
    let parts = [
        "漢",
        "👍",
        "☀",
        "\u{fe0f}",
        "\u{200d}",
        "a",
        "\u{301}",
        "\r",
        "\n",
        "\x08",
        "\t",
        "\x1b[",
        "\x1b7",
        "\x1b8",
        "\x1bM",
        "\x1bc",
        "\x1b[?1049h",
        "\x1b[?1049l",
        "\x1b[?47h",
        "\x1b[?47l",
        "\x1b[?6h",
        "\x1b[?6l",
        "\x1b[2;3r",
        "\x1b[r",
        "\x1b[9;1r",
        "\x1b[99b",
        "\x1b[3J",
        "\x1b[J",
        "\x1b[1K",
        "0",
        "9",
        ";",
        "65535",
        "@",
        "A",
        "B",
        "C",
        "D",
        "G",
        "H",
        "L",
        "M",
        "P",
        "S",
        "T",
        "X",
        "d",
        "m",
    ];
    // Свой счётчик вместо случайности: упавшее повторится.
    let mut seed = 1u64;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % n
    };
    for round in 0..300 {
        let mut picture = Picture::new(next(6) as u16, next(8) as u16);
        for _ in 0..300 {
            if next(20) == 0 {
                picture.resize(next(6) as u16, next(8) as u16);
            }
            picture.feed(parts[next(parts.len())].as_bytes());
            picture.scroll(next(9) as isize - 4);
            let (buf, _) = drawn(&picture, next(10) as u16 + 1, 4);
            assert!(buf.content.iter().all(|c| !c.symbol().contains(char::is_control)), "круг {round}");
        }
    }
}

fn press(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, modifiers)
}

const NONE: KeyModifiers = KeyModifiers::NONE;
const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
const ALT: KeyModifiers = KeyModifiers::ALT;
const CTRL: KeyModifiers = KeyModifiers::CONTROL;

#[test]
fn keys_become_the_bytes_xterm_sends() {
    let mut picture = Picture::new(5, 20);
    let cases = [
        (KeyCode::Char('ж'), NONE, "ж"),
        (KeyCode::Char('Q'), SHIFT, "Q"),
        (KeyCode::Char('c'), CTRL, "\x03"),
        (KeyCode::Char('с'), CTRL, "\x03"),
        (KeyCode::Char(' '), CTRL, "\0"),
        (KeyCode::Char('.'), CTRL, ""),
        (KeyCode::Char('b'), ALT, "\x1bb"),
        (KeyCode::Char('ы'), ALT, "\x1bы"),
        (KeyCode::Char('v'), CTRL | ALT, "\x1b\x16"),
        (KeyCode::Char('c'), KeyModifiers::SUPER, ""),
        (KeyCode::Enter, NONE, "\r"),
        (KeyCode::Enter, SHIFT, "\x1b\r"),
        (KeyCode::Enter, ALT, "\x1b\r"),
        (KeyCode::Tab, NONE, "\t"),
        (KeyCode::BackTab, SHIFT, "\x1b[Z"),
        (KeyCode::Backspace, NONE, "\x7f"),
        (KeyCode::Backspace, ALT, "\x1b\x7f"),
        (KeyCode::Esc, NONE, "\x1b"),
        (KeyCode::Up, NONE, "\x1b[A"),
        (KeyCode::Left, CTRL, "\x1b[1;5D"),
        (KeyCode::Right, SHIFT | ALT, "\x1b[1;4C"),
        (KeyCode::Home, NONE, "\x1b[H"),
        (KeyCode::PageUp, NONE, "\x1b[5~"),
        (KeyCode::Delete, CTRL, "\x1b[3;5~"),
        (KeyCode::F(1), NONE, "\x1bOP"),
        (KeyCode::F(4), SHIFT, "\x1b[1;2S"),
        (KeyCode::F(5), NONE, "\x1b[15~"),
        (KeyCode::F(12), NONE, "\x1b[24~"),
        (KeyCode::CapsLock, NONE, ""),
    ];
    for (code, modifiers, want) in cases {
        assert_eq!(String::from_utf8(picture.key(press(code, modifiers))).unwrap(), want, "{code:?} {modifiers:?}");
    }
    let release = KeyEvent::new_with_kind(KeyCode::Char('a'), NONE, KeyEventKind::Release);
    assert_eq!(picture.key(release), b"");
    picture.feed(b"\x1b[?1h");
    assert_eq!(picture.key(press(KeyCode::Up, NONE)), b"\x1bOA");
    assert_eq!(picture.key(press(KeyCode::Up, SHIFT)), b"\x1b[1;2A");
}

#[test]
fn paste_cannot_leave_its_brackets() {
    let mut picture = Picture::new(5, 20);
    assert_eq!(picture.paste("раз\r\nдва\nтри\t."), "раз\rдва\rтри\t.".as_bytes());
    picture.feed(b"\x1b[?2004h");
    assert_eq!(picture.paste("a\x1b[201~\x03\nb"), b"\x1b[200~a[201~\rb\x1b[201~");
}

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent { kind, column, row, modifiers: NONE }
}

#[test]
fn mouse_is_reported_the_way_the_command_asked() {
    use MouseEventKind::{Down, Drag, Moved, ScrollDown, ScrollUp, Up};
    let area = Rect::new(10, 5, 20, 5);
    let mut picture = Picture::new(5, 20);
    let left = MouseButton::Left;
    assert_eq!(picture.mouse(mouse(Down(left), 12, 6), area), b"", "никто не просил");
    picture.feed(b"\x1b[?1000h");
    assert_eq!(picture.mouse(mouse(Down(left), 12, 6), area), b"\x1b[M #\"");
    assert_eq!(picture.mouse(mouse(Up(left), 12, 6), area), b"\x1b[M##\"");
    picture.feed(b"\x1b[?1006h");
    assert_eq!(picture.mouse(mouse(Down(MouseButton::Right), 12, 6), area), b"\x1b[<2;3;2M");
    assert_eq!(picture.mouse(mouse(ScrollDown, 10, 5), area), b"\x1b[<65;1;1M");
    assert_eq!(picture.mouse(mouse(Drag(left), 12, 6), area), b"", "движение не просили");
    assert_eq!(picture.mouse(mouse(Down(left), 9, 6), area), b"", "мимо окошка");
    assert_eq!(picture.mouse(mouse(Up(left), 50, 0), area), b"\x1b[<0;20;1m", "отпустили за краем");
    picture.feed(b"\x1b[?1002h");
    assert_eq!(picture.mouse(mouse(Drag(left), 12, 6), area), b"\x1b[<32;3;2M");
    assert_eq!(picture.mouse(mouse(Moved, 12, 6), area), b"");
    picture.feed(b"\x1b[?1003h");
    let held = MouseEvent { modifiers: CTRL, ..mouse(Moved, 12, 6) };
    assert_eq!(picture.mouse(held, area), b"\x1b[<51;3;2M");
    // Мышь не нужна, а истории у запасного экрана нет: колесо листает стрелками.
    picture.feed(b"\x1b[?1003l\x1b[?1049h");
    assert_eq!(picture.mouse(mouse(ScrollUp, 12, 6), area), b"\x1b[A\x1b[A\x1b[A");
}

#[test]
fn history_scrolls_and_a_key_returns_to_the_end() {
    let mut picture = Picture::new(3, 10);
    (1..=20).for_each(|n| drop(picture.feed(format!("\r\n{n}").as_bytes())));
    let area = Rect::new(0, 0, 10, 3);
    let top = |p: &Picture| lines(&drawn(p, 10, 3).0)[0].clone();
    assert_eq!(top(&picture), "18");
    picture.mouse(mouse(MouseEventKind::ScrollUp, 1, 1), area);
    assert_eq!((top(&picture), drawn(&picture, 10, 3).1), ("15".into(), None));
    picture.feed(b"\r\n21");
    assert_eq!(top(&picture), "15", "новый вывод читать не мешает");
    picture.scroll(1000);
    assert_eq!(top(&picture), "");
    picture.scroll(-2);
    assert_eq!(top(&picture), "2");
    picture.key(press(KeyCode::Char('a'), NONE));
    assert_eq!(top(&picture), "19");
}

fn sh(script: &str) -> Cmd {
    Cmd {
        program: "sh".into(),
        args: vec!["-c".into(), script.into()],
        only: None,
        env: vec![("PANE".into(), Some("да".into())), ("HOME".into(), None)],
        dir: std::env::temp_dir(),
        timeout: Duration::ZERO,
    }
}

fn text(pane: &Pane) -> String {
    let mut buf = Buffer::empty(Rect::new(0, 0, 100, 30));
    pane.draw(buf.area, &mut buf);
    lines(&buf).join("\n").trim_end().to_owned()
}

fn wait(what: &str, mut ready: impl FnMut() -> bool) {
    let since = Instant::now();
    while !ready() {
        assert!(since.elapsed() < Duration::from_secs(30), "не дождались: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_text(pane: &Pane, part: &str) {
    let since = Instant::now();
    while !text(pane).contains(part) {
        assert!(since.elapsed() < Duration::from_secs(30), "нет {part:?}:\n{}", text(pane));
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_real_shell_sees_a_terminal_of_its_size_and_follows_the_new_one() {
    let script = "test -t 0 && test -t 1 && test -t 2 && : < /dev/tty && echo терминал; stty size
        echo \"$TERM/$COLORTERM/$PANE/${HOME-нет}/${TERM_PROGRAM-нет}\"
        trap 'stty size; exit 7' WINCH; echo готов; while :; do sleep 0.05; done";
    let mut pane = Pane::open(&sh(script), 24, 90).unwrap();
    wait_text(&pane, "готов");
    assert_eq!(text(&pane), "терминал\n24 90\nxterm-256color/truecolor/да/нет/нет\nготов");
    assert!(pane.fresh());
    assert_eq!(pane.ended(), None);
    pane.resize(24, 90).unwrap();
    assert!(!pane.fresh(), "размер тот же");
    pane.resize(10, 40).unwrap();
    wait_text(&pane, "10 40");
    wait("выход", || pane.ended().is_some());
    assert_eq!(pane.ended(), Some(7));
}

#[test]
fn the_last_line_of_an_ended_command_tells_why() {
    for (script, last) in
        [("echo ждём; echo 'No session found'; echo; exit 1", Some("No session found")), ("exit 1", None)]
    {
        let mut pane = Pane::open(&sh(script), 5, 40).unwrap();
        wait("выход", || pane.ended().is_some());
        assert_eq!(pane.last_line().as_deref(), last, "{script}");
    }
}

#[test]
fn keys_and_mouse_reach_a_real_shell() {
    let script = "stty raw -echo; printf '\\033[?1000h\\033[?1006hготов'; dd bs=1 count=20 2>/dev/null | od -An -tx1";
    let pane = Pane::open(&sh(script), 24, 80).unwrap();
    wait_text(&pane, "готов");
    for (code, modifiers) in
        [(KeyCode::Up, NONE), (KeyCode::Esc, NONE), (KeyCode::Char('c'), CTRL), (KeyCode::Char('ж'), NONE)]
    {
        pane.key(press(code, modifiers));
    }
    pane.key(press(KeyCode::Char('x'), ALT));
    pane.key(press(KeyCode::Enter, SHIFT));
    pane.mouse(mouse(MouseEventKind::Down(MouseButton::Left), 5, 5), Rect::new(3, 3, 80, 24));
    wait_text(&pane, "4d");
    let got = text(&pane).replace("готов", "").split_whitespace().collect::<Vec<_>>().join(" ");
    let mouse = "1b 5b 3c 30 3b 33 3b 33 4d";
    assert_eq!(got, format!("1b 5b 41 1b 03 d0 b6 1b 78 1b 0d {mouse}"));
}

#[test]
fn a_big_paste_arrives_whole_and_does_not_hold_the_screen() {
    let dir = tempfile::tempdir().unwrap();
    let big: String = (0..20_000).map(|n| format!("строка {n}\n")).collect();
    let want = format!("\x1b[200~{}\x1b[201~", big.replace('\n', "\r"));
    // Команда читает не сразу: до того вставка ждёт в стороне.
    let script = format!(
        "stty raw -echo; printf '\\033[?2004hготов'; sleep 0.5; head -c {} > got; printf '\\r\\nпринято'; sleep 60",
        want.len()
    );
    let pane = Pane::open(&Cmd { dir: dir.path().to_owned(), ..sh(&script) }, 24, 80).unwrap();
    wait_text(&pane, "готов");
    let since = Instant::now();
    pane.paste(&big);
    assert!(since.elapsed() < Duration::from_millis(400), "{:?}", since.elapsed());
    wait_text(&pane, "принято");
    assert!(std::fs::read(dir.path().join("got")).unwrap() == want.as_bytes(), "вставка дошла не вся");
}

#[test]
fn closing_ends_everything_on_the_terminal_and_spares_what_left_it() {
    let dir = tempfile::tempdir().unwrap();
    // Свой сеанс — как у фоновой службы Claude Code; `set -m` даёт фоновым свои группы. HUP второй не слушает.
    let script = "perl -e 'use POSIX; fork and exit; setsid; exec qw(sleep 120)' ; set -m
        sleep 121 & echo $! > group; (trap '' HUP; exec sleep 122) & echo $! > deaf
        cat > typed & echo $$ > self; echo готов; wait";
    let marked = script.replace("sleep 120)", "sleep 120.25)");
    let pane = Pane::open(&Cmd { dir: dir.path().to_owned(), ..sh(&marked) }, 24, 80).unwrap();
    wait_text(&pane, "готов");
    let pid = |name: &str| -> u32 { std::fs::read_to_string(dir.path().join(name)).unwrap().trim().parse().unwrap() };
    let ours = ["group", "deaf", "self"].map(pid);
    assert!(ours.iter().all(|p| alive(*p)));
    let since = Instant::now();
    drop(pane);
    assert!(since.elapsed() < Duration::from_secs(10), "{:?}", since.elapsed());
    wait("свои закончились", || !ours.iter().any(|p| alive(*p)));
    let left = Command::new("pgrep").args(["-f", "^sleep 120.25$"]).output().unwrap();
    let left = String::from_utf8(left.stdout).unwrap();
    assert!(!left.trim().is_empty(), "ушедший в свой сеанс работает дальше");
    for pid in left.split_whitespace() {
        Command::new("kill").arg(pid).status().unwrap();
    }
}

#[test]
fn closing_types_nothing_into_the_command() {
    let dir = tempfile::tempdir().unwrap();
    // На HUP команда не выходит сразу, а дочитывает ввод: так видно всё, что ей написали при закрытии.
    let script = "stty raw -echo; exec 3<&0; trap ': > hup' HUP; echo готов
        while :; do dd bs=1 count=1 <&3 >> typed 2>/dev/null; done";
    let pane = Pane::open(&Cmd { dir: dir.path().to_owned(), ..sh(script) }, 24, 80).unwrap();
    wait_text(&pane, "готов");
    pane.key(press(KeyCode::Char('a'), NONE));
    wait("буква", || std::fs::read(dir.path().join("typed")).is_ok_and(|t| t == b"a"));
    drop(pane);
    assert!(dir.path().join("hup").exists());
    assert_eq!(std::fs::read(dir.path().join("typed")).unwrap(), b"a");
}

#[test]
fn a_flood_and_an_unread_paste_do_not_hold_the_screen_or_the_closing() {
    let pane = Pane::open(&sh("stty raw -echo; echo готов; exec yes 漢字"), 24, 80).unwrap();
    wait_text(&pane, "漢字");
    pane.paste(&"x".repeat(1 << 20));
    let since = Instant::now();
    (0..50).for_each(|_| drop(text(&pane)));
    assert!(since.elapsed() < Duration::from_secs(10), "{:?}", since.elapsed());
    let since = Instant::now();
    drop(pane);
    assert!(since.elapsed() < Duration::from_secs(5), "{:?}", since.elapsed());
}

#[test]
fn what_cannot_start_is_an_error() {
    assert!(Pane::open(&Cmd { program: "no-such-program".into(), ..sh("") }, 24, 80).is_err());
    let error = Pane::open(&Cmd { dir: "/no/such/dir".into(), ..sh("") }, 24, 80).err().unwrap();
    assert_eq!(error.to_string(), "нет папки /no/such/dir");
}
