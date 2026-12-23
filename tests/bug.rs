//! Чистые части `bdvr bug`: чужой текст, секреты, последняя ошибка, поиск файлов.

use std::fs;
use std::process::Command;

use bdvr::bug::{self, HIDDEN};

#[test]
fn control_characters_and_terminal_codes_are_removed() {
    let dirty = "a\x1b[31mred\x1b[0m\x07\r\n\u{202e}b\u{200b}\tc\x1b]0;title\x07d";
    assert_eq!(bug::clean(dirty), "ared\nb\tcd");
}

#[test]
fn lines_that_look_like_secrets_are_cut() {
    let secret = [
        "password=hunter2",
        "DB_PASSWORD: \"s3cr3t-value\"",
        "{\"api_key\": \"abcd1234\"}",
        "export STRIPE_SECRET_KEY=sk_live_abc123",
        "Authorization: Bearer abcdef123456",
        "curl -H 'Bearer abcdef1234567890'",
        "cookie: session=deadbeef99",
        "token => 'abcdef'",
        "пароль: qwerty12",
        "postgres://admin:pa55@db:5432/shop",
        "got ghp_abcdefghijklmnopqrstuvwxyz0123456789 back",
        "key AKIAIOSFODNN7EXAMPLE",
        "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl",
        "bot 123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw",
        "value wJalrXUtnFEMIK7MDENGbPxRfiCYEXAMPLEKEY9",
        "run --password hunter22 now",
    ];
    for line in secret {
        assert_eq!(bug::redact(line), HIDDEN, "{line}");
    }
    let pem = "до\n-----BEGIN RSA PRIVATE KEY-----\nMIIEow\nabc\n-----END RSA PRIVATE KEY-----\nпосле";
    assert_eq!(bug::redact(pem), format!("до\n{HIDDEN}\n{HIDDEN}\n{HIDDEN}\n{HIDDEN}\nпосле"));
}

#[test]
fn ordinary_error_lines_are_kept() {
    let kept = [
        "error: unexpected token: }",
        "tokenizer: failed to read",
        "SyntaxError: Unexpected token '<' at position 0",
        "missing primary_key: id",
        "at src/cart/total.rs:12:5",
        "commit 9a7f6de0c1b2a3d4e5f60718293a4b5c6d7e8f90",
        "https://example.com:8080/path?x=1",
        "пароль не подходит",
        "thread 'main' panicked at src/main.rs:3:5:",
    ];
    for line in kept {
        assert_eq!(bug::redact(line), line);
    }
}

#[test]
fn the_last_error_of_a_log_is_taken_with_its_trace() {
    let python = "INFO start\nERROR old one\nINFO next\nTraceback (most recent call last):\n  File \"shop/pay.py\", line 3, in pay\n    charge()\nValueError: bad sum\nINFO bye";
    assert_eq!(
        bug::last_error(python),
        "Traceback (most recent call last):\n  File \"shop/pay.py\", line 3, in pay\n    charge()\nValueError: bad sum"
    );
    let rust = "ok\nthread 'main' panicked at src/a.rs:3:5:\nindex out of bounds\nnote: run with RUST_BACKTRACE=1\n\ntest result: ok. 5 passed; 0 failed";
    assert_eq!(
        bug::last_error(rust),
        "thread 'main' panicked at src/a.rs:3:5:\nindex out of bounds\nnote: run with RUST_BACKTRACE=1"
    );
    // Ошибки не видно — конец лога; пустой лог — пусто.
    let quiet: String = (1..=30).map(|n| format!("line {n}\n")).collect();
    let tail = bug::last_error(&quiet);
    assert!(tail.starts_with("line 11\n") && tail.ends_with("line 30"), "{tail}");
    assert_eq!(bug::last_error("\n\n"), "");
    // Секрет в строке с ошибкой вырезан, а блок всё равно найден.
    assert_eq!(bug::last_error("a\nError: password=hunter2\nb"), HIDDEN);
    // Длинное ограничено.
    let long = format!("Error: {}\n{}", "x ".repeat(1000), "  at f()\n".repeat(200));
    let cut = bug::last_error(&long);
    assert!(cut.lines().count() <= 40 && cut.lines().all(|l| l.chars().count() <= 301), "{}", cut.len());
}

