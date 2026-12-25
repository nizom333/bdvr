//! Ключи и пароли в том, что собирается уйти на сервер. Отправленное назад не забрать, поэтому перед отправкой
//! программа сама читает всё, чего на сервере ещё нет.
//!
//! В тексте задачи (`bug::find_secret`) лишний вопрос ничего не стоит, а здесь он остановил бы отправку. Поэтому
//! узнаётся только то, что в коде ни с чем не спутать, а заглушки из примеров и тестов пропускаются.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use anyhow::{Context, Result, ensure};

use crate::bug::Secret;
use crate::study::is_test;
use crate::work::Work;

/// Столько байтов содержимого читается за раз; больший файл — один.
const PORTION: usize = 16 << 20;

/// Имя значения и конец адреса ищутся не дальше, байтов. Сжатый код — одна строка на мегабайты, и просматривать её всю
/// для каждой кавычки и каждого адреса — это минуты.
const NEAR: usize = 2000;

/// Где в отправляемом нашлось похожее на секрет. Самого значения здесь нет: это уходит в ленту и уведомление.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leak {
    pub place: Place,
    pub kind: Secret,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    File {
        path: String,
        /// С единицы; ноль — файл и есть хранилище ключей.
        line: usize,
        /// Прежний вид файла: в нынешнем этого уже нет, а в истории ветки осталось.
        past: Option<String>,
    },
    /// Текст коммита.
    Commit(String),
    /// Текст тега.
    Tag,
}

/// То, что уйдёт на сервер.
struct Object<'a> {
    id: &'a str,
    place: Place,
    size: usize,
}

impl Object<'_> {
    /// Имя файла и текст, в котором ищут. У коммита и тега — без служебного: оно до пустой строки.
    fn said<'t>(&self, text: &'t str) -> (&str, &'t str) {
        match &self.place {
            Place::File { path, .. } => (path, text),
            Place::Commit(_) | Place::Tag => ("", text.split_once("\n\n").map_or("", |(_, message)| message)),
        }
    }
}

struct Found<'a> {
    leak: Leak,
    /// Пусто — секрет сам файл.
    value: String,
    /// Номер объекта.
    id: &'a str,
}

/// Похожее на ключи и пароли во всём, что добавит на сервер отправка `what`; `there` — вершины, которые там уже есть.
/// Читаются сами объекты, а не разница коммитов: её прячет атрибут `-diff`, а правка внутри слияния в ней не видна.
/// Убранное следующим же коммитом найдётся тоже: в истории оно уйдёт. Первым — то, что есть и сейчас, последними — тесты.
pub fn unsent(work: &Work, what: &str, there: &[String]) -> Result<Vec<Leak>> {
    // О чужой вершине здесь могут и не знать: `--ignore-missing` её пропустит, и посмотрим мы больше, а не меньше.
    let ask = std::iter::once(format!("{what}\n")).chain(there.iter().map(|tip| format!("^{tip}\n"))).collect();
    let listed = text(&work.feed(&["rev-list", "--objects", "--boundary", "--ignore-missing", "--stdin"], ask)?);
    let (edge, new): (Vec<&str>, Vec<&str>) = listed.lines().partition(|line| line.starts_with('-'));
    let mut found: Vec<Found> = Vec::new();
    // Одно значение в разных версиях файла — одна находка, самая новая: git перечисляет объекты с последнего коммита.
    let mut seen = HashSet::new();
    read(work, &new, |object, text| {
        let (path, text) = object.said(text);
        for Hit { line, kind, value } in find(path, text) {
            if seen.insert(if value.is_empty() { path.to_owned() } else { value.clone() }) {
                let mut place = object.place.clone();
                if let Place::File { line: at, .. } = &mut place {
                    *at = line;
                }
                found.push(Found { leak: Leak { place, kind }, value, id: object.id });
            }
        }
    })?;
    let edge: Vec<&str> = edge.into_iter().map(|line| &line[1..]).collect();
    forget_same(work, there, &mut found)?;
    forget_moved(work, &edge, &mut found)?;
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let now = text(&work.feed(&["ls-tree", "-r", "--full-tree", what], String::new())?);
    let now: HashSet<&str> = now.lines().filter_map(|line| line.split(['\t', ' ']).nth(2)).collect();
    for Found { leak, id, .. } in &mut found {
        if let Place::File { past, .. } = &mut leak.place {
            *past = (!now.contains(id)).then(|| id[..8].to_owned());
        }
    }
    found.sort_by_key(|Found { leak, .. }| match &leak.place {
        Place::File { path, line, past } => (is_test(path), past.is_some(), path.clone(), *line),
        Place::Commit(_) | Place::Tag => (false, false, String::new(), 0),
    });
    Ok(found.into_iter().map(|found| found.leak).collect())
}

