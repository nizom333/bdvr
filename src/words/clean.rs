use std::path::Path;

use crate::arch::{Hot, Item, Strength as ArchStrength};
use crate::clean::Kind as Sweep;
use crate::dolt::Lost;
use crate::lesson::Lesson;
use crate::rate::Level;
use crate::retro::{self, Evidence, Sign, Strength};
use crate::summary::Dear;
use crate::tasks::said;
use crate::tidy::{Defect, Kind, Spot};

use super::*;

/// Место, которое нашла уборка.
pub fn spot(s: &Spot) -> String {
    let at: Vec<String> = s.paths.iter().zip(&s.lines).map(|(p, l)| format!("{p}:{l}")).collect();
    let n = s.size;
    let what = match s.kind {
        Kind::Function => format!("{} — функция {} на {n} строк", at.join(", "), s.name),
        Kind::Repeat if s.paths.len() == 1 => {
            format!("{}, повтор со строки {} — одинаковых строк {n}", at.join(", "), s.lines.last().unwrap_or(&1))
        }
        Kind::Repeat => format!("{} — одинаковых строк {n}", at.join(" и ")),
        Kind::Skipped => format!("{} — пропущенных тестов {n}, первый здесь", at.join(", ")),
        Kind::File => format!("{} — файл на {n} строк", s.paths.join(", ")),
        Kind::Hot => return format!("{} — менялся за три месяца {n} раз", s.paths.join(", ")),
    };
    if s.commits == 0 { what } else { format!("{what}; коммитов за три месяца {}", s.commits) }
}

/// Название задачи об одном месте.
pub fn spot_title(s: &Spot) -> String {
    let file = s.paths.first().and_then(|p| p.rsplit('/').next()).unwrap_or_default();
    let text = match s.kind {
        Kind::Function => format!("Разделить функцию {} в {file}", s.name),
        Kind::Repeat => format!("Убрать повтор в {file}"),
        Kind::Skipped => format!("Вернуть пропущенные тесты в {file}"),
        Kind::File => format!("Разделить файл {file}"),
        Kind::Hot => format!("Разобраться, почему часто меняют {file}"),
    };
    self::title(&text)
}

/// Чем проверить, что место исправлено.
pub fn spot_check(kind: Kind) -> &'static str {
    match kind {
        Kind::Function => "Функция разделена на части, каждая читается целиком",
        Kind::Repeat => "Повторяющийся код есть в одном месте",
        Kind::Skipped => "Пропущенные тесты идут или убраны вместе с объяснением, почему они не нужны",
        Kind::File => "Файл разделён по смыслу",
        Kind::Hot => "Названа причина частых правок и устранена та, что в коде",
    }
}

const TIDIED: &str = "Задачу завела уборка. Браться ли за неё, решает человек: пока она отложена.";

/// Описание задачи уборки.
pub fn tidy_task(what: &str, check: &str, spots: &[&Spot]) -> String {
    let found: Vec<String> = spots.iter().map(|s| format!("- {}", spot(s))).collect();
    let mut paths: Vec<String> = spots.iter().flat_map(|s| &s.paths).map(|p| format!("- `{p}`")).collect();
    paths.sort();
    paths.dedup();
    format!(
        "{}\n\nНашёл скрипт:\n{}\n\n{TIDIED}\n\n\
         ## Acceptance criteria\n\n\
         - [ ] {}\n\
         - [ ] Поведение прежнее: проверка проекта проходит, а тесты не удалены, не пропущены и не ослаблены\n\n\
         ## Where to look\n\n{}\n",
        one_line(what),
        found.join("\n"),
        one_line(check),
        paths.join("\n")
    )
}

