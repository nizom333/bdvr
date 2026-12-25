//! Что программа считает ключом или паролем, прежде чем отправить работу на сервер.
//!
//! Образцы складываются из кусков при выполнении: целиком в файле их остановила бы эта же проверка — и защита GitHub.

use std::time::{Duration, Instant};

use bdvr::bug::Secret;
use bdvr::leak;
use sha2::{Digest, Sha256};

/// Похоже на случайное: такое делает программа, а не человек.
const NOISE: &str =
    "q7Zt2Lm9Xc4Vb8Nk1Js6Hd3Gf5Rw0Ye2Ua7Tp4Kx8Qn1Bz6Mv3Cr9Fj5Wh0Sd2Ly7Eg4Po8Ti1Au6Nb3Xk9Vq5Zc0Rm2Hs7Jw4Df";
const HEX: &str = "3f9a1c7e5b2d8046af13c95e7b20d8463f0a91c7e5b2d8046bf13c95e7a20d84";

fn found(path: &str, text: &str) -> Vec<(usize, Secret)> {
    leak::find(path, text).into_iter().map(|hit| (hit.line, hit.kind)).collect()
}

/// Закрытый ключ этого вида, как его пишет программа: заголовок, тело и конец.
fn private_key(kind: &str) -> String {
    let (start, end) = (format!("-----BEGIN {kind}"), format!("-----END {kind}"));
    let body = [&NOISE[..64], &NOISE[30..94], &NOISE[4..44]].join("\n");
    format!("{start} KEY-----\n{body}\n{end} KEY-----\n")
}

/// Пароль, который мог придумать человек.
fn password() -> String {
    ["Zx81", "#kd02!"].concat()
}