/// Забывает то, что на сервере уже есть или было в этих же файлах: правка рядом с давно отправленным значением, откат и та
/// же работа на другой ветке ничего нового не выдают.
fn forget_same(work: &Work, there: &[String], found: &mut Vec<Found>) -> Result<()> {
    let path = |found: &Found| match &found.leak.place {
        Place::File { path, .. } => Some(path.clone()),
        Place::Commit(_) | Place::Tag => None,
    };
    let paths: BTreeSet<String> = found.iter().filter_map(path).collect();
    if there.is_empty() || paths.is_empty() {
        return Ok(());
    }
    let tips = there.iter().map(|tip| format!("{tip}\n"));
    let paths = paths.iter().map(|path| format!(":(top,literal){path}\n"));
    let ask = tips.chain(["--\n".to_owned()]).chain(paths).collect();
    let args = ["rev-list", "--objects", "--full-history", "--ignore-missing", "--stdin"];
    let listed = text(&work.feed(&args, ask)?);
    let files: Vec<&str> = listed.lines().filter(|line| line.contains(' ')).collect();
    read(work, &files, |object, text| {
        let (path, text) = object.said(text);
        let was: HashSet<String> = find(path, text).into_iter().map(|hit| hit.value).collect();
        found.retain(|Found { value, id, .. }| if value.is_empty() { *id != object.id } else { !was.contains(value) });
    })
}

/// Забывает то, что в коммитах `edge`, от которых отошли новые, есть в любом файле: значение перенесли.
fn forget_moved(work: &Work, edge: &[&str], found: &mut Vec<Found>) -> Result<()> {
    /// `git grep` сверяет каждую строку с каждым значением: с тысячами их это минуты.
    const MOST: usize = 200;
    let values: Vec<&str> = found.iter().map(|found| found.value.as_str()).filter(|value| !value.is_empty()).collect();
    if edge.is_empty() || values.is_empty() || values.len() > MOST {
        return Ok(());
    }
    let ask = values.iter().map(|value| format!("{value}\n{}\n", value.replace('/', "\\/"))).collect();
    // Только сами значения: номера строк и цвет бывают включены в настройках человека. Подмодуль — другой репозиторий:
    // лежащее в нём этот сервер не видел.
    let bare = ["--no-line-number", "--no-column", "--no-color", "--no-recurse-submodules"];
    let args = [&["grep", "-h", "-o", "-a", "-F", "-f", "-"][..], &bare].concat();
    // Вводом, а не аргументом: аргументы программ видны всем в списке процессов.
    let sent = work.feed(&[&args[..], edge, &["--", ":/"]].concat(), ask)?;
    let sent = unescaped(&text(&sent)).into_owned();
    let sent: HashSet<&str> = sent.lines().collect();
    found.retain(|found| !sent.contains(found.value.as_str()));
    Ok(())
}

