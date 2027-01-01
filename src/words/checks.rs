use std::collections::BTreeMap;
use std::time::Duration;

use crate::config::{Personal, Stamp};
use crate::ending::SCRIPT;
use crate::finish::{CHECK as PROJECT_CHECK, Flaw};
use crate::kinds::Before;
use crate::scripts::GUARD;

use super::*;

/// Проверку сохранили: автору — конец её вывода, чтобы видеть, отчего она упала.
pub fn accept_saved(name: &str, tail: &str) -> String {
    format!(
        "saved {name}: it fails with code 1, as it should before the code. Make sure it fails because the behaviour is missing, \
         not because of the check itself (a wrong query, a missing scope, a typo). Its last lines:\n{tail}"
    )
}

/// Справка `bdvr accept add`: что значат коды скрипта и какие переменные он получает.
pub fn accept_add_help(minutes: u32) -> String {
    format!(
        "Записать проверку: скрипт из stdin или --file запускается здесь же и сохраняется, \
         только если упал с кодом 1 — поведения ещё нет.\n\
         Код скрипта: 0 — поведение есть, проверка не нужна (не сохраняется); \
         1 — поведения нет (сохраняется); любой другой — проверка сломана (не сохраняется, \
         исправить и записать снова).\n\
         Срок одной проверки — {minutes} минут, меняется настройкой checks.accept_minutes.\n\
         Переменные: BDV_TASK — ветка задачи, а у проверки, отложенной до конца эпика, — проверяемый коммит; BDV_TMP — папка для временных файлов."
    )
}

pub const ACCEPT_PROVES: &str = "not saved: the check passes before the task is done, so it proves nothing";

pub fn accept_broken(code: Option<i32>, tail: &str, minutes: u32) -> String {
    let code = code.map_or_else(
        || format!("it did not finish in {minutes} minutes (the person's setting checks.accept_minutes)"),
        |c| format!("exit code {c}"),
    );
    format!(
        "not saved: {code}. A check exits with 1 when the behaviour is missing; any other code means the check \
         itself cannot run (a missing command, a script error, no server). Its last lines:\n{tail}"
    )
}

pub const ACCEPT_BROKEN_RUN: &str = "an acceptance check cannot run: it failed for a reason other than the behaviour. If this folder lacks what the project needs (dependencies, containers), set it up and run again; otherwise record a `QUESTION:` comment on the task with the output below and wait for the user.";

pub const ACCEPT_CHANGED_RUN: &str = "an acceptance check was not run: its file is not the one that was recorded. Running again or setting up the folder will not help, and the file is not yours to edit or re-record: record a `QUESTION:` comment on the task with the lines below and wait for the user.";

/// Пометка в `bdvr accept list`.
pub const ACCEPT_CHANGED_MARK: &str = "  — изменена";

/// Сколько изменённых ключей файла настроек назвать: личный config бывает длинным.
const KEYS_SHOWN: usize = 6;