/// Название и описание задачи о правиле линтера.
pub fn lint_task(title: &str, message: &str, seen: &[&Defect]) -> (String, String) {
    let list: Vec<String> = seen.iter().map(|d| format!("- ревью {}: {}", d.name, d.text)).collect();
    let text = format!(
        "Одну и ту же ошибку нашли разные ревью: её дешевле ловить без модели.\n\n{}\n\n{TIDIED}\n\n\
         ## Acceptance criteria\n\n\
         - [ ] Линтер проекта или скрипт в его проверке ловит эту ошибку: на примере с ней падает, на исправленном проходит\n\
         - [ ] Его сообщение говорит, что не так и как исправить: «{}»\n\
         - [ ] Поведение прежнее: проверка проекта проходит, а тесты не удалены, не пропущены и не ослаблены\n",
        list.join("\n"),
        one_line(message)
    );
    (format!("Правило линтера: {}", self::title(title)), text)
}

pub const TIDY_NOTHING: &str = "убирать нечего: нового скрипт не нашёл";

pub const TIDY_NONE: &str = "модель посмотрела найденное и задач не предложила";

/// Чем кончилась уборка.
pub fn tidied(ids: &[String]) -> String {
    format!(
        "задачи отложены. Вернуть нужные: {} {}. Затем bdvr run --group {}",
        said("bd undefer", "bdvr task undefer"),
        ids.join(" "),
        crate::tidy::GROUP
    )
}

/// Ответ на `bdvr tidy --every`.
pub fn tidy_every(n: u32) -> String {
    match n {
        0 => "сама уборка больше не запускается".into(),
        1 => "уборка будет запускаться после каждой влитой спецификации".into(),
        n => format!("уборка будет запускаться после каждых {n} влитых спецификаций"),
    }
}

/// Что будет запущено: называется до запуска.
pub fn arch_cost() -> String {
    format!(
        "проверка архитектуры: одна сессия {}, только читает; потолок — ${} по прайсу API",
        crate::arch::MODEL,
        crate::arch::BUDGET
    )
}

pub const ARCH_NONE: &str = "проверка архитектуры ничего не предложила";

pub fn arch_how() -> &'static str {
    said(
        "Взять пункт в спецификацию: bdvr arch --take <номер>. Пока не взят, в beads он не записан",
        "Взять пункт в спецификацию: bdvr arch --take <номер>. Пока не взят, в задачи он не записан",
    )
}

pub const ARCH_DUE: &str =
    "пора проверить архитектуру: bdvr arch (платная сессия; цена без запуска: bdvr arch --dry-run)";

/// Горячий файл, как его читает модель.
pub fn arch_hot(hot: &Hot) -> String {
    let with: Vec<String> = hot.with.iter().map(|(path, n)| format!("{path} ({n})")).collect();
    let together = if with.is_empty() { String::new() } else { format!("; вместе с: {}", with.join(", ")) };
    format!("- {}: изменений {}, из них исправлений багов {}{together}", hot.path, hot.commits, hot.fixes)
}

fn arch_strength(strength: ArchStrength) -> &'static str {
    match strength {
        ArchStrength::Strong => "сильная",
        ArchStrength::Worth => "стоит подумать",
        ArchStrength::Guess => "догадка",
    }
}

/// С отступом: строка рисунка не примется за отметку `arch:`, а в Markdown это блок кода.
fn drawn(sketch: &str, indent: &str) -> String {
    sketch.lines().map(|l| format!("{indent}{l}")).collect::<Vec<_>>().join("\n")
}

/// Пункт проверки, как его читает человек.
pub fn arch_item(number: usize, item: &Item) -> String {
    let strength = item.strength.map(|s| format!("[{}] ", arch_strength(s))).unwrap_or_default();
    let mut out = format!("{number}. {strength}{}", item.title);
    if number == 1 && !item.why.is_empty() {
        out += &format!("\n   начать с него: {}", item.why);
    }
    out += &format!("\n   мешает: {}\n   где: {}\n   станет лучше: {}", item.hurts, item.places.join(", "), item.gain);
    if !item.removal.is_empty() {
        out += &format!("\n   если убрать: {}", item.removal);
    }
    if !item.sketch.is_empty() {
        out += &format!("\n   было — стало:\n{}", drawn(&item.sketch, "      "));
    }
    out
}