#[test]
fn a_key_of_a_known_service_is_found_wherever_it_stands() {
    let upper = NOISE.to_uppercase();
    for (start, rest) in [
        ("ghp_", &NOISE[..36]),
        ("github_pat_", &NOISE[..82]),
        ("glpat-", &NOISE[..20]),
        ("xoxb-", &NOISE[..50]),
        ("AKIA", &upper[..16]),
        ("AIza", &NOISE[..35]),
        ("sk-ant-", &NOISE[..90]),
        ("sk-proj-", &NOISE[..80]),
        ("sk_live_", &NOISE[..24]),
        ("npm_", &NOISE[..36]),
        ("hf_", &NOISE[..34]),
        // Бот Telegram: номер и ключ через двоеточие.
        ("7234918056:AA", &NOISE[..33]),
    ] {
        let key = format!("{start}{rest}");
        for line in [
            key.clone(),
            format!("curl -H 'Authorization: Bearer {key}' https://api.example.com"),
            // Имя тоже обещает секрет, а находка всё равно одна.
            format!("const token = \"{key}\";"),
            format!(r#"{{"env":"A=1\n{key}\nB=2"}}"#),
        ] {
            assert_eq!(found("src/a.js", &format!("первая\n{line}\n")), [(2, Secret::Token)], "{line}");
        }
        let hits = leak::find("src/a.js", &format!("x = {key}"));
        assert_eq!(hits[0].value, key, "по значению узнают уже отправленное");
    }
}

#[test]
fn an_address_with_a_password_or_a_webhook_is_found() {
    let (long, code, digits) = (&NOISE[..24], &HEX[..16], "129837465019283746");
    let bot = format!("7234918056:AA{}", &NOISE[..33]);
    for (path, line, kind, value) in [
        ("src/db.js", format!("connect('postgres://shop:{long}@db.shop.uz:5432/shop')"), Secret::Url, long),
        // Знак `$` в адресе записан как `%24`.
        ("src/db.php", format!("$dsn = 'pgsql://shop:%24{long}@db.shop.uz/shop';"), Secret::Url, "%24"),
        ("deploy.sh", format!("git clone https://bot:{long}@gitlab.shop.uz/shop/api.git"), Secret::Url, long),
        ("hook.sh", format!("curl https://hooks.slack.com/services/T0AB1CD2E/B0FG3HI4J/{long}"), Secret::Webhook, long),
        (
            "bot.py",
            format!("url = 'https://discord.com/api/webhooks/{digits}/{}'", &NOISE[..68]),
            Secret::Webhook,
            &NOISE[..68],
        ),
        (
            "crm.php",
            format!("$url = 'https://shop.bitrix24.ru/rest/1/{code}/crm.lead.add.json';"),
            Secret::Webhook,
            code,
        ),
        // Портал на своём домене.
        ("crm.php", format!("$url = 'https://portal.shop.uz/rest/17/{code}/';"), Secret::Webhook, code),
        // Так адрес в JSON пишет PHP.
        ("crm.json", format!(r#"{{"url":"https:\/\/shop.bitrix24.ru\/rest\/1\/{code}\/"}}"#), Secret::Webhook, code),
        ("bot.php", format!("file_get_contents('https://api.telegram.org/bot{bot}/getMe');"), Secret::Token, &bot),
        ("sms.php", format!("$url = 'https://api.sms.uz/send?from=shop&api_key={long}&to=1';"), Secret::Url, long),
    ] {
        let hits = leak::find(path, &format!("\n{line}\n"));
        assert_eq!(hits.iter().map(|hit| (hit.line, hit.kind)).collect::<Vec<_>>(), [(2, kind)], "{path}: {line}");
        assert!(hits[0].value.starts_with(value) && !hits[0].value.contains('/'), "{path}: {line}");
    }
}

#[test]
fn a_secret_is_known_by_its_name() {
    let (long, own) = (&NOISE[..24], password());
    let jwt = format!("{}.{}.{}", &NOISE[..36], &NOISE[..100], &NOISE[40..83]);
    let uuid = [&HEX[..8], &HEX[8..12], &HEX[12..16], &HEX[16..20], &HEX[20..32]].join("-");
    for (path, line) in [
        ("src/config.php", format!("define('API_TOKEN', '{long}');")),
        ("src/config.ts", format!("export const apiKey: string = \"{long}\"")),
        ("src/config.rs", format!("const API_KEY: &'static str = \"{long}\";")),
        ("src/config.py", format!("SECRET_KEY = '{HEX}'")),
        ("config.json", format!(r#"{{"id": 7, "client_secret": "{long}"}}"#)),
        ("src/db.php", format!("$dbPass = '{long}';")),
        ("src/mail.php", format!("'pass' => '{long}',")),
        // `public` здесь — слово языка, а не открытый ключ.
        ("app/Sms.php", format!("    public const API_TOKEN = '{long}';")),
        ("app/Sms.php", format!("    public static $apiKey = '{long}';")),
        ("Pay.java", format!("    public static final String API_KEY = \"{long}\";")),
        // Имя — соседний аргумент, вызов или стоит перед вызовом.
        ("app/Set.php", format!("Option::set('shop.api', 'secret_key', '{long}');")),
        ("app/Pay.php", format!("Stripe::setApiKey('{long}');")),
        ("config/services.php", format!("'sms' => env('SMS_TOKEN', '{long}'),")),
        ("config/services.php", format!("'token' => env('SMS', '{long}'),")),
        ("config/services.php", format!("'token' => getenv('SMS') ?: '{long}',")),
        ("config/services.php", format!("'token' => $_ENV['SMS'] ?? '{long}',")),
        ("src/api.js", format!("headers: {{ Authorization: 'Bearer {long}' }}")),
        // Ключи с точками, без заглавных и с приставкой.
        ("src/base.js", format!("const SERVICE_TOKEN = '{jwt}'")),
        ("config/services.php", format!("'api_key' => '{uuid}',")),
        ("config/services.php", format!("'mailgun_secret' => 'key-{}',", &HEX[..32])),
        ("config/services.php", format!("'access_token' => '{}',", NOISE[..36].to_lowercase())),
        // Настройки, где значения пишут без кавычек.
        ("deploy/values.yaml", format!("  jwt_secret: {long}")),
        ("docker-compose.yml", format!("      - API_TOKEN={long} # боевой")),
        ("deploy.sh", format!("export API_TOKEN={long}")),
        ("Dockerfile", format!("ENV API_TOKEN={long}")),
        (".npmrc", format!("//npm.shop.uz/:_authToken={long}")),
        // Здесь пароль и ключ настоящие, даже если их придумал человек.
        (".env", format!("DB_PASSWORD={own}")),
        (".env", format!("DB_PASS={own} # боевая")),
        (".env", format!("DB_PASSWORD=\"{own}\" # боевая")),
        (".env", format!("APP_SALT={long}")),
        ("api/.env.production", format!("export STRIPE_KEY=\"{long}\"")),
        ("mysql.env", format!("MYSQL_PASSWORD={own}")),
        (".envrc", format!("export API_TOKEN={long}")),
        (".env.production", format!("VITE_API_SECRET={long}")),
        ("bitrix/.settings.php", format!("'password' => '{own}',")),
        ("bitrix/.settings.php", format!("'crypto' => array('value' => array('crypto_key' => '{}')),", &HEX[..32])),
        ("bitrix/php_interface/dbconn.php", format!("$DBPassword = \"{own}\";")),
        ("wp-config.php", format!("define( 'NONCE_KEY', '{own}{long}' );")),
    ] {
        assert_eq!(found(path, &format!("\n{line}\n")), [(2, Secret::Assigned)], "{path}: {line}");
    }
}

/// Случайный пароль полон знаков, которые бывают и в подстановках: из-за одного `$` или скобки его не пропускают.
#[test]
fn a_random_password_is_found_whatever_signs_it_has() {
    let signs = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!@#$%^&*()";
    let mut seed = 7_u64;
    let mut next = || {
        // Своё случайное: одни и те же пароли при каждом запуске.
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        char::from(signs[usize::try_from(seed >> 33).unwrap() % signs.len()])
    };
    for (path, start, end) in [(".env", "DB_PASSWORD=\"", "\""), ("bitrix/.settings.php", "'password' => '", "',")] {
        let missed: Vec<String> = (0..1000)
            .map(|_| (0..16).map(|_| next()).collect::<String>())
            .filter(|password| found(path, &format!("{start}{password}{end}")).is_empty())
            .collect();
        assert!(missed.len() < 10, "{path}: мимо прошли {} из 1000: {missed:?}", missed.len());
    }
}

/// Сжатый код и данные — одна строка на мегабайты: читать её с начала для каждого значения — это минуты.
#[test]
fn a_file_of_one_long_line_is_read_at_once() {
    let many = |part: &str| part.repeat((1 << 20) / part.len());
    let key = format!("apiKey:\"{}\"", &NOISE[..24]);
    for part in [
        "\"каталог\",".to_owned(),
        format!("{{\"id\":\"{}\"}},", &NOISE[30..54]),
        "https://shop.uz/каталог,".to_owned(),
    ] {
        let started = Instant::now();
        assert_eq!(found("dist/app.js", &format!("{} {key}", many(&part))), [(1, Secret::Assigned)], "{part}");
        assert!(started.elapsed() < Duration::from_secs(10), "{part}: {:?}", started.elapsed());
    }
    // Начало ключа, которое повторяется без конца.
    let started = Instant::now();
    assert_eq!(found("a.txt", &"SG.".repeat(80_000)), []);
    assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
    // Выгрузка данных: ключей в строке десятки тысяч, и все разные.
    let all: String =
        (0..50_000).map(|n| format!("{{\"api_token\":\"{:x}\"}},", Sha256::digest(n.to_string()))).collect();
    let started = Instant::now();
    assert!(found("data.json", &all).len() > 49_000);
    assert!(started.elapsed() < Duration::from_secs(15), "{:?}", started.elapsed());
}

#[test]
fn a_private_key_is_found_with_its_body() {
    for kind in ["RSA PRIVATE", "OPENSSH PRIVATE", "EC PRIVATE", "PRIVATE"] {
        let key = private_key(kind);
        assert_eq!(found("id_rsa", &key), [(1, Secret::PrivateKey)], "{key}");
        // Так он лежит в файле сервисного аккаунта.
        let json = format!("{{\n\"private_key\": \"{}\"}}", key.replace('\n', "\\n"));
        assert_eq!(found("google.json", &json), [(2, Secret::PrivateKey)], "{json}");
        // А так — в окружении; это одна находка, хотя секрет обещает и имя.
        let line = format!("JWT_PRIVATE_KEY=\"{}\"", key.replace('\n', "\\n"));
        assert_eq!(found(".env", &line), [(1, Secret::PrivateKey)], "{line}");
    }
    // Хранилище ключей прочесть нельзя: его выдаёт имя.
    for store in ["android/release.keystore", "cert.p12", "CERT.PFX"] {
        assert_eq!(found(store, "\u{0}"), [(0, Secret::PrivateKey)], "{store}");
    }
}

/// Каждая лишняя находка остановила бы отправку и научила бы человека не читать предупреждения.
#[test]
fn what_only_looks_like_a_secret_holds_nothing() {
    let head = ["-----BEGIN RSA PRIVATE", " KEY-----"].concat();
    let key = |rest: &str| ["gh", "p_", rest].concat();
    let (long, own) = (&NOISE[..24], password());
    for (path, text) in [
        // Код, который сам такие ключи ищет или проверяет.
        ("src/find.rs", format!("if text.contains(\"{head}\") {{")),
        ("src/find.rs", format!("let start = \"{}\";", key(""))),
        ("src/find.js", "const url = /^https?:\\/\\/([^:]+):([^@]+)@(.+)$/".to_owned()),
        ("src/find.py", "URL = '://([^:/]+):([^@/]+)@db.shop.uz'".to_owned()),
        // Ссылка на картинку: её и дают всем.
        ("a.html", format!("<img src=\"https://img.shop.uz/a.png?alt=media&token={long}\">")),
        // Заглушки и примеры.
        ("README.md", format!("export GITHUB_TOKEN={}", key(&"x".repeat(36)))),
        ("README.md", ["AKIA", "IOSFODNN7EXAMPLE"].concat()),
        ("tests/a.js", "password: 'changeme'".to_owned()),
        ("tests/a.js", "password: 'Qwerty2024'".to_owned()),
        ("src/a.js", "postgres://shop:password@db.shop.uz/shop".to_owned()),
        ("src/a.js", "postgres://shop:********@db.shop.uz/shop".to_owned()),
        (
            "crest.php",
            "define('C_REST_WEB_HOOK_URL','https://xxx.bitrix24.ru/rest/1/douasdqdsxSWgc3mgc1/');".to_owned(),
        ),
        // До этой базы из сети не дойти.
        ("src/a.js", format!("postgres://shop:{long}@localhost:5432/shop")),
        ("docker-compose.yml", format!("DATABASE_URL: postgres://shop:{long}@db:5432/shop")),
        // Подстановки: сам секрет лежит не здесь.
        ("deploy.sh", "https://bot:${GITLAB_TOKEN}@gitlab.shop.uz/shop.git".to_owned()),
        ("src/db.php", "\"mysql://$user:$dbPassword@db.shop.uz/shop\"".to_owned()),
        (".github/workflows/ci.yml", "token: ${{ secrets.NPM_TOKEN }}".to_owned()),
        ("src/a.py", "token = os.environ['SHOP_TOKEN']".to_owned()),
        ("src/a.php", "$h = \"Authorization: Bearer $accessToken\";".to_owned()),
        (".env", "DB_PASSWORD=".to_owned()),
        (".env", "DB_PASSWORD= # впишите свой".to_owned()),
        (".env", "DB_PASSWORD=${SHOP_PASSWORD}".to_owned()),
        (".env", "DB_PASSWORD=\"{{ shop_db_password }}\"".to_owned()),
        (".env", "TOKEN_NAME=SHOP_SESSION_NAME".to_owned()),
        (".env", "XSRF_TOKEN_NAME=xsrfTokenName".to_owned()),
        ("bitrix/.settings.php", "'password' => \"$dbUserPassword\",".to_owned()),
        ("bitrix/.settings.php", "'password' => 'At least 8 characters, one digit',".to_owned()),
        // Образцы окружения с придуманным паролем.
        (".env.example", format!("DB_PASSWORD={own}")),
        ("example.env", format!("DB_PASSWORD={own}")),
        (".env.unit-tests", format!("APP_KEY=base64:{long}")),
        // Имена, суммы и адреса: случайные на вид, но ничего не открывают.
        ("src/a.ts", "const tokenKind = 'PasswordResetTokenExpired2'".to_owned()),
        ("src/a.js", "[\"crypto_box_SECRETKEYBYTES\",\"crypto_sign_ed25519_SEEDBYTES\"]".to_owned()),
        ("src/a.ts", format!("const id = '{long}'")),
        ("src/a.ts", format!("const bypass = '{long}'")),
        ("Cargo.lock", format!("checksum = \"{HEX}\"")),
        ("web/pay.ts", format!("const tokenAddress = '0x{}'", &HEX[..40])),
        // В сжатом коде имя перед `=` относится к другому значению.
        ("dist/a.js", format!("{{token=x}},{{id:\"{long}\"")),
        // Эти ключи видны всем и сами.
        ("src/a.ts", format!("publicKey: '{long}'")),
        ("src/a.ts", format!("const recaptchaSiteKey = '{long}', siteToken = pageToken")),
        (".env", format!("STRIPE_KEY={}{long}", ["pk", "_live_"].concat())),
        (".env.production", format!("VITE_YANDEX_MAPS_API_KEY={long}")),
        (".env.production", format!("REACT_APP_GOOGLE_MAPS_API_KEY={}{}", ["AI", "za"].concat(), &NOISE[..35])),
        // Такой ключ Android ставит всем один и тот же.
        ("android/app/debug.keystore", "\u{0}".to_owned()),
        // Двоичный файл: рядом оказались адрес посредника и почта.
        ("bin/app", format!("http://proxy.shop.uz:8080\u{0}{long}\u{0}admin@shop.uz")),
    ] {
        assert_eq!(found(path, &text), [], "{path}: {text}");
    }
}
