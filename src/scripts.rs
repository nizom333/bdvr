//! Какие файлы проекта запускают команды на компьютере человека и что они запускают: разбор
//! настроек, скиллов, скриптов и файлов сборки для сторожа. Файлы читает `work.rs` — здесь ни git,
//! ни диска.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::dotdir;
use crate::setup::SKILLS;
use crate::words;

/// Без учёта регистра и формы Unicode: на macOS `PHPUnit.xml` читается как `phpunit.xml`, а «é» из
/// одного знака и из двух — одно имя.
pub(crate) fn fold(name: &str) -> String {
    name.to_uppercase().to_lowercase().nfc().collect()
}

/// Сам путь или то, что лежит в нём.
pub(crate) fn under(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

pub(crate) struct Link {
    pub(crate) path: String,
    /// Куда она ведёт внутри проекта; пусто — на весь проект, `None` — наружу или никуда.
    pub(crate) to: Option<String>,
    /// Пути проекта, пройденные по дороге: замена любого из них меняет то, что открывает ссылка.
    pub(crate) via: Vec<String>,
}

/// Разбирает ссылку `path` по частям, как система: ссылка на пути раскрывается раньше, чем следующее
/// за ней `..`. `targets` — все ссылки того же коммита.
pub(crate) fn follow(root: &Path, path: &str, targets: &BTreeMap<String, String>) -> Link {
    let parts = |text: &str| text.split('/').filter(|p| !p.is_empty() && *p != ".").map(str::to_owned).collect();
    let root: Vec<String> = parts(&fold(&root.to_string_lossy()));
    // Путь собирается от корня диска: `..` может выйти из проекта и вернуться.
    let inside = |at: &[String]| at.strip_prefix(&root[..]).map(|inner| inner.join("/"));
    let folder: Vec<String> = parts(path.rsplit_once('/').map_or("", |(folder, _)| folder));
    let mut at = [root.clone(), folder].concat();
    let mut ahead = VecDeque::new();
    let mut via = Vec::new();
    let mut next = targets.get(path);
    let mut hops = 0;
    loop {
        if let Some(to) = next.take() {
            // Столько же раскрывает Linux (MAXSYMLINKS), macOS — меньше: дальше файл не открыть.
            hops += 1;
            if hops > 40 {
                return Link { path: path.to_owned(), to: None, via };
            }
            if to.starts_with('/') {
                at.clear();
            }
            let to: Vec<String> = parts(&fold(to));
            to.into_iter().rev().for_each(|part| ahead.push_front(part));
        }
        let Some(part) = ahead.pop_front() else { break };
        if part == ".." {
            at.pop();
            continue;
        }
        at.push(part);
        if let Some(inner) = inside(&at) {
            next = targets.get(&inner);
            if next.is_some() {
                at.pop();
            }
            via.push(inner);
        }
    }
    Link { path: path.to_owned(), to: inside(&at), via }
}

/// Файл проекта со своими путями под сторожем, по одному в строке.
pub(crate) const GUARD: &str = ".bdvr/guard";

/// Сколько ссылок подряд прослеживается: глубже настройки не прячут, а круг из ссылок не бесконечен.
const HOPS: usize = 8;

/// Сколько имён одного файла перебирается. Столько даёт только нарочно запутанный клубок ссылок, и
/// его смотрит человек.
const NAMES: usize = 1000;

pub(crate) struct Watch {
    /// Проверка проекта идёт через файл сборки.
    pub(crate) builds: bool,
    /// Пути из `GUARD`.
    pub(crate) own: Vec<String>,
    pub(crate) links: Vec<Link>,
    /// Пути из команд хуков.
    pub(crate) scripts: Vec<String>,
    /// Шаблоны того, что подключают файлы сборки.
    pub(crate) included: Vec<String>,
    /// Чего сторож прочесть не смог: строки для человека.
    pub(crate) unread: BTreeSet<String>,
}

impl Watch {
    /// Строка для человека, если правку этого файла принимает только он.
    pub(crate) fn line(&self, path: &str) -> Option<String> {
        let (names, cut_short) = self.names(path);
        let tangled = cut_short.then_some(words::check_settings_changed as fn(&str) -> String);
        names.iter().find_map(|name| self.guarded(name)).or(tangled).map(|why| why(path))
    }

    /// Сторожат только как скилл очереди: ни под одним из имён это не настройки, хук или сборка.
    pub(crate) fn only_skill(&self, path: &str) -> bool {
        let (names, cut_short) = self.names(path);
        let skill = words::flow_skill_changed as fn(&str) -> String;
        let guards: Vec<_> = names.iter().filter_map(|name| self.guarded(name)).collect();
        !cut_short && !guards.is_empty() && guards.iter().all(|why| why(path) == skill(path))
    }

    /// Все имена, под которыми файл открывается: своё и через ссылки. `true` — перебраны не все.
    pub(crate) fn names(&self, path: &str) -> (Vec<String>, bool) {
        let mut names = vec![fold(path)];
        let mut from = 0;
        for _ in 0..HOPS {
            let to = names.len();
            for at in from..to {
                for link in &self.links {
                    if names.len() >= NAMES {
                        return (names, true);
                    }
                    let here = &names[at];
                    // Имя, уже прошедшее через ссылку, второй раз через неё не ведём: это круг.
                    let through = link.to.as_deref().filter(|_| !under(here, &link.path)).and_then(|to| {
                        let name = &link.path;
                        match to {
                            "" => Some(format!("{name}/{here}")),
                            _ => under(here, to).then(|| format!("{name}{}", &here[to.len()..])),
                        }
                    });
                    // Сменили ссылку по дороге к цели — та, что ведёт сквозь неё, открывает другое.
                    let across = link.via.iter().any(|via| under(via, here)).then(|| link.path.clone());
                    for name in [through, across].into_iter().flatten() {
                        if !names.contains(&name) {
                            names.push(name);
                        }
                    }
                }
            }
            from = to;
        }
        let cut_short = from < names.len();
        (names, cut_short)
    }

    fn guarded(&self, name: &str) -> Option<fn(&str) -> String> {
        // `under(own, name)`: `name` — ссылка или файл на месте папки по дороге к своему пути.
        if is_settings(name) || self.own.iter().any(|own| under(name, own) || under(own, name)) {
            Some(words::check_settings_changed)
        // Скрипт — только файл или то, что встало на место папки по дороге: слово команды бывает и
        // именем папки, а всю её под сторожа не берём.
        } else if runs_commands(name) || self.scripts.iter().any(|script| under(script, name)) {
            Some(words::hook_changed)
        } else if flow_skill(name) {
            Some(words::flow_skill_changed)
        } else {
            let build = build_file(name).is_some() || self.included.iter().any(|p| matches(p, name));
            (self.builds && build).then_some(words::build_changed)
        }
    }
}

/// Выполнит ли этот файл команды на компьютере человека: настройки, хуки и серверы Claude Code,
/// git-хуки, direnv и задачи VS Code. Скиллы и правила `.claude/` — обычная работа задач, пока не
/// объявляют хуки (`declares_hooks`). `.claude`, `.claude/hooks`, `.husky` и `.vscode` сами по себе
/// в списке изменённых — это ссылка, подставленная вместо папки.
fn runs_commands(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let name = parts.last().copied().unwrap_or_default();
    let names =
        [".claude", ".mcp.json", ".husky", ".pre-commit-config.yaml", ".pre-commit-config.yml", ".envrc", ".vscode"];
    // lefthook читает настройки в нескольких форматах, с точкой в начале и с `-local`.
    let lefthook = name.strip_prefix('.').unwrap_or(name).rsplit_once('.').is_some_and(|(stem, ext)| {
        ["lefthook", "lefthook-local"].contains(&stem) && ["yml", "yaml", "json", "jsonc", "toml"].contains(&ext)
    });
    names.contains(&name)
        || lefthook
        || parts.contains(&".husky")
        || parts.windows(2).any(|w| {
            (w[0] == ".claude" && ["settings.json", "settings.local.json", "hooks"].contains(&w[1]))
                || (w[0] == ".vscode" && w[1] == "tasks.json")
        })
}

/// Скилл самой очереди: по нему работают все следующие сессии, поэтому задача не меняет его сама.
pub(crate) fn flow_skill(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    parts.windows(3).any(|w| w[..2] == [".claude", "skills"] && SKILLS.iter().any(|(name, _)| *name == w[2]))
}

/// `SKILL.md` скилла очереди, внутри которого лежит это имя (имя уже приведено `fold`).
pub(crate) fn skill_md(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').collect();
    let ours = |w: &[&str]| w[..2] == [".claude", "skills"] && SKILLS.iter().any(|(name, _)| *name == w[2]);
    let at = parts.windows(3).position(ours)?;
    Some(format!("{}/{}", parts[..at + 3].join("/"), fold("SKILL.md")))
}

/// Папки, файлы которых Claude Code читает вместе с их frontmatter.
pub(crate) fn among_skills(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    parts.windows(2).any(|w| w[0] == ".claude" && ["agents", "commands", "skills"].contains(&w[1]))
}

/// Команды, которые Claude Code выполняет при загрузке скилла (`!` перед кодом), и права из
/// `allowed-tools` (https://code.claude.com/docs/en/skills).
pub(crate) fn runs_by_itself(body: &str) -> bool {
    body.contains("!`") || body.contains("```!") || body.to_lowercase().contains("allowed-tools")
}

/// Есть ли во frontmatter ключ `hooks`. YAML не разбирается: лишний вопрос человеку дешевле
/// пропущенной записи. Поэтому считается любое `hooks:`, ключ, спрятанный за `\x`, `\u` или переносом
/// строки, и слово `hooks` там, где ключ можно записать отдельно от двоеточия: `?`, `{` и якоря `&`.
pub(crate) fn declares_hooks(body: &str) -> bool {
    let Some(lines) = frontmatter(body) else { return false };
    let head: Vec<String> = lines.map(str::to_lowercase).collect();
    let apart = head.iter().any(|line| line.trim_start().starts_with('?') || line.contains(['&', '{']));
    head.iter().any(|line| {
        let key = |(at, word): (usize, &str)| {
            apart || line[at + word.len()..].trim_start_matches(['"', '\'']).trim_start().starts_with(':')
        };
        line.contains("\\x") || line.contains("\\u") || line.ends_with('\\') || line.match_indices("hooks").any(key)
    })
}

/// Строки frontmatter между `---`.
fn frontmatter(body: &str) -> Option<impl Iterator<Item = &str>> {
    let mut lines = body.trim_start_matches('\u{feff}').lines();
    lines.next().filter(|first| first.trim_end() == "---")?;
    Some(lines.take_while(|line| line.trim_end() != "---"))
}

/// Значения `command` и `args` из frontmatter. Это не разбор YAML: второе — весь frontmatter, если в
/// нём есть запись, по которой команду так не достать (якорь, `{}`, `?`, `\x`, перенос через `\`).
pub(crate) fn frontmatter_commands(body: &str) -> (Vec<String>, Option<String>) {
    let lines: Vec<&str> = frontmatter(body).into_iter().flatten().collect();
    let indent = |line: &str| line.len() - line.trim_start().len();
    let mut commands = Vec::new();
    let mut odd = false;
    for (at, line) in lines.iter().enumerate() {
        let mut entry = line.trim_start();
        while let Some(item) = entry.strip_prefix("- ") {
            entry = item.trim_start();
        }
        odd |= entry.starts_with(['{', '?', '&', '*', '!'])
            || line.contains("\\x")
            || line.contains("\\u")
            || line.ends_with('\\');
        // Список или словарь в скобках, который не закрыт в той же строке или прячет команду.
        let hides = |text: &str| {
            let flow = text.starts_with(['[', '{']);
            let bare = unquoted(text);
            let open = bare.matches(['[', '{']).count() != bare.matches([']', '}']).count();
            flow && (open || text.contains("command"))
        };
        odd |= hides(entry);
        let Some((key, value)) = entry.split_once(':') else { continue };
        let value = value.trim();
        // За якорем или тегом может стоять что угодно, под любым ключом.
        odd |= hides(value) || value.starts_with(['&', '*', '!']);
        let key = key.trim().trim_matches(['"', '\'']);
        if !["command", "args", "hooks"].contains(&key) {
            continue;
        }
        odd |= value.starts_with('{') && value != "{}";
        if key == "hooks" {
            continue;
        }
        // Значение идёт дальше строками глубже ключа; список может стоять и вровень с ним.
        let column = line.len() - entry.len();
        let more = lines[at + 1..].iter().take_while(|next| {
            next.trim().is_empty()
                || indent(next) > column
                || ((value.is_empty() || value.starts_with('#'))
                    && indent(next) == column
                    && next.trim_start().starts_with("- "))
        });
        let more: Vec<&str> = more.copied().collect();
        for part in [value].into_iter().chain(more.iter().map(|next| next.trim())) {
            let part = part.strip_prefix("- ").unwrap_or(part).trim();
            odd |= part.starts_with(['&', '*']) || hides(part);
        }
        scalars(value, &more, &mut commands);
    }
    (commands, odd.then(|| lines.join("\n")))
}

/// Значения, что начинаются в `value` и идут дальше строками `more`. Каждый пункт списка — своё, а
/// блок `|`, `>` и перенесённая строка — одна команда: иначе `cd` из первой строки не дойдёт до второй.
fn scalars(value: &str, more: &[&str], all: &mut Vec<String>) {
    let value = value.trim();
    let item = |line: &str| line.trim() == "-" || line.trim_start().starts_with("- ");
    if value.is_empty() || value.starts_with('#') {
        let meant = |line: &&str| !line.trim().is_empty() && !line.trim_start().starts_with('#');
        let Some(first) = more.iter().position(meant) else { return };
        if !item(more[first]) {
            return scalars(more[first], &more[first + 1..], all);
        }
        let column = |line: &str| line.len() - line.trim_start().len();
        let mut start = first;
        for end in first + 1..=more.len() {
            if more.get(end).is_none_or(|line| column(line) == column(more[first]) && item(line)) {
                scalars(&more[start].trim_start()[1..], &more[start + 1..end], all);
                start = end;
            }
        }
        return;
    }
    let block = value.starts_with(['|', '>']);
    let mut text = String::new();
    for line in (!block).then_some(value).into_iter().chain(more.iter().map(|line| line.trim())) {
        if !text.is_empty() {
            text.push(if value.starts_with('|') || line.is_empty() { '\n' } else { ' ' });
        }
        text.push_str(line);
    }
    let text = text.trim();
    let quoted = |quote: char| !block && text.len() > 1 && text.starts_with(quote) && text.ends_with(quote);
    let command = if quoted('"') {
        text[1..text.len() - 1].replace("\\\"", "\"")
    } else if quoted('\'') {
        text[1..text.len() - 1].replace("''", "'")
    } else if !block && text.starts_with('[') {
        text.replace(['[', ']', ','], " ")
    } else {
        text.to_owned()
    };
    if !command.is_empty() {
        all.push(command);
    }
}

/// Значение YAML без строк в кавычках и комментария: скобки в них ничего не открывают. Кавычка
/// открывает строку только в начале значения: в `don't` это обычный знак.
fn unquoted(text: &str) -> String {
    let mut quote = None;
    let mut bare = String::new();
    for c in text.chars() {
        match quote {
            Some(open) => quote = (c != open).then_some(open),
            None if (c == '"' || c == '\'') && starts_value(&bare) => quote = Some(c),
            None if c == '#' && bare.ends_with(char::is_whitespace) => break,
            None => bare.push(c),
        }
    }
    bare
}

fn starts_value(before: &str) -> bool {
    let mut text = before.trim_end();
    // Перед строкой могут стоять тег, якорь или `?`, но только если они сами в начале значения:
    // в `a & 'b` это знаки обычного текста.
    let mut apart = before.ends_with(char::is_whitespace);
    while apart {
        let last = text.rsplit(|c: char| c.is_whitespace() || "[{,".contains(c)).next().unwrap_or_default();
        if !last.starts_with(['!', '&']) && last != "?" {
            break;
        }
        let rest = &text[..text.len() - last.len()];
        text = rest.trim_end();
        apart = !text.is_empty();
    }
    text.is_empty() || text.ends_with(['[', '{', ',', ':'])
}

/// Где после оболочки `words[from]` стоит то, что она запустит: номер слова и команда ли это после
/// `-c`. Флаги бывают слитными (`-euo`), а некоторые берут следующее слово себе; в `files` — номера
/// тех из них, что оболочка тоже выполнит.
fn shell_runs(words: &[&str], from: usize, files: &mut Vec<usize>) -> Option<(usize, bool)> {
    let mut command = false;
    let mut at = from + 1;
    while let Some(word) = words.get(at) {
        if !word.starts_with(['-', '+']) {
            return Some((at, command));
        }
        let short = !word.starts_with("--");
        command |= short && word.starts_with('-') && word.contains('c');
        let rc = ["--rcfile", "--init-file"].contains(word);
        if rc && at + 1 < words.len() {
            files.push(at + 1);
        }
        let takes = short && word.ends_with(['o', 'O']) || rc;
        at += 1 + usize::from(takes);
    }
    None
}

/// Слово команды как путь от корня репозитория.
pub(crate) fn script_path(root: &str, base: &str, word: &str) -> Option<String> {
    // Путь от корня диска внутри проекта уже называет всё от корня репозитория.
    let path = match word.strip_prefix(root) {
        Some(inner) => tidy_path(inner),
        None => tidy_path(&format!("{base}{}", word.trim_start_matches('/'))),
    };
    path.map(|p| fold(&p))
}

/// `$CLAUDE_PROJECT_DIR` в команде — это `.`.
fn from_project(command: &str) -> String {
    ["${CLAUDE_PROJECT_DIR:-.}", "${CLAUDE_PROJECT_DIR}", "$CLAUDE_PROJECT_DIR"]
        .iter()
        .fold(command.to_owned(), |text, var| text.replace(var, "."))
}

/// Незнакомая переменная в начале пути (`$PWD/…`) считается папкой проекта.
fn rooted(word: &str) -> String {
    match word.split_once('/') {
        Some((var, rest)) if var.starts_with('$') => rest.to_owned(),
        _ => word.to_owned(),
    }
}

/// Слова команды, по которым не узнать, какой скрипт она запустит: переменная или `*` внутри пути и
/// переменная на месте самой программы или скрипта после `sh`, `python` и подобных.
pub(crate) fn unresolved(command: &str) -> BTreeSet<String> {
    const RUNS: [&str; 12] =
        ["sh", "bash", "zsh", "dash", "python", "python3", "node", "ruby", "perl", "php", "source", "."];
    const BEFORE: [&str; 10] = ["if", "then", "else", "elif", "do", "while", "until", "!", "exec", "time"];
    let bare = from_project(command).replace(['"', '\''], "");
    let variable = |word: &str| {
        let named = |c: char| c.is_alphanumeric() || "_{@".contains(c);
        word.match_indices('$').any(|(at, _)| word[at + 1..].starts_with(named))
    };
    let mut all = BTreeSet::new();
    for segment in bare.split(|c: char| ";&|()`\n".contains(c)) {
        let mut words = Vec::new();
        let mut target = false;
        for word in segment.split_whitespace() {
            // Куда пишет перенаправление, то не запускается.
            let redirect = word.contains(['<', '>']);
            if !redirect && !target {
                words.push(word);
            }
            target = redirect && word.ends_with(['<', '>']);
        }
        let program = |from: usize| {
            let at = words[from..].iter().position(|w| !BEFORE.contains(w) && !w.contains('='));
            at.map(|at| from + at)
        };
        let Some(start) = program(0) else { continue };
        let mut at = Some(start);
        while let Some(from) = at.take() {
            let name = words[from].rsplit('/').next().unwrap_or_default();
            // Флаг, после которого идёт сама программа, а не имя файла: у каждого свой, `bash -e x.sh`
            // запускает файл.
            let mut files = vec![from];
            let script = if ["sh", "bash", "zsh", "dash"].contains(&name) {
                match shell_runs(&words, from, &mut files) {
                    // За `-c` у оболочки — снова команда.
                    Some((next, true)) => {
                        at = program(next);
                        None
                    }
                    found => found.map(|(next, _)| next),
                }
            } else {
                // У остальных за таким флагом — код на их языке.
                let inline = match name {
                    "node" | "ruby" | "perl" => "-e",
                    "php" => "-r",
                    _ => "-c",
                };
                let next = words[from + 1..].iter().position(|w| !w.starts_with('-') || *w == inline);
                next.map(|n| from + 1 + n).filter(|&i| RUNS.contains(&name) && words[i] != inline)
            };
            files.extend(script);
            for word in files.into_iter().map(|i| words[i]) {
                // Только `$PWD` точно ведёт в проект: что лежит в другой переменной, по команде не видно.
                let inside = word.strip_prefix("$PWD/").or_else(|| word.strip_prefix("${PWD}/"));
                if variable(inside.unwrap_or(word)) {
                    all.insert(word.to_owned());
                }
            }
        }
        for word in &words[start..] {
            let rest = rooted(word);
            if !word.starts_with('-') && rest.contains('/') && (rest.contains('*') || variable(&rest)) {
                all.insert((*word).to_owned());
            }
        }
    }
    all
}

/// Ключи настроек Claude Code, кроме `hooks`, значение которых программа выполняет сама и которые
/// принимает из настроек проекта: https://code.claude.com/docs/en/settings-reference (Scope «Any file»).
const SETTINGS_COMMANDS: [&str; 8] = [
    "/statusLine/command",
    // В новой документации ключ удалён, но 2.1.357 его ещё выполняет («deprecated» в самой программе).
    "/subagentStatusLine/command",
    "/fileSuggestion/command",
    "/apiKeyHelper",
    "/awsAuthRefresh",
    "/awsCredentialExport",
    "/gcpAuthRefresh",
    "/otelHeadersHelper",
];

/// Команды из файла настроек Claude Code; `None` — его не разобрать.
pub(crate) fn settings_commands(text: &str) -> Option<Vec<String>> {
    let json: Value = serde_json::from_str(text).ok()?;
    let mut commands = Vec::new();
    hook_commands(&json["hooks"], false, &mut commands);
    let own = SETTINGS_COMMANDS.iter().filter_map(|key| json.pointer(key)?.as_str());
    commands.extend(own.map(str::to_owned));
    Some(commands)
}

/// Строки `command` и `args` из раздела `hooks` настроек Claude Code.
fn hook_commands(value: &Value, command: bool, all: &mut Vec<String>) {
    match value {
        Value::String(text) if command => all.push(text.clone()),
        Value::Array(items) => items.iter().for_each(|item| hook_commands(item, command, all)),
        Value::Object(keys) => {
            keys.iter().for_each(|(key, item)| hook_commands(item, key == "command" || key == "args", all));
        }
        _ => {}
    }
}

/// Слова команды, похожие на пути: по пробелам и знакам оболочки и целиком то, что в кавычках, — в
/// нём бывают пробелы. Незнакомая переменная в начале (`$PWD/…`) считается папкой проекта, а после
/// `cd` слово ищется и в той папке. Лишние слова не мешают: сверяется весь путь.
pub(crate) fn command_words(command: &str) -> Vec<String> {
    let command = from_project(command);
    let bare = command.replace(['"', '\''], "");
    let split = |c: char| c.is_whitespace() || ";&|()<>=`".contains(c);
    let words = bare.split(split).chain(command.split(['"', '\''])).filter(|w| !w.is_empty());
    let words: Vec<String> = words.map(rooted).collect();
    let parts: Vec<&str> = bare.split(split).filter(|w| !w.is_empty()).collect();
    // Цепочка `cd a && cd b` ведёт в `a/b`. Где она началась, по словам не видно (подоболочка, `;`),
    // поэтому берётся каждый отрезок подряд идущих `cd`.
    let mut folders: Vec<String> = Vec::new();
    let mut chains: Vec<String> = Vec::new();
    for (at, _) in parts.iter().enumerate().filter(|(_, part)| **part == "cd") {
        let Some(dir) = parts[at + 1..].iter().find(|part| !part.starts_with('-')) else { continue };
        let dir = rooted(dir);
        chains.iter_mut().for_each(|chain| *chain = format!("{chain}/{dir}"));
        chains.push(dir);
        folders.extend(chains.iter().cloned());
    }
    let inside: Vec<String> = folders.iter().flat_map(|dir| words.iter().map(move |w| format!("{dir}/{w}"))).collect();
    [words, inside].concat()
}

/// Путь без `.` и `..`; `None` — пустой или вышел из репозитория.
fn tidy_path(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in path.split('/').filter(|p| !p.is_empty() && *p != ".") {
        if part == ".." {
            parts.pop()?;
        } else {
            parts.push(part);
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

pub(crate) fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// Файл сборки по имени: `true` — для `just`.
pub(crate) fn build_file(path: &str) -> Option<bool> {
    match path.rsplit('/').next()? {
        "makefile" | "gnumakefile" => Some(false),
        "justfile" | ".justfile" => Some(true),
        _ => None,
    }
}

/// Что подключают строки `include` файла для `make`. Переменные и функции заменяются на `*`.
pub(crate) fn make_includes(body: &str) -> Vec<String> {
    let body = body.replace("\\\r\n", " ").replace("\\\n", " ");
    let mut all = Vec::new();
    for line in body.lines() {
        let line = line.split('#').next().unwrap_or_default().trim_start();
        let Some((word, rest)) = line.split_once(char::is_whitespace) else { continue };
        if ["include", "-include", "sinclude"].contains(&word) {
            all.extend(unfold(rest).split_whitespace().map(str::to_owned));
        }
    }
    all
}

/// Знак на месте подстановки `make`: в отличие от звёздочки автора, за ним бывает и папка.
const UNKNOWN: char = '\u{1}';

/// `$(wildcard x)` — это `x`, любая другая подстановка — `UNKNOWN`.
fn unfold(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('$') {
        out.push_str(before);
        let open = after.chars().next();
        let close = match open {
            Some('(') => ')',
            Some('{') => '}',
            // `$X` — переменная из одного знака.
            _ => {
                out.push(UNKNOWN);
                rest = &after[open.map_or(0, char::len_utf8)..];
                continue;
            }
        };
        let mut depth = 0;
        let end = after.char_indices().find(|(_, c)| {
            depth += i32::from(Some(*c) == open) - i32::from(*c == close);
            depth == 0
        });
        let end = end.map_or(after.len(), |(at, _)| at);
        match after[1..end].strip_prefix("wildcard ") {
            Some(inner) => out.push_str(&unfold(inner)),
            None => out.push(UNKNOWN),
        }
        rest = after.get(end + 1..).unwrap_or_default();
    }
    out + rest
}

/// Что подключают строки `import` и `mod` файла для `just`.
pub(crate) fn just_imports(body: &str) -> Vec<String> {
    let quoted = |text: &str| {
        let text = text.trim_start();
        let quote = text.chars().next().filter(|c| ['\'', '"'].contains(c))?;
        text[1..].split(quote).next().map(str::to_owned)
    };
    let mut all = Vec::new();
    for mut line in body.lines() {
        // Атрибут может стоять и в той же строке: `[private] mod x`.
        if line.starts_with('[') {
            line = line.rsplit_once(']').map_or("", |(_, rest)| rest.trim_start());
        }
        let after = |word: &str| {
            let rest = line.strip_prefix(word)?;
            Some(rest.strip_prefix('?').unwrap_or(rest))
        };
        if let Some(path) = after("import").and_then(quoted) {
            all.push(path);
        }
        let Some(rest) = after("mod").filter(|rest| rest.starts_with(char::is_whitespace)) else { continue };
        let rest = rest.trim_start();
        let end = rest.find(|c: char| !(c.is_alphanumeric() || "_-".contains(c))).unwrap_or(rest.len());
        let (name, rest) = rest.split_at(end);
        if name.is_empty() {
            continue;
        }
        // Где `just` ищет модуль: https://just.systems/man/en/modules1190.html
        match quoted(rest) {
            Some(path) => {
                all.extend(["/mod.just", "/justfile", "/.justfile"].map(|file| format!("{path}{file}")));
                all.push(path);
            }
            None => {
                let files = [".just", "/mod.just", "/justfile", "/.justfile"];
                all.extend(files.map(|file| format!("{name}{file}")));
            }
        }
    }
    all
}

/// Шаблон пути от корня репозитория. С переменной в начале путь неизвестно от чего, и папка
/// `Makefile` к нему не приписывается. Без единой буквы шаблон поймал бы всё подряд, и его нет.
pub(crate) fn pattern(base: &str, word: &str) -> Option<String> {
    let mut word = fold(word);
    // `..` после переменной уходит неизвестно откуда: остаток ищется в любой папке.
    if let Some((before, after)) = word.rsplit_once("../")
        && before.contains(UNKNOWN)
    {
        word = format!("{UNKNOWN}/{after}");
    }
    let path = if word.starts_with(UNKNOWN) {
        tidy_path(&word)?
    } else if word.starts_with(['/', '~']) {
        return None;
    } else {
        tidy_path(&format!("{base}/{word}"))?
    };
    let own = word.split('/').any(|part| part.chars().any(|c| !"*?.".contains(c) && c != UNKNOWN));
    own.then_some(path)
}

/// Подходит ли путь под шаблон: `*` и `?` не переходят через `/`, а на месте `UNKNOWN` — что угодно,
/// в том числе папки или ничего вместе с `/` после него.
pub(crate) fn matches(pattern: &str, path: &str) -> bool {
    wild(pattern.as_bytes(), path.as_bytes())
}

fn wild(pattern: &[u8], name: &[u8]) -> bool {
    let Some((&first, rest)) = pattern.split_first() else { return name.is_empty() };
    let any = |most: usize, rest: &[u8]| (0..=most).any(|at| wild(rest, &name[at..]));
    if first == UNKNOWN as u8 {
        any(name.len(), rest) || rest.strip_prefix(b"/").is_some_and(|rest| wild(rest, name))
    } else if first == b'*' {
        any(name.iter().position(|&c| c == b'/').unwrap_or(name.len()), rest)
    } else {
        name.split_first().is_some_and(|(&c, tail)| (first == c || first == b'?' && c != b'/') && wild(rest, tail))
    }
}

/// Зовёт ли скрипт `make` или `just`. Ищется слово вне комментария: лишний вопрос человеку дешевле,
/// чем пропущенный вызов через `timeout`, `docker compose exec` и подобное.
pub(crate) fn calls_build(script: &str) -> bool {
    script.lines().any(|line| {
        let words = line.split(|c: char| c.is_whitespace() || ";&|()`'\"".contains(c)).filter(|w| !w.is_empty());
        words
            .take_while(|w| !w.starts_with('#'))
            .any(|w| ["make", "gmake", "just"].contains(&w.rsplit('/').next().unwrap_or_default()))
    })
}

/// Настраивает ли файл тесты, линтер или CI: ослабив их, упавшую проверку «чинят» без кода.
fn is_settings(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    let names = [
        "phpunit.xml",
        "phpunit.xml.dist",
        "phpstan.neon",
        "phpstan.neon.dist",
        "pint.json",
        "pytest.ini",
        "tox.ini",
        "clippy.toml",
        "rustfmt.toml",
        ".golangci.yml",
        ".gitlab-ci.yml",
        "conftest.py",
    ];
    let starts = [".eslintrc", "eslint.config.", "vitest.config.", "jest.config.", "playwright.config."];
    under(path, ".github")
        || dotdir::names(GUARD).iter().any(|own| path == own || path.ends_with(&format!("/{own}")))
        || names.contains(&name)
        || starts.iter().any(|s| name.starts_with(s))
}