/// Хуки и настройки git, которые стали не такими, с какими согласился человек. Кто менял и когда,
/// очередь не знает: отпечаток один на проект и живёт между запусками.
pub fn git_changed(names: &[String], keys: &BTreeMap<String, Vec<String>>) -> String {
    let line = |name: &String| {
        let what = keys.get(name).map(|all| {
            let more = all.len().saturating_sub(KEYS_SHOWN);
            let more = if more > 0 { format!(" и ещё {more}") } else { String::new() };
            format!(" ({}{more})", all[..all.len().min(KEYS_SHOWN)].join(", "))
        });
        format!("{name}: изменён без вашего согласия{}", what.unwrap_or_default())
    };
    names.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// Личный файл настроек стал другим. Кто его менял, очередь не знает, как и с настройками git.
pub fn person_changed(person: &Personal, now: &Stamp) -> String {
    let was = &person.sealed;
    let how = match (&was.text, &now.text, &now.link) {
        _ if was.link != now.link => match &now.link {
            Some(to) => format!("стал ссылкой на {to}"),
            None => "был ссылкой, а теперь нет".to_owned(),
        },
        (None, Some(_), _) => "появился".to_owned(),
        (Some(_), None, _) => "удалён".to_owned(),
        _ => "изменён".to_owned(),
    };
    let mut lines = vec![format!("{}: {how} без вашего согласия", person.path.display())];
    let or = |value: Option<String>| value.unwrap_or_else(|| "не задано".to_owned());
    lines.extend(was.changed(now).into_iter().map(|(key, old, new)| format!("  {key}: {} → {}", or(old), or(new))));
    lines.join("\n")
}

pub const PERSON_LOADED: &str = "  сейчас файл другой, но очередь прочла этот при run или resume";

/// Начало задачи с изменённым личным файлом: она пойдёт, а встанет перед слиянием.
pub fn person_changed_early(what: &str) -> String {
    format!("личный файл настроек не тот, с которым вы согласились: перед слиянием задача спросит вас.\n{what}")
}

/// Сверять настройки git не с чем: ниже назовут все, какие есть.
pub const GIT_UNSEALED: &str = "прежний отпечаток настроек git не найден: проверьте нынешние и согласитесь";

/// То же, но в начале задачи: она ещё пойдёт, а встанет перед слиянием.
pub fn git_changed_early(what: &str) -> String {
    format!(
        "настройки git не те, с которыми вы согласились. Новые фильтры и драйверы слияния очередь не выполняет, \
         а перед слиянием задача остановится и спросит вас.\n{what}"
    )
}

/// То же в конце спецификации: `retry` есть только у задач.
pub fn git_changed_whole(what: &str) -> String {
    format!("{what}\n  если это ваши правки, согласиться и продолжить: bdvr resume")
}

pub fn git_moved(names: &[String]) -> String {
    format!("пока шла проверка, изменились настройки git: {}. Проверьте их и повторите", names.join(", "))
}

pub fn git_unread(error: &anyhow::Error) -> String {
    format!("настройки git после слияния не прочитаны, о хуках из него очередь может спросить: {error:#}")
}

fn check_touched(name: &str) -> String {
    format!("{name}: проверка изменена, пока задачу делала сессия")
}

pub fn accept_changed(name: &str) -> String {
    format!("{name}: проверка изменена после записи")
}

/// Лента: сессия писала тесты, но не запускала. `end` — есть ли чем проверить эпик целиком.
pub fn tests_later(end: bool) -> String {
    if end {
        "тесты не запускались: прогон в конце эпика".into()
    } else {
        format!(
            "тесты не запускались, и прогона в конце эпика не будет: в общей ветке нет ни {SCRIPT}, ни {PROJECT_CHECK}"
        )
    }
}

/// Лента: приёмочные проверки задачи ждут конца эпика.
pub fn accept_later(count: usize) -> String {
    format!("приёмка отложена до конца эпика, проверок: {count}")
}

/// Лента: итог приёмочных проверок; `whose` — задачи они или всего эпика.
pub fn acceptance(whose: &str, count: usize, failed: usize, took: Duration) -> String {
    format!("{whose}: прошло {} из {count}, {} с", count - failed, took.as_secs())
}

/// Строка отчёта у проекта без проверок.
pub const NO_CHECKS: &str = "у задачи проверок нет";

/// Отложенные приёмочные проверки не те, что были у задач; имена — «задача: проверка».
pub fn later_changed(names: &[String]) -> String {
    let lines: Vec<_> = names.iter().map(|n| format!("{n}: проверка изменена, пока ждала конца эпика")).collect();
    lines.join("\n")
}

pub fn later_broken(what: &str) -> String {
    format!("сломана приёмочная проверка\n{what}\n  исправьте её и продолжите: bdvr resume")
}

/// Комментарий задаче, которую открыла снова приёмка в конце эпика.
pub fn later_failed(what: &str) -> String {
    let text = format!(
        "Задача открыта снова: в конце эпика не прошли её приёмочные проверки. Её код уже в общей ветке, и поверх него лежит работа следующих задач: сломать поведение могли и они. Исправить поведение для любых данных, а не для одного примера из проверки, и запустить тесты этой части. Проверки очередь повторит сама в конце эпика.\n\nНе работает:\n{what}"
    );
    // Вывод чужой программы: с нулевым знаком bd не запустился бы.
    text.chars().filter(|c| matches!(c, '\n' | '\t') || !c.is_control()).collect()
}

pub const TESTS_NOW: &str = "session.tests: later здесь не действует: тесты ждут конца только у эпика с общей веткой, здесь их запускают сессии";

pub fn accept_missing(failed: usize, all: usize) -> String {
    format!(
        "acceptance checks failed: {failed} of {all}. They were written from the task's acceptance criteria before the code. \
         Fix the behaviour for every input, not for the one example a check uses, commit, then run this again. Does not work:"
    )
}

/// Начало строки ленты о принятом без человека: по нему сводка находит такие строки.
pub const ACCEPTED: &str = "принято без человека: ";

pub fn accepted_change(line: &str) -> String {
    format!("{ACCEPTED}{line}")
}

pub fn accepted_unseen(lines: &[String]) -> String {
    format!("ревью выключено, и принятое без человека никто не проверял: {}", lines.join("; "))
}

pub fn overlapped(files: &str) -> String {
    format!("общая ветка влита без конфликтов, совпали файлы: {files}; проверяю сам")
}

/// Строки сторожа настроек: по ним же сверяется согласие человека.
pub fn check_settings_changed(path: &str) -> String {
    format!("{path}: изменены настройки проверок")
}

pub fn hook_changed(path: &str) -> String {
    format!("{path}: хук или сервер выполняет команды на вашем компьютере")
}

/// Команда сама запускается, а какой скрипт она зовёт, по ней не видно.
pub fn script_unread(file: &str, word: &str) -> String {
    format!("{file}: не понять, какой скрипт запускает «{word}», — его правку сторож не заметит, впишите его в {GUARD}")
}

pub fn commands_unread(file: &str) -> String {
    format!("{file}: команды из него прочесть не вышло — правку их скриптов сторож не заметит, впишите их в {GUARD}")
}

pub fn script_outside(path: &str) -> String {
    format!("{path}: ссылка ведёт из проекта или никуда — правку этого скрипта сторож не увидит")
}

pub fn flow_skill_changed(path: &str) -> String {
    format!("{path}: по этому скиллу работают следующие сессии очереди")
}

pub fn build_changed(path: &str) -> String {
    format!("{path}: файл сборки: через него идёт проверка проекта")
}

/// Что не дало влить работу.
pub fn flaw(flaw: &Flaw) -> String {
    match flaw {
        Flaw::Held { before, .. } => match before {
            Before::Check => "задача с остановкой: работа сдана, проверить её разрешаете вы",
            Before::Accept => "задача с остановкой: начать приёмку разрешаете вы",
            Before::Merge => "задача с остановкой: всё прошло, влить разрешаете вы",
        }
        .into(),
        Flaw::Unreviewed => {
            "проверка безопасности не ответила за пять минут: коммиты задачи на безопасность не проверены".into()
        }
        Flaw::Uncommitted { files } => format!("не всё закоммичено\n{files}"),
        Flaw::Conflict { files } => format!("конфликт с общей веткой\n{files}"),
        Flaw::NewCode { files } => format!("новый код общей ветки менял те же файлы: {files}"),
        Flaw::Moved { files } if files.is_empty() => "работа изменилась, пока шла проверка".into(),
        Flaw::Moved { files } => format!("пока шла проверка, появились файлы\n{files}"),
        Flaw::TestsCut { tests, .. } => {
            format!("тестов стало меньше или изменены настройки, которые принимаете только вы\n{}", tests.join("\n"))
        }
        Flaw::Check { code: None, minutes, .. } => {
            format!("проверка проекта {}", late(*minutes, "checks.task_minutes"))
        }
        Flaw::Check { code: Some(code), tail, .. } if *code > 128 => {
            let how = match code - 128 {
                9 => "её убили, чаще всего — от нехватки памяти".to_owned(),
                11 => "упал процесс тестов (segfault)".to_owned(),
                signal => format!("её остановил сигнал {signal}"),
            };
            format!(
                "проверка проекта оборвалась с кодом {code}: {how}\nТесты не провалены; поправьте стенд и верните: bdvr retry\n{tail}"
            )
        }
        Flaw::Check { tail, .. } => format!("не прошла проверка проекта\n{tail}"),
        Flaw::Accept { what, .. } => format!("не прошла приёмка\n{what}"),
        Flaw::CheckChanged => {
            "задача меняет проверку или настройки проекта (check, final, env или config.json в папке .bdvr или прежней .bdv): внесите эту правку в общую ветку сами".into()
        }
        Flaw::UserFiles => "общая ветка открыта у вас, и мешают ваши незакоммиченные файлы".into(),
        Flaw::AcceptBroken { what } => format!("сломана приёмочная проверка\n{what}"),
        Flaw::ChecksChanged { names, .. } => names.iter().map(|n| check_touched(n)).collect::<Vec<_>>().join("\n"),
        Flaw::GitChanged { names, keys, .. } => git_changed(names, keys),
        Flaw::PersonChanged { what, .. } => what.clone(),
        Flaw::Failed { error } => error.clone(),
    }
}