/// Описание эпика из пункта проверки.
pub fn arch_epic(item: &Item) -> String {
    let places: Vec<String> = item.places.iter().map(|p| format!("- `{p}`")).collect();
    let mut out = format!(
        "Пункт проверки архитектуры. Браться ли за него, решает человек: пока эпик отложен.\n\n\
         ## Что мешает\n\n{}\n\n## Где в коде\n\n{}\n\n## Что станет лучше\n\n{}\n",
        item.hurts,
        places.join("\n"),
        item.gain
    );
    if let Some(strength) = item.strength {
        out += &format!("\n## Сила рекомендации\n\n{}\n", arch_strength(strength));
    }
    if !item.removal.is_empty() {
        out += &format!("\n## Если убрать модуль\n\n{}\n", item.removal);
    }
    if !item.sketch.is_empty() {
        out += &format!("\n## Было — стало\n\n{}\n", drawn(&item.sketch, "    "));
    }
    out
}

/// Ответ на `bdvr arch --take`.
pub fn arch_taken(id: &str) -> String {
    let undefer = said("bd undefer", "bdvr task undefer");
    format!("заведён отложенный эпик {id}. Дальше: {undefer} {id}, затем /bdvr-tickets {id} разложит его на задачи")
}

/// Ответ на `bdvr arch --every`.
pub fn arch_every(n: u32) -> String {
    match n {
        0 => "проверку архитектуры очередь больше не предлагает".into(),
        1 => "очередь будет предлагать проверку архитектуры после каждой влитой спецификации".into(),
        n => format!("очередь будет предлагать проверку архитектуры после каждых {n} влитых спецификаций"),
    }
}

/// Что будет запущено: называется до запуска.
pub fn retro_cost() -> String {
    format!(
        "уроки: одна сессия {}, только читает; потолок — ${} по прайсу API",
        crate::retro::MODEL,
        crate::retro::BUDGET
    )
}

pub const RETRO_EMPTY: &str = "разбирать нечего: трудностей за это время не записано";
pub const RETRO_NONE: &str = "уроки ничего нового не предложили";
pub const RETRO_HOW: &str =
    "Взять предложение в задачу: bdvr retro --take <номер>. Правила и настройки сама команда не меняет";
pub const RETRO_NO_READY: &str = "сессия замолчала без READY, и очередь вернула её к работе";

pub fn retro_reread(what: &str, times: u32) -> String {
    format!("прочитано повторно ({times} раз сверх первого): {what}")
}

pub fn retro_long(what: &str, chars: usize) -> String {
    format!("ответ в {} тыс. знаков: {what}", chars / 1000)
}

pub fn retro_dear(d: &Dear) -> String {
    let level = match d.level {
        Level::Simple => "простых",
        Level::Medium => "средних",
        Level::Hard => "сложных",
    };
    format!("{} токенов, а медиана {level} задач — {}", d.tokens, d.median)
}

/// Кто внёс исправленный баг: событие задачи, его видно в `bdvr log` и на карточке.
pub fn bug_by(tasks: &[String]) -> String {
    if tasks.is_empty() {
        "кто внёс, не видно по истории".to_owned()
    } else {
        format!("внесла {}", tasks.join(", "))
    }
}

/// Больше файлов свидетельству не нужно: остальное видно в задаче.
const BUG_FILES: usize = 3;

/// Исправленный баг одной строкой. Причина — последней: обрезают конец.
pub fn retro_bug(l: &Lesson) -> String {
    let mut files = l.files[..l.files.len().min(BUG_FILES)].join(", ");
    if l.files.len() > BUG_FILES {
        files += &format!(" и ещё {}", l.files.len() - BUG_FILES);
    }
    let files = if files.is_empty() { String::new() } else { format!("; файлы: {files}") };
    let why = if l.why.is_empty() { "не записана".to_owned() } else { l.why.join(" ") };
    format!("{}{files}; причина: {why}", bug_by(&l.tasks))
}