/// Читает объекты, перечисленные `git rev-list --objects`.
fn read<'a>(work: &Work, listed: &[&'a str], mut take: impl FnMut(&Object<'a>, &str)) -> Result<()> {
    if listed.is_empty() {
        return Ok(());
    }
    let named: Vec<(&'a str, &str)> = listed.iter().map(|line| line.split_once(' ').unwrap_or((line, ""))).collect();
    for part in portions(&sized(work, &named)?) {
        let ids = part.iter().map(|object| format!("{}\n", object.id)).collect();
        let out = work.feed(&["cat-file", "--batch"], ids)?;
        let mut rest = out.as_slice();
        for object in part {
            // «<номер> <вид> <размер>» с новой строки, само содержимое и ещё один перевод строки.
            let head = rest.iter().position(|b| *b == b'\n').context("ответ git cat-file оборван")? + 1;
            let body = rest.get(head..head + object.size).context("ответ git cat-file оборван")?;
            rest = rest.get(head + object.size + 1..).unwrap_or_default();
            take(object, &String::from_utf8_lossy(body));
        }
    }
    Ok(())
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Размеры новых объектов; папки не нужны: имена файлов уже известны.
fn sized<'a>(work: &Work, new: &[(&'a str, &'a str)]) -> Result<Vec<Object<'a>>> {
    let ids = new.iter().map(|(id, _)| format!("{id}\n")).collect();
    let out = work.feed(&["cat-file", "--batch-check=%(objecttype) %(objectsize)"], ids)?;
    let out = String::from_utf8_lossy(&out);
    ensure!(out.lines().count() == new.len(), "git cat-file ответил не обо всех объектах");
    let mut all = Vec::new();
    for ((id, path), line) in new.iter().zip(out.lines()) {
        let (kind, size) = line.split_once(' ').with_context(|| format!("git cat-file: {line}"))?;
        let place = match kind {
            "tree" => continue,
            "commit" => Place::Commit(id[..8].to_owned()),
            "tag" => Place::Tag,
            _ => Place::File { path: (*path).to_owned(), line: 0, past: None },
        };
        let size = size.parse().with_context(|| format!("git cat-file: {id} {line}"))?;
        all.push(Object { id, place, size });
    }
    Ok(all)
}

/// Куски подряд, каждый не больше `PORTION`: история целого проекта в памяти не нужна.
fn portions<'a, 'b>(all: &'b [Object<'a>]) -> Vec<&'b [Object<'a>]> {
    let mut parts = Vec::new();
    let (mut from, mut size) = (0, 0);
    for (at, object) in all.iter().enumerate() {
        if at > from && size + object.size > PORTION {
            parts.push(&all[from..at]);
            (from, size) = (at, 0);
        }
        size += object.size;
    }
    parts.push(&all[from..]);
    parts
}

/// Похожее на ключ или пароль.
#[derive(Clone, PartialEq, Eq)]
pub struct Hit {
    /// Номер строки с единицы; ноль — сам файл и есть ключ.
    pub line: usize,
    pub kind: Secret,
    /// По значению узнают уже отправленное. Показывать его нельзя: сообщение само стало бы утечкой.
    pub value: String,
}

/// Бывает ли такой знак в ключе.
type Fits = fn(u8) -> bool;

/// Начало ключа, сколько знаков за ним самое меньшее и какие. Из правил gitleaks (`config/gitleaks.toml`,
/// 25.12.2026).
const KEYS: &[(&str, usize, Fits)] = &[
    ("ghp_", 36, plain),
    ("gho_", 36, plain),
    ("ghu_", 36, plain),
    ("ghs_", 36, plain),
    ("ghr_", 36, plain),
    ("github_pat_", 82, wide),
    ("glpat-", 20, wide),
    ("gldt-", 20, wide),
    ("glrt-", 20, wide),
    ("glptt-", 40, plain),
    ("gloas-", 64, wide),
    ("glagent-", 50, wide),
    ("glsoat-", 20, wide),
    ("glcbt-", 20, wide),
    ("glft-", 20, wide),
    ("glimt-", 25, wide),
    ("glffct-", 20, wide),
    ("GR1348941", 20, wide),
    ("xoxb-", 24, wide),
    ("xoxp-", 24, wide),
    ("xoxa-", 24, wide),
    ("xoxr-", 24, wide),
    ("xoxs-", 24, wide),
    ("xoxe-", 24, wide),
    ("xapp-", 24, wide),
    ("AKIA", 16, capital),
    ("ASIA", 16, capital),
    ("AIza", 35, wide),
    ("sk-ant-", 80, wide),
    ("sk-proj-", 74, wide),
    ("sk-svcacct-", 74, wide),
    ("sk-admin-", 74, wide),
    ("sk-", 32, plain),
    ("sk_live_", 20, plain),
    ("rk_live_", 20, plain),
    ("npm_", 36, plain),
    ("pypi-AgEI", 50, wide),
    ("hf_", 34, plain),
    ("dop_v1_", 64, plain),
    ("doo_v1_", 64, plain),
    ("dor_v1_", 64, plain),
    ("SG.", 66, dotted),
    ("shpat_", 32, plain),
    ("shpca_", 32, plain),
    ("shppa_", 32, plain),
    ("shpss_", 32, plain),
    ("glsa_", 41, wide),
    ("glc_", 32, plain),
    ("sntryu_", 64, plain),
    ("sntrys_", 40, wide),
    ("xkeysib-", 81, wide),
    ("HRKU-AA", 58, wide),
    ("pscale_tkn_", 32, dotted),
    ("pscale_pw_", 32, dotted),
    ("rubygems_", 48, plain),
    ("lin_api_", 40, plain),
    ("ntn_", 46, plain),
    ("dapi", 32, plain),
    ("hvs.", 90, wide),
    ("pplx-", 48, plain),
    ("AQVN", 35, wide),
    ("PMAK-", 59, wide),
    ("AGE-SECRET-KEY-1", 58, capital),
];