#[test]
fn files_are_found_by_paths_and_names_without_quotes() {
    let dir = tempfile::tempdir().unwrap();
    let git =
        |args: &[&str]| assert!(Command::new("git").arg("-C").arg(dir.path()).args(args).status().unwrap().success());
    git(&["init", "-q"]);
    for (file, body) in [
        ("shop/pay.py", "def charge_card():\n    pass\n"),
        ("shop/cart.py", "class CartTotal:\n    pass\n"),
        ("docs/other.md", "nothing\n"),
    ] {
        fs::create_dir_all(dir.path().join(file).parent().unwrap()).unwrap();
        fs::write(dir.path().join(file), body).unwrap();
    }
    git(&["add", "."]);
    let files = |text: &str| bug::find(dir.path(), text).into_iter().map(|f| f.path).collect::<Vec<_>>();
    assert_eq!(files("File \"/home/u/proj/shop/pay.py\", line 3"), ["shop/pay.py"]);
    assert_eq!(files("см. pay.py:12 и CartTotal"), ["shop/pay.py", "shop/cart.py"]);
    assert_eq!(bug::find(dir.path(), "в charge_card() падает")[0].names, ["charge_card"]);
    assert!(files("кнопка не нажимается, unknown_thing").is_empty());
}

#[test]
fn the_version_is_read_from_the_manifest() {
    let cargo = "[dependencies]\nx = { version = \"9\" }\n[package]\nname = \"a\"\nversion = \"1.2.3\"\n";
    assert_eq!(bug::version("Cargo.toml", cargo).as_deref(), Some("1.2.3"));
    assert_eq!(bug::version("Cargo.toml", "[package]\nversion.workspace = true\n"), None);
    assert_eq!(bug::version("package.json", "{\"version\": \"0.4.0\"}").as_deref(), Some("0.4.0"));
    assert_eq!(bug::version("pyproject.toml", "[project]\nversion = '2.0'\n").as_deref(), Some("2.0"));
    assert_eq!(bug::version("VERSION", "3.1\n").as_deref(), Some("3.1"));
    assert_eq!(bug::version("VERSION", "\n"), None);
}

#[test]
fn secrets_that_slipped_past_the_first_patterns_are_cut() {
    let secret = [
        "secretAccessKey: abcdefgh1234",
        "AccountKey=abcdefgh1234;EndpointSuffix=x",
        "SharedAccessKey=abcdefgh1234",
        "privateKey = \"abcdefgh\"",
        "passphrase: correct-horse",
        "got wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY back",
        "https://abc123def456@github.com/a/b.git",
        "postgres://admin:pa/55@db/shop",
    ];
    for line in secret {
        assert_eq!(bug::redact(line), HIDDEN, "{line}");
    }
    for line in ["https://unpkg.com/react@18.2.0/index.js:3", "http://localhost:3000/users/a@b.com"] {
        assert_eq!(bug::redact(line), line);
    }
}

#[test]
fn every_invisible_character_is_removed() {
    let hidden = "pass\u{ad}wo\u{34f}rd\u{61c}\u{180e}\u{2064}\u{206a}\u{fe0f}\u{fff9}\u{e0041}\u{e007f}=x";
    assert_eq!(bug::clean(hidden), "password=x");
}

#[test]
fn only_a_version_is_read_as_a_version() {
    assert_eq!(bug::version("VERSION", "1.2.0-rc.1+build5").as_deref(), Some("1.2.0-rc.1+build5"));
    assert_eq!(bug::version("VERSION", "-----BEGIN OPENSSH PRIVATE KEY-----"), None);
    assert_eq!(bug::version("VERSION", "machine host password hunter2"), None);
}