/// Свидетельства по разделам: это печатает --dry-run и читает модель.
pub fn retro_list(evidence: &[Evidence]) -> String {
    let mut out = Vec::new();
    let mut last = None;
    for e in evidence {
        if last != Some(e.sign) {
            last = Some(e.sign);
            out.push(format!(
                "{}:",
                match e.sign {
                    Sign::Problem => "Комментарии PROBLEM",
                    Sign::Returned => "Возвраты",
                    Sign::Check => "Упавшие проверки",
                    Sign::Flaky => "Нестабильные проверки",
                    Sign::Reread => "Повторное чтение",
                    Sign::Long => "Ответы длиннее 10 тыс. знаков",
                    Sign::Dear => "Задачи дороже похожих",
                    Sign::Bug => "Исправленные баги",
                }
            ));
        }
        out.push(format!("- {}: {}", e.task, e.text));
    }
    out.join("\n")
}

fn retro_kind(kind: retro::Kind) -> &'static str {
    use retro::Kind;
    match kind {
        Kind::Check => "проверка",
        Kind::Rule => "правило",
        Kind::Navigation => "навигация",
        Kind::Tool => "инструмент",
        Kind::Access => "доступ",
    }
}

fn retro_strength(strength: Strength) -> &'static str {
    match strength {
        Strength::Strong => "сильная",
        Strength::Medium => "средняя",
        Strength::Weak => "слабая",
    }
}

/// Предложение, как его читает человек.
pub fn retro_item(number: usize, item: &retro::Item) -> String {
    let why = if item.why_no_check.is_empty() {
        String::new()
    } else {
        format!("\n   почему не проверкой: {}", item.why_no_check)
    };
    format!(
        "{number}. [{}, {}] {}\n   что сделать: {}{why}\n   где: {}\n   свидетели: {}",
        retro_kind(item.kind),
        retro_strength(item.strength),
        item.title,
        item.change,
        item.place,
        item.witnesses.join(", ")
    )
}

/// Описание задачи из предложения.
pub fn retro_task(item: &retro::Item) -> String {
    let why = if item.why_no_check.is_empty() {
        String::new()
    } else {
        format!("\n\nПочему не проверкой: {}", item.why_no_check)
    };
    format!(
        "Предложение bdvr retro ({}).\n\n## Что сделать\n\n{}{why}\n\n## Где\n\n{}\n\n## Свидетели\n\n{}\n\n\
         ## Acceptance criteria\n\n\
         - [ ] {}\n\
         - [ ] Поведение прежнее: проверка проекта проходит, а тесты не удалены, не пропущены и не ослаблены\n",
        retro_kind(item.kind),
        item.change,
        item.place,
        item.witnesses.join(", "),
        item.change
    )
}

/// Ответ на `bdvr retro --take`.
pub fn retro_taken(id: &str) -> String {
    let undefer = said("bd undefer", "bdvr task undefer");
    format!("заведена отложенная задача {id}. Отдать очереди: {undefer} {id}")
}

pub fn space(bytes: u64) -> String {
    let (value, unit) = match bytes {
        b if b >= 1_000_000_000 => (b as f64 / 1e9, "ГБ"),
        b if b >= 1_000_000 => (b as f64 / 1e6, "МБ"),
        b => (b as f64 / 1e3, "КБ"),
    };
    format!("{value:.1} {unit}").replace('.', ",")
}

pub const CLEAN_NOTHING: &str = "убирать нечего";

pub const CLEAN_FOUND: &str = "Можно убрать (удаляет bdvr clean --yes):";

pub const CLEAN_KEPT: &str = "Оставлено:";

pub const CLEAN_RUNNING: &str = "очередь проекта идёт: её рабочие копии, ветки и журналы пропущены";

pub fn clean_no_base(base: Option<&str>) -> String {
    match base {
        Some(base) => format!("нет ветки {base}: рабочие копии и ветки не проверялись"),
        None => "основная ветка не найдена (develop, main, master): рабочие копии и ветки не проверялись — \
                 bdvr config set queue.base <ветка>"
            .into(),
    }
}

pub fn clean_branch(branch: &str, copy: Option<&Path>, size: u64) -> String {
    match copy {
        Some(copy) => format!("ветка {branch} и рабочая копия {} — {}", copy.display(), space(size)),
        None => format!("ветка {branch}"),
    }
}