fn plain(b: u8) -> bool {
    b.is_ascii_alphanumeric()
}

fn wide(b: u8) -> bool {
    plain(b) || b == b'_' || b == b'-'
}

fn dotted(b: u8) -> bool {
    wide(b) || b == b'.'
}

/// Знак случайной строки: base64 и его вид для адресов.
fn letter(c: char) -> bool {
    c.is_ascii_alphanumeric() || "+/=_-.".contains(c)
}

fn capital(b: u8) -> bool {
    b.is_ascii_uppercase() || b.is_ascii_digit()
}

/// Слова, которые в имени значения обещают секрет. Имя сравнивается строчными и без разделителей: `API_KEY`, `api-key`
/// и `apiKey` — одно и то же.
const NAMES: &[&str] = &[
    "passw",
    "passphrase",
    "pwd",
    "secret",
    "token",
    "apikey",
    "privatekey",
    "accesskey",
    "authkey",
    "cryptokey",
    "encryptionkey",
    "signaturekey",
    "signingkey",
    "credential",
];

/// То же для имён в строке запроса адреса.
const OPENS: &[&str] = &["apikey", "accesskey", "accesstoken", "authtoken", "apitoken", "secret", "passw"];

/// С чего начинаются переменные, которые сборщик вставляет в страницу.
const SHOWN: &[&str] =
    &["VITE_", "VUE_APP_", "REACT_APP_", "MIX_", "GATSBY_", "NEXT_PUBLIC_", "NUXT_PUBLIC_", "EXPO_PUBLIC_"];

/// Примеры из CRest, библиотеки Битрикс24, которую копируют в проекты целиком [github.com/bitrix-tools/crest].
const SAMPLES: &[&str] =
    &["doutwqkjxgc3mgc1", "douasdqdsxSWgc3mgc1", "SakeVG5mbRdcQet45UUrt6q72AMTo7fkwXSO7Y5LYFYNCRsA6f"];

/// Из чего складывают заглушку.
const WORDS: &[&str] = &[
    "example",
    "sample",
    "placeholder",
    "changeme",
    "change_me",
    "dummy",
    "fake",
    "test",
    "your",
    "xxxx",
    "secret",
    "passw",
    "redact",
    "token",
];

/// Всё похожее на ключи и пароли в файле `path` с этим текстом.
pub fn find(path: &str, text: &str) -> Vec<Hit> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let keys = pem(text);
    let mut all = keys.clone();
    if holder(name) {
        all.push(Hit { line: 0, kind: Secret::PrivateKey, value: String::new() });
    }
    let environment = environment(name);
    for (at, line) in text.lines().enumerate() {
        if environment && shown(line) {
            continue;
        }
        let line = &unescaped(line);
        let known = words(line).filter_map(|rest| Some((Secret::Token, token(rest)?)));
        let addresses = line.match_indices("://").filter_map(|(at, _)| address(&line[at + 3..]));
        let named = values(name, line).into_iter().chain(line.split("Bearer ").skip(1).filter_map(bearer));
        // Закрытый ключ одной строкой: он уже найден.
        let named = named.filter(|value| !keys.iter().any(|key| value.contains(&key.value)));
        let named = named.map(|value| (Secret::Assigned, value));
        // Ключ в кавычках после `token =` — это одна находка, а не две. Начала и концы найденного в этой строке: в
        // выгрузке данных его десятки тысяч, и сравнивать каждое с каждым — минуты.
        let mut taken: BTreeMap<usize, usize> = BTreeMap::new();
        for (kind, value) in known.chain(addresses).chain(named) {
            let from = value.as_ptr().addr() - line.as_ptr().addr();
            let to = from + value.len();
            if taken.range(..to).next_back().is_none_or(|(_, end)| *end <= from) {
                taken.insert(from, to);
                all.push(Hit { line: at + 1, kind, value: value.to_owned() });
            }
        }
    }
    all
}

