//! Документы: ссылка ведёт к файлу, каждая глава названа там, где её ищут, обзор остаётся обзором.

use std::fs;
use std::path::Path;
use std::process::Command;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// Пути из git: чужие черновики и `docs/private` в папке могут лежать, но их никто не обещал.
fn tracked(paths: &[&str]) -> Vec<String> {
    let out = Command::new("git").args(["ls-files", "--"]).args(paths).current_dir(ROOT).output().unwrap();
    let all: Vec<_> = String::from_utf8(out.stdout).unwrap().lines().map(String::from).collect();
    assert!(!all.is_empty(), "git не назвал ни одного файла: {paths:?}");
    all
}

fn read(path: &str) -> String {
    fs::read_to_string(Path::new(ROOT).join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Адреса ссылок на соседние файлы, без якоря.
fn links(text: &str) -> Vec<&str> {
    let all = text.split("](").skip(1).filter_map(|rest| rest.split_once(')'));
    all.filter_map(|(to, _)| to.split('#').next()).filter(|to| !to.is_empty() && !to.contains("://")).collect()
}

/// Пути `docs/….md`, названные в тексте; часть чужого адреса (`site.com/docs/…`) — не путь.
fn named(text: &str) -> Vec<String> {
    let own = |c: &char| c.is_ascii_alphanumeric() || "/_-.".contains(*c);
    let starts = text.match_indices("docs/").map(|(at, _)| at).filter(|at| !text[..*at].ends_with('/'));
    let all = starts.map(|at| text[at..].chars().take_while(own).collect::<String>());
    all.map(|p| p.trim_end_matches('.').to_owned()).filter(|p| p.ends_with(".md")).collect()
}

/// Разделы, названные словами после документа: `docs/RESEARCH.md`, «Проверка проекта».
fn sections(text: &str) -> Vec<(String, &str)> {
    let own = |c: char| c.is_ascii_alphanumeric() || "/_-".contains(c);
    let all = text.match_indices(".md").filter_map(|(at, end)| {
        let rest = text[at + end.len()..].trim_start_matches('`').strip_prefix(", «")?;
        let name = text[..at].rsplit(|c| !own(c)).next()?;
        Some((format!("{name}.md"), rest.split_once('»')?.0))
    });
    all.collect()
}

#[test]
fn every_link_leads_to_a_file() {
    for doc in tracked(&["README.md", "CLAUDE.md", "docs"]) {
        let folder = Path::new(ROOT).join(&doc).parent().unwrap().to_owned();
        for to in links(&read(&doc)) {
            assert!(folder.join(to).exists(), "{doc}: ссылка ведёт к файлу, которого нет: {to}");
        }
    }
    for file in tracked(&["src", "scripts", "skills", "Makefile", "CLAUDE.md"]) {
        for path in named(&read(&file)) {
            assert!(Path::new(ROOT).join(&path).exists(), "{file}: назван документ, которого нет: {path}");
        }
    }
}

/// Раздел переезжает в другую главу, а отсылка к нему остаётся.
#[test]
fn every_section_named_in_words_is_in_that_document() {
    let docs = tracked(&["README.md", "CLAUDE.md", "docs"]);
    let mut seen = 0;
    for file in docs.iter().cloned().chain(tracked(&["src", "scripts", "skills", "Makefile"])) {
        for (doc, section) in sections(&read(&file)) {
            let Some(at) = docs.iter().find(|d| **d == doc || d.ends_with(&format!("/{doc}"))) else { continue };
            let there = read(at).lines().any(|l| l.starts_with('#') && l.contains(section));
            assert!(there, "{file}: в {at} нет раздела «{section}»");
            seen += 1;
        }
    }
    assert!(seen > 0, "отсылки пишутся иначе: проверять нечего");
}

/// Человек находит главу по README, сессия — по CLAUDE.md.
#[test]
fn every_chapter_is_named_where_people_and_sessions_look() {
    let (readme, claude) = (read("README.md"), read("CLAUDE.md"));
    for path in tracked(&["docs"]) {
        let name = path.trim_start_matches("docs/");
        assert!(links(&readme).contains(&path.as_str()), "README.md: добавьте в таблицу ссылку на {path}");
        assert!(claude.contains(&format!("`{name}`")), "CLAUDE.md: добавьте в таблицу глав `{name}`");
    }
}

/// У окна мало файлов, и новый легко забыть.
#[test]
fn every_file_of_the_window_is_in_the_code_chapter() {
    let chapter = read("docs/code.md");
    for path in tracked(&["window/src"]) {
        let row = format!("| `{path}` |");
        assert!(chapter.contains(&row), "docs/code.md: добавьте строку таблицы {row} — что знает этот файл");
    }
}

#[test]
fn the_overview_stays_short() {
    let size = read("README.md").len();
    assert!(size <= 15 * 1024, "README.md — обзор до 15 КБ, сейчас {size} байт: подробности перенесите в главу docs/");
}

/// Без `--project` выбор уходит в личный файл и переводит сразу все проекты человека.
#[test]
fn a_store_switch_is_told_for_one_project_only() {
    let mut seen = 0;
    for file in tracked(&["README.md", "CLAUDE.md", "docs", "src", "skills", "scripts"]) {
        for (n, line) in read(&file).lines().enumerate() {
            for told in line.split("config set tasks.store").skip(1) {
                let command = told.split('`').next().unwrap_or(told);
                assert!(
                    command.contains("--project"),
                    "{file}:{}: допишите --project после значения tasks.store, иначе команда переключит все проекты",
                    n + 1
                );
                seen += 1;
            }
        }
    }
    assert!(seen > 0, "команду пишут иначе: проверять нечего");
}

/// Одно предложение — одна строка (CLAUDE.md, «Где что описано»): вторая фраза на той же строке
/// не видна в разнице. Внутри скобок и обратных кавычек точка не конец фразы, как и в «см.».
#[test]
fn one_sentence_is_one_line() {
    let mut bad = Vec::new();
    for doc in tracked(&["docs"]) {
        let mut fence = false;
        for (n, line) in read(&doc).lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("```") {
                fence = !fence;
                continue;
            }
            if !fence && !t.starts_with(['|', '#']) && sentence_breaks(line) {
                bad.push(format!("{doc}:{}", n + 1));
            }
        }
    }
    assert!(bad.is_empty(), "вторая фраза на той же строке — перенесите её на новую строку с отступом: {bad:?}");
}

/// Есть ли на строке граница фразы: точка, `!`, `?` или `…`, пробел и заглавная буква вне кода и скобок.
fn sentence_breaks(line: &str) -> bool {
    const ABBREVIATIONS: [&str; 8] = ["см.", "напр.", "т.д.", "т.е.", "др.", "стр.", "вкл.", "им."];
    let chars: Vec<char> = line.chars().collect();
    let (mut code, mut depth) = (false, 0i32);
    for i in 0..chars.len() {
        match chars[i] {
            '`' => code = !code,
            '(' if !code => depth += 1,
            ')' if !code => depth -= 1,
            '.' | '!' | '?' | '…' if !code && depth == 0 && chars.get(i + 1) == Some(&' ') => {
                let word: String = chars[..=i]
                    .iter()
                    .rev()
                    .take_while(|c| !c.is_whitespace())
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let next = chars.get(i + 2).copied().unwrap_or(' ');
                let number = word.trim_end_matches('.').chars().all(|c| c.is_ascii_digit());
                if (next.is_uppercase() || next == '«' || next == '`')
                    && !number
                    && !ABBREVIATIONS.contains(&word.as_str())
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// Сессии этого проекта берут скиллы из `.claude/skills`, а не из `skills/`.
#[test]
fn the_skills_of_this_project_are_the_ones_the_program_ships() {
    for path in tracked(&["skills"]) {
        let copy = format!(".claude/{path}");
        assert!(read(&path) == read(&copy), "{copy} отстала: `cp {path} {copy}` и закоммитьте");
    }
}