pub fn clean_board(dir: &Path, project: &Path, size: u64) -> String {
    format!("доска {} (проекта {} нет) — {}", dir.display(), project.display(), space(size))
}

pub fn clean_blank(count: usize, size: u64) -> String {
    format!("доски без единой записи: {count} — {}", space(size))
}

pub fn clean_log(file: &Path, size: u64) -> String {
    format!("журнал {} — {}", file.display(), space(size))
}

pub fn clean_shot(file: &Path, size: u64) -> String {
    format!("снимок {} — {}", file.display(), space(size))
}

pub fn clean_server(server: &Lost) -> String {
    let Lost { pid, project, memory } = server;
    format!("сервер базы, процесс {pid} (проекта {} нет) — {} памяти", project.display(), space(*memory))
}

/// Почему осиротевший сервер базы остался.
pub const CLEAN_SERVER_STAYS: &str = "не остановился за 5 секунд, остановите его сами";

pub fn clean_kind(kind: Sweep) -> &'static str {
    match kind {
        Sweep::Copies => "Копии влитых задач",
        Sweep::Branches => "Ветки",
        Sweep::Logs => "Старые журналы",
        Sweep::Shots => "Снимки закрытых задач",
        Sweep::Servers => "Серверы базы без проекта",
        Sweep::Boards => "Доски удалённых проектов",
    }
}

pub fn clean_unmerged(branch: &str, base: &str) -> String {
    format!("ветка {branch}: задача закрыта, но не всё из ветки есть в {base}")
}

/// Чем кончилась уборка после эпика.
pub fn clean_after(count: usize, size: u64) -> String {
    format!("уборка после эпика. {}", clean_freed(count, size))
}

pub fn clean_dirty(branch: &str) -> String {
    format!("ветка {branch}: в рабочей копии есть незакоммиченное")
}

pub fn clean_elsewhere(branch: &str, at: &Path) -> String {
    format!("ветка {branch}: открыта не в копии очереди — {}", at.display())
}

pub fn clean_precious(branch: &str, file: &str) -> String {
    format!("ветка {branch}: в рабочей копии есть {file}, такого в проекте нет — перенесите или удалите сами")
}

pub fn clean_total(count: usize, size: u64) -> String {
    // У серверов базы места на диске нет.
    let size = if size == 0 { String::new() } else { format!(", {}", space(size)) };
    format!("Всего: {count}{size}")
}

pub fn clean_removed(line: &str) -> String {
    format!("убрано: {line}")
}

pub fn clean_failed(line: &str, why: &str) -> String {
    format!("не убрано: {line}: {why}")
}

pub fn clean_freed(count: usize, size: u64) -> String {
    if size == 0 {
        return format!("Убрано: {count}");
    }
    format!("Убрано: {count}, освободилось {} (по размеру файлов; клоны занимали меньше)", space(size))
}

pub const CLEAN_DOUBT: &str = "Решите сами (bdvr clean это не трогает):";

pub const CLEAN_STALE: &str = "Устарело:";

pub const STALE_PATH: &str = "в проекте этого больше нет";

pub const DOUBT_UNTRACKED: &str = "нет в git";

pub const DOUBT_BUILD: &str = "папка сборки";

pub const DOUBT_LOG: &str = "журнал другой программы";

pub const DOUBT_SCRIPT: &str = "скрипт, на который никто не ссылается";

pub const DOUBT_DOCUMENT: &str = "документ, на который никто не ссылается";

pub const DOUBT_BRANCH: &str = "не ветка очереди";

pub const DOUBT_BRANCH_MERGED: &str = "не ветка очереди, влита в основную";

pub const DOUBT_BRANCH_AHEAD: &str = "не ветка очереди, не влита в основную";

pub fn doubt_branch(branch: &str) -> String {
    format!("ветка {branch}")
}

pub fn clean_doubt(what: &str, why: &str, size: Option<u64>) -> String {
    match size {
        Some(size) => format!("{what} — {why}, {}", space(size)),
        None => format!("{what} — {why}"),
    }
}

pub fn clean_stale(file: &str, line: usize, path: &str) -> String {
    format!("{file}:{line}: нет {path}")
}