/// Черту внутри строки JSON от PHP пишет как `\/`.
fn unescaped(text: &str) -> Cow<'_, str> {
    if text.contains("\\/") { Cow::Owned(text.replace("\\/", "/")) } else { Cow::Borrowed(text) }
}

/// Переменная окружения, которую сборщик вставляет в страницу: ключ в ней и так виден всем.
fn shown(line: &str) -> bool {
    let name = line.split('=').next().unwrap_or_default().trim_start();
    let name = name.strip_prefix("export ").unwrap_or(name);
    SHOWN.iter().any(|start| name.starts_with(start))
        && !["SECRET", "PASS", "PRIVATE"].iter().any(|word| name.contains(word))
}

/// Токен из заголовка `Authorization: Bearer …`: имени у него в коде нет.
fn bearer(rest: &str) -> Option<&str> {
    let value = rest.split(|c: char| !letter(c)).next()?;
    random(value).then_some(value)
}

/// Файл, который весь — хранилище ключей: прочесть его как текст нельзя.
fn holder(name: &str) -> bool {
    let kind = name.rsplit_once('.').map(|(_, kind)| kind.to_ascii_lowercase()).unwrap_or_default();
    ["p12", "pfx", "jks", "keystore", "ppk"].contains(&kind.as_str()) && name != "debug.keystore"
}

/// Закрытые ключи: заголовок, сразу за ним длинные строки тела и конец. Один заголовок бывает и в коде, который такие
/// ключи ищет.
fn pem(text: &str) -> Vec<Hit> {
    /// Тело ключа начинается не дальше: перед ним бывают строки о шифровании.
    const HEADERS: usize = 200;
    let found = text.match_indices("-----BEGIN ").filter_map(|(at, _)| {
        let (head, rest) = text[at + 11..].split_once("-----")?;
        if head.len() > 40 || !head.contains("PRIVATE KEY") {
            return None;
        }
        let (body, _) = rest.split_once("-----END ")?;
        let base64 = |c: char| c.is_ascii_alphanumeric() || "+/=".contains(c);
        let mut lines = body.split(|c| !base64(c)).filter(|run| run.len() >= 40);
        let first = lines.next()?;
        if body.find(first)? > HEADERS {
            return None;
        }
        // Первая строка у ключей одного вида бывает одинаковой, а вторая — уже своя.
        let value = lines.next().unwrap_or(first).to_owned();
        Some(Hit { line: text[..at].matches('\n').count() + 1, kind: Secret::PrivateKey, value })
    });
    found.collect()
}

/// Остатки строки с начала каждого слова. В строке JSON `\n` перед словом — не его буква.
fn words(line: &str) -> impl Iterator<Item = &str> {
    let bytes = line.as_bytes();
    let starts = (0..bytes.len()).filter(move |&at| {
        let escaped = at > 1 && bytes[at - 2] == b'\\' && b"nrt".contains(&bytes[at - 1]);
        plain(bytes[at]) && (at == 0 || escaped || !wide(bytes[at - 1]))
    });
    starts.map(move |at| &line[at..])
}