#[test]
fn random_keys_inside_paths_and_broken_urls_are_cut() {
    let secret = [
        "GET https://api.shop.io/hooks/Ab3dEf6hIj9kLm2nOp5qRs8tUv1wXy4z failed",
        "got Ab3dEf6hIj9kLm2n/Op5qRs8tUv1wXy4z+Ab3dEf6hIj9kLm2n/Op5qRs8tUv1wXy4z== back",
        "KEY=wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY.",
        "postgres://admin:12/pw@db/shop",
        "postgres://admin:/pw@db/shop",
        "https://admin:12/pw@db/shop",
    ];
    for line in secret {
        assert_eq!(bug::redact(line), HIDDEN, "{line}");
    }
    for line in
        ["https://cdn.shop.io:443/npm/react@18/x.js", "http://127.0.0.1:80/a@b", "at /srv/app/src/cart/total.rs:5"]
    {
        assert_eq!(bug::redact(line), line);
    }
}

#[test]
fn bot_webhook_and_urlsafe_keys_are_cut() {
    let secret = [
        "POST https://api.telegram.org/bot123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw/sendMessage",
        "https://hooks.slack.com/services/T00000000/B00000000/abcdefgh",
        "https://discord.com/api/webhooks/1234567890/abcdefgh",
        "GET /v1/reset/Ab3-dEf6h_Ij9kLm2nOp5qRs8-tUv1wXy4z",
        "got /Ab3dEf6hIj9kLm2nOp5qRs/tUv1wXy4zAb3dEf6hIj back",
        "got Ab3dEf6hIj9kLm2n/Op5qRs8tUv1wXy4z+Ab3d= back",
    ];
    for line in secret {
        assert_eq!(bug::redact(line), HIDDEN, "{line}");
    }
    for line in [
        "--- FAIL: TestCheckout_WithEmptyCart_Returns400Error",
        "at /home/User2/Projects/ShopApp/handlers/PaymentHandler",
    ] {
        assert_eq!(bug::redact(line), line);
    }
}

#[test]
fn keys_after_a_sign_and_every_webhook_form_are_cut() {
    let key = "Ab3-dEf6h_Ij9kLm2nOp5qRs8-tUv1wXy4z";
    let secret = [
        format!("GET /cb?sig={key} 401"),
        format!("code={key}"),
        format!("id:{key}"),
        format!("got {key}== back"),
        "https://hooks.slack.com/triggers/T000/123/abcdefgh".into(),
        "https://hooks.slack.com/workflows/T000/A000/abcdefgh".into(),
        "https://discord.com/api/v10/webhooks/1234567890/abcdefgh".into(),
    ];
    for line in secret {
        assert_eq!(bug::redact(&line), HIDDEN, "{line}");
    }
}

#[test]
fn three_bugs_of_a_month_in_one_file_point_at_the_cause() {
    let now: jiff::Timestamp = "2026-12-24T00:00:00Z".parse().unwrap();
    let report = |id: &str, kind: &str, closed: Option<&str>, files: &str| {
        let status = if closed.is_some() { "closed" } else { "open" };
        serde_json::json!({"id": id, "issue_type": kind, "status": status, "closed_at": closed,
            "description": format!("## Where to look\n{files}\n")})
    };
    let issues: Vec<bdvr::model::Issue> = serde_json::from_value(serde_json::json!([
        report("a", "bug", None, "- `pay.rs`\n- `pay.rs:4`\n- `mail.rs`"),
        report("b", "bug", Some("2026-11-24T00:00:00Z"), "- `pay.rs`\n- `mail.rs`"),
        report("c", "bug", Some("2026-11-23T23:59:59Z"), "- `mail.rs`"),
        report("d", "bug", None, "- `pay.rs`"),
        report("e", "task", None, "- `mail.rs`"),
    ]))
    .unwrap();
    let found = bug::repeated(&issues, now);
    assert_eq!(found, [("pay.rs".to_owned(), vec!["a".to_owned(), "b".into(), "d".into()])].into());
    assert!(bug::repeated(&issues[..2], now).is_empty());
    assert!(bug::repeated(&[], now).is_empty());
}