/// Ключ известного вида, с которого начинается `rest`.
fn token(rest: &str) -> Option<&str> {
    /// Длиннее ключей не бывает, а читать до конца строку, где начало ключа всё повторяется, — это минуты.
    const MOST: usize = 1000;
    let long = |tail: &str, fits: Fits| tail.bytes().take(MOST).take_while(|b| fits(*b)).count();
    let known = KEYS.iter().find_map(|(start, least, fits)| {
        let tail = rest.strip_prefix(start)?;
        let size = long(tail, *fits);
        let ends = !tail.as_bytes().get(size).is_some_and(|b| plain(*b));
        (size >= *least && ends && !fake(&tail[..size])).then(|| &rest[..start.len() + size])
    });
    known.or_else(|| {
        // Бот Telegram: номер, двоеточие и 35 знаков; в адресе перед номером стоит `bot`.
        let rest = rest.strip_prefix("bot").unwrap_or(rest);
        let id = rest.bytes().take_while(u8::is_ascii_digit).count();
        let key = rest.get(id..)?.strip_prefix(":AA")?;
        let size = long(key, wide);
        ((8..=12).contains(&id) && size == 33 && !fake(&key[..size])).then(|| &rest[..id + 3 + size])
    })
}

/// Адрес после `://`: с паролем внутри или такой, который сам и есть ключ.
fn address(rest: &str) -> Option<(Secret, &str)> {
    let end = |c: char| c.is_whitespace() || "\"'`<>\\".contains(c);
    let rest = &rest[..rest.floor_char_boundary(NEAR)];
    let (server, path) = rest.split_at(rest.find(|c| end(c) || "/?#".contains(c)).unwrap_or(rest.len()));
    if let Some((who, host)) = server.rsplit_once('@')
        && let Some((name, password)) = who.split_once(':')
        && password != name
        && password.bytes().all(|b| dotted(b) || b"~%!$&()*+,;=:".contains(&b))
        && real(password)
        && !nearby(host)
    {
        return Some((Secret::Url, password));
    }
    let whole = |tail| str::split(tail, end).next().unwrap_or_default();
    // `?api_key=…`. Просто `token` там — почти всегда открытая ссылка: картинка, значок [замер 25.12.2026].
    let asked = if path.contains('?') { whole(path) } else { "" };
    let asked = asked.split(['?', '&']).skip(1).filter_map(|pair| pair.split_once('='));
    let key = asked.filter(|(name, _)| OPENS.iter().any(|word| flat(name).contains(word))).find_map(|(_, tail)| {
        let value = tail.split(|c: char| !letter(c)).next()?;
        random(value).then_some(value)
    });
    if let Some(key) = key {
        return Some((Secret::Url, key));
    }
    let secret = if server == "hooks.slack.com" {
        path.strip_prefix('/').map(whole)
    } else if server.ends_with("discord.com") || server.ends_with("discordapp.com") {
        whole(path).split_once("/webhooks/").map(|(_, tail)| tail)
    } else {
        // Входящий вебхук Битрикс24: `/rest/<номер сотрудника>/<секретный код>/` [apidocs.bitrix24.ru, «Входящие и
        // исходящие вебхуки»]. Коробочный портал живёт на своём домене.
        path.strip_prefix("/rest/").map(whole).and_then(|tail| tail.split_once('/')).and_then(|(user, code)| {
            let code = code.split(['/', '?']).next().unwrap_or_default();
            let numbered = !user.is_empty() && user.bytes().all(|b| b.is_ascii_digit());
            let coded = code.len() >= 14 && code.bytes().all(plain) && code.bytes().any(|b| b.is_ascii_digit());
            (numbered && coded).then_some(code)
        })
    }?;
    let long = secret.len() >= if secret.contains('/') { 40 } else { 14 };
    // Всё до последней черты — номера, а черту в другом файле могли записать иначе.
    let code = secret.trim_end_matches('/').rsplit('/').next()?;
    (long && !fake(secret)).then_some((Secret::Webhook, code))
}

/// Узел, до которого из сети не дойти: пароль к нему — из примера или местной сборки.
fn nearby(host: &str) -> bool {
    let host = host.rsplit_once(':').map_or(host, |(host, _)| host).to_ascii_lowercase();
    let ends = [".local", ".localhost", ".test", ".example", ".invalid", ".internal"];
    !host.contains('.')
        || host.starts_with("127.")
        || host == "0.0.0.0"
        || host.contains("example.")
        || ends.iter().any(|end| host.ends_with(end))
}

/// Обещает ли секрет имя, за которым стоит значение. Между ними бывает вид значения (`API_KEY: &str =`,
/// `apiKey: string =`), а бывает и вызов с другим именем: `'token' => env('SMS', '…')`.
fn promised(before: &str, own: bool) -> bool {
    let near = |text: &str| {
        let text = text.trim_end().trim_end_matches(['=', ':', '>', '?', ',', '(']).trim_end().replace("&'static", "");
        let text = text.trim_end_matches(['"', '\'', '`', '[', ']', ')']);
        named(text.rsplit(|c| "\"'`,;=(){}[]".contains(c)).next().unwrap_or_default(), own)
    };
    near(before) || before.rsplit_once('=').is_some_and(|(outer, rest)| !rest.contains([';', '{', '}']) && near(outer))
}

/// Есть ли в `text` имя, которое обещает секрет: рядом с ним в объявлении стоят и вид значения, и слова языка, как в
/// `public const API_TOKEN`. `own` — это настройки, где секрет — и `…_KEY`, и `…_SALT`.
fn named(text: &str, own: bool) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).any(|name| {
        let name = flat(name);
        let open = ["public", "publishable", "sitekey"].iter().any(|word| name.contains(word));
        // `DB_PASS` — пароль, а `bypass` и `passenger` — нет.
        let pass = name.ends_with("pass") && !name.ends_with("bypass") && !name.ends_with("compass");
        let ends = pass || own && (name.ends_with("key") || name.ends_with("salt"));
        !open && (ends || NAMES.iter().any(|word| name.contains(word)))
    })
}

/// Имя без разделителей и заглавных.
fn flat(name: &str) -> String {
    name.replace(['_', '-'], "").to_ascii_lowercase()
}

/// Значения, у имени которых в `line` обещан секрет, а сами они на него похожи.
fn values<'a>(file: &str, line: &'a str) -> Vec<&'a str> {
    if environment(file) {
        let Some((name, value)) = line.split_once('=') else { return Vec::new() };
        let value = bare(value);
        return if named(name, true) && real(value) { vec![value] } else { Vec::new() };
    }
    let own = SITES.contains(&file);
    let looks = if own { real } else { random };
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(open) = line[from..].find(['"', '\'', '`']).map(|at| from + at) {
        let before = line[..open].trim_end();
        let before = &before[before.ceil_char_boundary(before.len().saturating_sub(NEAR))..];
        // `define('API_TOKEN', '…')`: имя — тоже строка, прямо перед значением.
        let argument = before.strip_suffix(',').is_some_and(|name| name.trim_end().ends_with(['"', '\'']));
        let assigned = argument || before.ends_with(['=', ':', '>', '(']) || before.ends_with("??");
        // Не значение, а закрывающая кавычка или апостроф: дальше смотрим со следующего знака.
        from = open + 1;
        if assigned && let Some(size) = line[from..].find(&line[open..=open]) {
            let value = &line[from..from + size];
            if looks(value) && promised(before, own) {
                found.push(value);
            }
            from += size + 1;
        }
    }
    if found.is_empty() && PLAIN.iter().any(|end| file.ends_with(end)) {
        let pairs = ['=', ':'].into_iter().filter_map(|sign| line.split_once(sign));
        let secret = |(name, value)| (random(bare(value)) && named(name, false)).then(|| bare(value));
        found.extend(pairs.filter_map(secret).next());
    }
    found
}

/// Файлы, где значение пишут и без кавычек.
const PLAIN: &[&str] =
    &[".yml", ".yaml", ".ini", ".conf", ".cnf", ".cfg", ".properties", ".toml", ".sh", ".npmrc", "Dockerfile"];

/// Значение без кавычек и примечания: `API_TOKEN=… # боевой`.
fn bare(value: &str) -> &str {
    let value = value.trim();
    match value.chars().next() {
        Some(quote @ ('"' | '\'')) => value[1..].split(quote).next().unwrap_or_default(),
        _ => value.split(" #").next().unwrap_or_default().trim_end(),
    }
}

/// Файлы, где сайты на Битриксе и WordPress держат настоящий пароль к базе. В остальном коде пароль, придуманный
/// человеком, не отличить от примера.
const SITES: &[&str] = &["dbconn.php", ".settings.php", ".settings_extra.php", "wp-config.php"];

/// Файл окружения с настоящими значениями, а не его образец: `.env`, `.env.production`, `mysql.env`, `.envrc`.
fn environment(file: &str) -> bool {
    let samples = ["example", "sample", "dist", "template", "tpl", "stub", "test", "tests", "testing", "ci"];
    let part = |part: &str| samples.contains(&part);
    (file.starts_with(".env") || file.ends_with(".env")) && !file.split(|c: char| !c.is_alphanumeric()).any(part)
}

/// Случайная строка: её сделала программа, а не человек.
fn random(value: &str) -> bool {
    // Адрес в блокчейне виден всем и сам, а зовут его часто `tokenAddress`.
    if value.len() == 42 && value.starts_with("0x") || !value.chars().all(letter) {
        return false;
    }
    let has = |f: fn(&u8) -> bool| value.bytes().any(|b| f(&b));
    let words = value.split(|c: char| !c.is_ascii_lowercase()).map(str::len).filter(|run| *run >= 5).sum::<usize>();
    let mixed = value.len() >= 16
        && has(u8::is_ascii_uppercase)
        && has(u8::is_ascii_lowercase)
        && has(u8::is_ascii_digit)
        && words * 3 <= value.len()
        && turns(value) * 3 > value.len();
    // Без заглавных перемен вдвое меньше, зато такие ключи и длиннее.
    let flat = value.len() >= 32 && has(u8::is_ascii_digit) && turns(value) * 6 >= value.len();
    (mixed || flat) && !fake(value)
}

/// Сколько раз заглавные, строчные и цифры сменяют друг друга. В имени из слов — редко, в случайной строке — почти
/// через знак.
fn turns(value: &str) -> usize {
    let kind = |b: u8| (b.is_ascii_uppercase(), b.is_ascii_lowercase());
    let turn = |pair: &&[u8]| plain(pair[0]) && plain(pair[1]) && kind(pair[0]) != kind(pair[1]);
    value.as_bytes().windows(2).filter(turn).count()
}

/// Пароль, который мог придумать и человек, но не подстановка, не имя, не подсказка и не заглушка.
fn real(value: &str) -> bool {
    let word = |part: &str| {
        let letters = part.bytes().all(|b| b.is_ascii_alphabetic() || b"_-.".contains(&b));
        part.bytes().all(|b| b.is_ascii_digit()) || letters && turns(part) * 3 <= part.len() + 1
    };
    let sign = |c: char| c.is_ascii_punctuation();
    let phrase = value.contains(' ') && value.split(' ').all(|part| word(part.trim_matches(sign)));
    // Невидимое бывает лишь в двоичном файле, где строки ничего не значат.
    let visible = value.bytes().all(|b| (b' '..=b'~').contains(&b));
    value.len() >= 8 && visible && !word(value) && !phrase && !template(value) && !fake(value)
}

/// Подстановка: само значение лежит не здесь. Один знак `$` или скобка — ещё не она: в случайном пароле они часты.
fn template(value: &str) -> bool {
    let pairs = [("${", "}"), ("{{", "}}"), ("$(", ")"), ("#{", "}"), ("%(", ")")];
    let inside = pairs.iter().any(|(open, end)| value.split_once(open).is_some_and(|(_, rest)| rest.contains(end)));
    let whole = ["{}", "<>", "[]", "()", "%%"].iter().any(|p| value.starts_with(&p[..1]) && value.ends_with(&p[1..]));
    let variable =
        |name: &str| name.bytes().all(|b| wide(b) || b">[]'\"".contains(&b)) && turns(name) * 3 <= name.len();
    inside || whole || value.contains("***") || value.strip_prefix('$').is_some_and(variable)
}

/// Заглушка из примера или теста: мало разных знаков, знаки подряд или слово, которого в ключах не бывает.
fn fake(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let mut seen = [false; 256];
    lower.bytes().for_each(|b| seen[usize::from(b)] = true);
    let few = seen.iter().filter(|seen| **seen).count() < value.len().min(30) / 3;
    let mut run = 1;
    let row = lower.as_bytes().windows(2).any(|pair| {
        run = if pair[1].checked_sub(pair[0]) == Some(1) { run + 1 } else { 1 };
        run >= 6
    });
    // `pk_` у Stripe — ключ для страницы, он виден всем.
    few || row
        || value.starts_with("pk_")
        || WORDS.iter().any(|word| lower.contains(word))
        || SAMPLES.iter().any(|sample| value.contains(sample))
}
