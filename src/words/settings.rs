use crate::advice::{Advice, Turn};
use crate::claude::Without;
use std::path::Path;

use jiff::{SignedDuration, Timestamp};

use crate::kinds::{Answer, Before, Kind, Own, Rule, Sign};
use crate::settings::{Entry, Kind as Setting, Origin, Section, Value};
use crate::whatif::{Fix, NIGHTS};

use super::*;

/// Строка ленты перед первой сессией: скилл проекта не тот, что вшит в программу. Очередь всё равно
/// идёт: человек мог править его нарочно.
pub fn skill_drift(name: &str) -> String {
    format!("скилл {name} отличается от вшитого в программу. Если это не ваши правки: bdvr setup --skills --force")
}

/// Строка ленты: сессия возьмёт общую копию скилла, а не проектную.
pub fn skill_shared(name: &str, account: &Path) -> String {
    let place = account.join("skills").join(name);
    format!("скилл {name} берётся из общей папки, а не из проекта: {}. Подробнее: bdvr setup", place.display())
}

/// Команда, которая уберёт общие копии скиллов. Выполняет её человек: копии нужны и другим проектам.
pub fn remove_shared(account: &Path, names: &[&str]) -> String {
    let dirs = names.iter().map(|n| format!(" '{}'", account.join("skills").join(n).display()));
    format!("rm -r{}", dirs.collect::<String>())
}

/// Скилла очереди нет ни в общей папке, ни в коммите, с которого начнётся рабочая копия.
pub fn no_skill(name: &str, branch: Option<&str>) -> String {
    let place = branch.map_or_else(|| "в проекте".to_owned(), |b| format!("в ветке {b}"));
    format!("нет скилла {name} {place}: поставьте его командой bdvr setup --skills и закоммитьте .claude/skills")
}

/// Ответ `bdvr setup --skills`.
pub fn skills_installed(placed: &[&str], kept: &[&str]) -> String {
    let mut out = Vec::new();
    if !placed.is_empty() {
        out.push(format!("поставлены в .claude/skills проекта: {}", placed.join(", ")));
        out.push("закоммитьте их: рабочие копии задач видят только коммит".to_owned());
    }
    if !kept.is_empty() {
        out.push(format!("не тронуты, текст другой или на пути ссылка: {}", kept.join(", ")));
        out.push("заменить текст вшитым в программу: bdvr setup --skills --force".to_owned());
    }
    if out.is_empty() {
        out.push("скиллы потока уже стоят в проекте".to_owned());
    }
    out.join("\n")
}

pub const NOT_SECTIONS: &str = "в файле должен быть объект с разделами";

pub fn not_json(error: &str) -> String {
    format!("не JSON ({error})")
}

pub fn not_a_section(name: &str) -> String {
    format!("«{name}» — не раздел: внутри должны быть ключи с значениями")
}

pub fn no_setting(key: &str, known: &str) -> String {
    format!("нет настройки «{key}». Есть: {known}")
}

pub fn bad_value(key: &str, given: &str, kind: Setting) -> String {
    format!("{key}: «{given}» не подходит. Допустимо: {}", allowed(kind))
}

pub fn allowed(kind: Setting) -> String {
    match kind {
        Setting::Bool => "да или нет".to_owned(),
        Setting::Int { min, max: u32::MAX } => format!("целое число, от {min}"),
        Setting::Int { min, max } => format!("целое от {min} до {max}"),
        Setting::Dollars => "целое число долларов, от 1".to_owned(),
        Setting::Percent => "целое от 1 до 100, проценты".to_owned(),
        Setting::Prompt => "команда с {id} — на это место встанет задача".to_owned(),
        Setting::Branch => "имя ветки".to_owned(),
        Setting::Program => "путь к программе: полный или с ~/".to_owned(),
        Setting::Names => "имена через запятую: буквы, цифры, «.», «_», «-», «@»".to_owned(),
        Setting::Folders => "папки внутри проекта через запятую, например target/debug/build".to_owned(),
        Setting::Choice(all) => all.join(", "),
        Setting::Model => "haiku, sonnet, opus, fable, account или полное имя модели без пробелов".to_owned(),
        Setting::Advisor => "none, haiku, sonnet, opus, fable или полное имя модели без пробелов".to_owned(),
        Setting::Account => "имя аккаунта из accounts или main".to_owned(),
        Setting::Stops => {
            "none или остановки через запятую: code — показать план до кода, check, accept и merge — ждать вас перед \
             проверкой, приёмкой и слиянием"
                .to_owned()
        }
        Setting::Hours => {
            "дни и часы через запятую, например mon-fri 23-9, sat-sun 0-24: дни mon tue wed thu fri sat sun (без них — \
             каждый день), часы целые от 0 до 24, 23-9 — до утра следующего дня"
                .to_owned()
        }
        Setting::Time => "время суток, например 08:30".to_owned(),
        Setting::Answer => {
            "wait — ждать вас, now — агент решает сам сразу, или минуты до его решения, не больше недели (10080)"
                .to_owned()
        }
        Setting::Key => "один знак: латинская буква, цифра или знак; h j k l, q и пробел служебные".to_owned(),
    }
}

/// Отказ в служебной клавише: чья она.
pub fn service_key(key: char) -> String {
    match key {
        'q' => "клавиша «q» служебная: выход".to_owned(),
        ' ' => "пробел — служебная клавиша".to_owned(),
        '?' => "клавиша «?» служебная: список всех клавиш".to_owned(),
        _ => format!("клавиша «{key}» служебная: перемещение по списку"),
    }
}

/// Отказ на Enter, Tab, стрелки и прочие клавиши без знака.
pub const SERVICE_KEY: &str = "эта клавиша служебная: действию отдают букву, цифру или знак";

pub fn key_taken(key: &Value, holder: &str) -> String {
    format!("клавиша «{}» занята: «{}» ({holder})", shown(key), setting_title(holder))
}

pub fn key_is_personal(key: &str) -> String {
    format!("{key}: задаётся только в вашем файле, не в файле проекта")
}

pub const NOT_ACCOUNTS: &str = "accounts — не список";

pub const NOT_KINDS: &str = "kinds — не список";

pub fn bad_kind(item: &str) -> String {
    format!(
        "kinds: запись {item}: нужны name (не повтор), label или path (что-то одно; путь от корня проекта) и stops или answer. stops: {}; answer: {}",
        allowed(Setting::Stops),
        allowed(Setting::Answer)
    )
}

/// Остановки словами.
fn stops(rule: Rule) -> String {
    let named = rule
        .words()
        .into_iter()
        .map(|word| match word {
            "code" => "перед кодом",
            "check" => "перед проверкой",
            "accept" => "перед приёмкой",
            _ => "перед слиянием",
        })
        .collect::<Vec<_>>();
    match named.split_last() {
        None => "остановок нет".into(),
        Some((last, [])) => (*last).into(),
        Some((last, rest)) => format!("{} и {last}", rest.join(", ")),
    }
}

/// Сколько вопрос агента ждёт человека.
fn answer(answer: Answer) -> String {
    match answer {
        Answer::Wait => "вопросы ждут вас".into(),
        Answer::After(0) => "вопросы агент решает сам сразу".into(),
        Answer::After(n) => format!("вопросы агент решает сам через {}", minutes(n)),
    }
}

pub fn minutes(n: u32) -> String {
    format!("{n} {}", many(n.into(), ["минуту", "минуты", "минут"]))
}

/// Файл проекта хочет ждать ответа меньше, чем велел человек. `left` — что осталось.
pub fn answer_kept(name: &str, left: Answer) -> String {
    let name = kind_name(name);
    match left {
        Answer::After(n) => format!(
            "файл проекта не сокращает ожидание вашего ответа для вида «{name}»: {}. Сократить его можете только вы",
            minutes(n)
        ),
        Answer::Wait => format!(
            "файл проекта не разрешает агенту решать вопросы за вас для вида «{name}». Разрешить это можете только вы"
        ),
    }
}

/// Предложение изменить правило вида: что увидено в прошлом и что поменять.
pub fn advice(one: &Advice) -> String {
    let name = kind_name(&one.subject.name);
    let changed = match one.turn {
        Turn::Loosen => one.from.beyond(one.to),
        Turn::Tighten => one.to.beyond(one.from),
    };
    let stops = [
        (changed.code, "на плане до кода"),
        (changed.check, "перед проверкой"),
        (changed.accept, "перед приёмкой"),
        (changed.merge, "перед слиянием"),
    ];
    let stops = stops.into_iter().filter_map(|(on, stop)| on.then_some(stop)).collect::<Vec<_>>().join(", ");
    // Без единой остановки меняется только ожидание ответа на вопрос агента.
    let (free, wait) = match stops.is_empty() {
        true => ("не ждать ответа на вопросы".to_owned(), "ждать ответа на вопросы".to_owned()),
        false => (format!("не ждать вас {stops}"), format!("ждать вас {stops}")),
    };
    match one.turn {
        Turn::Loosen => {
            format!("«{name}»: подряд принято без правок задач: {}. Можно отпустить: {free}.", one.count)
        }
        Turn::Tighten => format!(
            "«{name}»: из последних {} задач вы потом правили {}. Лучше звать раньше: {wait}.",
            one.of, one.count
        ),
    }
}

/// Имя вида: у своего — как назвал человек, у остальных — из настроек.
fn kind_name(name: &str) -> &str {
    if Kind::ALL.iter().any(|kind| kind.key() == name) { setting_title(name) } else { name }
}

/// Файл проекта не просит остановки, которую поставил человек. `left` — что осталось.
pub fn stops_kept(name: &str, left: Rule) -> String {
    format!(
        "файл проекта не снимает вашу остановку для вида «{}»: {}. Снять её можете только вы",
        kind_name(name),
        stops(left)
    )
}

/// Строка `bdvr config` о своём виде.
pub fn own_kind(own: &Own) -> String {
    let sign = match &own.sign {
        Sign::Label(label) => format!("метка {label}"),
        Sign::Path(path) => format!("путь {path}"),
    };
    let questions = own.rule.answer.map(|a| format!("; {}", answer(a))).unwrap_or_default();
    format!("{}: {sign} — {}{questions}", own.name, stops(own.rule))
}

pub const OWN_KINDS: &str = "Свои виды задач";

pub const RULES_CHOSEN: &str = "вы поменяли, где звать вас по видам задач";

pub const RULES_KEPT: &str = "в папке проекта открыта не та ветка, с которой начата очередь: остановки, которые файл проекта ставил раньше, остаются";

pub const KINDS_CHANGED: &str = "свои виды задач и их остановки взяты из настроек заново";

pub fn bad_account(item: &str) -> String {
    format!(
        "accounts: запись {item} пропущена. Нужны name (не «main» и не повтор; буквы, цифры, ._-@) и dir (полный путь или с ~/)"
    )
}

pub fn not_account_dir(dir: &Path) -> String {
    format!("{} — не папка: назовите папку настроек аккаунта Claude Code", dir.display())
}

pub fn account_listed(name: &str) -> String {
    format!("эта папка уже в списке под именем «{name}»")
}

pub fn no_account(name: &str, known: &str) -> String {
    format!("нет аккаунта «{name}». Есть: {known}. Новый — в accounts вашего файла настроек")
}

/// Очередь упёрлась в лимит, а у других аккаунтов он есть.
pub fn spare(names: &[String]) -> String {
    format!(
        "запас есть на аккаунте: {}. Сама очередь не переключается; перейти: bdvr stop, затем bdvr run … --account {}",
        names.join(", "),
        names[0]
    )
}

/// Список сессий другого аккаунта, где работает сессия прежней очереди.
pub fn account_unlisted(dir: &Path) -> String {
    format!("сессии прежней очереди на аккаунте {}", dir.display())
}

pub const ACCOUNTS: &str = "Аккаунты";

pub fn account(name: &str, dir: &Path) -> String {
    format!("  {name}  {}", dir.display())
}

/// Окно лимита подписки и возраст показания.
pub fn account_limit(window: &str, used: f64, resets: Timestamp, age: SignedDuration) -> String {
    format!("    лимит «{window}»: {used:.0}% потрачено, сброс {} (показание: {})", clock(resets), long_ago(age))
}

pub const NO_ACCOUNT_DIR: &str = "    папки нет: войдите в аккаунт командой CLAUDE_CONFIG_DIR=<папка> claude";

pub const NO_READING: &str = "    лимиты не прочитались";

pub fn skipped(path: &Path, why: &str) -> String {
    format!("{}: {why} — пропущено", path.display())
}

pub fn not_saved(path: &Path, why: &str) -> String {
    format!("{}: {why}. Файл не тронут: исправьте его или удалите", path.display())
}

pub fn not_plain(path: &Path) -> String {
    format!("{}: ссылка или имя в другом регистре, настройки проекта берутся только из обычного файла", path.display())
}

pub const NO_SUCH_HERE: &str = "такой настройки здесь нет";

pub const ONLY_ID: &str = "подставляется только {id}";

pub const NO_UNLIMITED: &str = "«без потолка» здесь нет, действует queue.cap";

pub fn imported(key: &str, value: &Value, from: &str) -> String {
    format!("взято: {key} = {} (из {from})", shown(value))
}

pub fn not_imported(name: &str, why: &str) -> String {
    format!("пропущено: {name} — {why}")
}

pub fn already_set(key: &str) -> String {
    format!("{key} уже задано в bdvr, оставлено как есть")
}

pub fn no_bdv(path: &Path) -> String {
    format!("{}: файла нет, переносить нечего", path.display())
}

pub const CHANGED_MEANWHILE: &str = "файл с тех пор изменился, прочитайте его заново";

pub fn section(section: Section) -> &'static str {
    match section {
        Section::Tasks => "Задачи",
        Section::Queue => "Очередь",
        Section::Stops => "Когда звать",
        Section::Git => "Ветки",
        Section::Models => "Модели",
        Section::Effort => "Усилие",
        Section::Advisor => "Советник",
        Section::Rate => "Оценка",
        Section::Review => "Ревью",
        Section::Checks => "Проверки",
        Section::Found => "Находки",
        Section::Clean => "Уборка после эпика",
        Section::Session => "Сессии",
        Section::Ui => "Экран",
        Section::Window => "Окно",
        Section::Keys => "Клавиши",
    }
}

pub fn setting_help(key: &str) -> &'static str {
    match key {
        "tasks.store" => {
            "где задачи: beads — в beads, own — в своём хранилище bdvr; один проект переключают с --project; пока очередь не закончена, не меняется"
        }
        "tasks.backup_days" => "сколько дневных копий своего хранилища задач хранить",
        "tasks.backup_months" => "сколько месячных копий своего хранилища задач хранить",
        "queue.parallel" => "сколько задач делать сразу, 1–3",
        "queue.ask" => "спрашивать перед каждой следующей задачей",
        "queue.ahead" => "начинать следующую независимую задачу, пока сданную проверяют; с --no-branch не действует",
        "queue.land_groups" => {
            "готовую группу вливать в основную ветку, как эпик: ревью, полный прогон, слияние; проект может только выключить"
        }
        "queue.accept_changes" => {
            "не ждать вас из-за убранных тестов, скиллов и рискованных мест; проект может только выключить"
        }
        "queue.cap" => "потолок цены задачи, $ по прайсу API",
        "queue.cap_tokens" => "потолок токенов задачи, в миллионах",
        "queue.cap_tokens_bug" => {
            "потолок токенов бага, в миллионах; действует меньший из двух, проект может только ниже"
        }
        "queue.budget" => "предел расходов на запуск очереди, $",
        "queue.day_budget" => "предел расходов на сутки по проекту, $",
        "queue.pace" => "не брать новых задач, пока лимит подписки тратится быстрее времени",
        "queue.week_limit" => "на скольких % недельного лимита не брать новых задач; проект может только ниже",
        "queue.prompt" => "команда сессии; {id} — задача",
        "queue.effort" => "усилие всех сессий: auto — по effort.*, model — уровень самой модели",
        "queue.base" => "основная ветка; не задана — develop, если она есть",
        "queue.min_free" => "не начинать задачу, пока свободно меньше, ГБ",
        "queue.fresh_above" => "исправления — новой сессии, если контекст прежней больше, тыс. токенов",
        "queue.quiet" => "не звать уведомлениями",
        "queue.call_command" => "своя программа для уведомлений; только в вашем файле",
        "queue.hours" => "в какие часы недели брать новые задачи; не заданы — всегда; только в вашем файле",
        "queue.auto_start" => {
            "в начале часов очереди начинать готовое из «Дальше» без вас; проект может только выключить"
        }
        "queue.present" => {
            "в какие часы недели вы на месте; без queue.hold_questions ничего не меняет; только в вашем файле"
        }
        "queue.hold_questions" => {
            "пока вас нет (queue.present), вопросы копить, а вперёд пускать задачи без остановок; проект может только выключить"
        }
        "queue.digest_at" => "во сколько утром присылать итоги; не задано — не присылать; только в вашем файле",
        "queue.awake" => "не давать компьютеру уснуть, пока очередь работает; проект может только выключить",
        "queue.plugged" => "без розетки новых задач не начинать, начатые доводить; проект может только включить",
        "queue.account" => "аккаунт Claude Code для сессий очереди, имя из accounts",
        "stops.simple" => {
            "простые задачи: code — показать план до кода, check, accept, merge — ждать вас перед проверкой, приёмкой, слиянием; проект может только добавить"
        }
        "stops.medium" => {
            "средние и неоценённые задачи: code — показать план до кода, check, accept, merge — ждать вас перед проверкой, приёмкой, слиянием; проект может только добавить"
        }
        "stops.hard" => {
            "сложные задачи: code — показать план до кода, check, accept, merge — ждать вас перед проверкой, приёмкой, слиянием; проект может только добавить"
        }
        "stops.bug" => {
            "баги: code — показать план до кода, check, accept, merge — ждать вас перед проверкой, приёмкой, слиянием; проект может только добавить"
        }
        "stops.money" => {
            "задачи с меткой risk:high и файлы входа и доступа: code — показать план до кода, check, accept, merge — ждать вас перед проверкой, приёмкой, слиянием; проект может только добавить"
        }
        "stops.database" => {
            "файлы миграций базы: code — показать план до кода, check, accept, merge — ждать вас перед проверкой, приёмкой, слиянием; проект может только добавить"
        }
        "stops.checks" => {
            "убранные тесты, настройки проверок и скиллы: code — показать план до кода, check, accept, merge — ждать вас перед проверкой, приёмкой, слиянием; проект может только добавить"
        }
        "answers.simple" => {
            "простые задачи: сколько вопрос агента ждёт вас — wait, now или минуты; потом агент решает сам; проект может только дольше"
        }
        "answers.medium" => {
            "средние и неоценённые задачи: сколько вопрос агента ждёт вас — wait, now или минуты; потом агент решает сам; проект может только дольше"
        }
        "answers.hard" => {
            "сложные задачи: сколько вопрос агента ждёт вас — wait, now или минуты; потом агент решает сам; проект может только дольше"
        }
        "answers.bug" => {
            "баги: сколько вопрос агента ждёт вас — wait, now или минуты; потом агент решает сам; проект может только дольше"
        }
        "answers.money" => {
            "деньги и вход, в задаче или в самом вопросе: сколько вопрос агента ждёт вас — wait, now или минуты; потом агент решает сам; проект может только дольше"
        }
        "answers.database" => {
            "база и удаление данных, в задаче или в самом вопросе: сколько вопрос агента ждёт вас — wait, now или минуты; потом агент решает сам; проект может только дольше"
        }
        "answers.checks" => {
            "ослабление проверок, в задаче или в самом вопросе: сколько вопрос агента ждёт вас — wait, now или минуты; потом агент решает сам; проект может только дольше"
        }
        "git.land" => {
            "кто вливает готовое: auto — очередь сразу, ask — сначала смотрите вы, pr — через pull request; проект: только строже"
        }
        "git.push" => "что уходит на сервер: none — ничего, base — основная ветка, all — и общая ветка спецификации",
        "git.release" => "ветка выпусков, её двигают bdvr release и срочные исправления; не задана — выпусков нет",
        "git.secrets" => {
            "искать ключи и пароли перед отправкой на сервер; нашлись — отправите вы; выключить может только ваш файл"
        }
        "queue.launches" => "сколько раз запускать одну задачу, потом она ждёт вас, 1–10",
        "retro.every" => "после каждого N-го закрытого эпика запускать bdvr retro (платная сессия); 0 — нет",
        "queue.log_days" => "журналы очереди старше стольких дней убирает bdvr clean",
        "found.keep_days" => "столько дней после закрытия задачи bdvr clean хранит её снимки",
        "clean.copies" => "убирать самой рабочие копии влитых задач вместе с ветками; проект может только выключить",
        "clean.branches" => "убирать самой влитые ветки очереди без копий; проект может только выключить",
        "clean.logs" => "убирать самой журналы старше queue.log_days; проект может только выключить",
        "clean.shots" => "убирать самой ненужные снимки находок; проект может только выключить",
        "clean.servers" => "останавливать самой серверы базы, чьего проекта нет; проект может только выключить",
        "clean.boards" => "убирать самой доски удалённых проектов; проект может только выключить",
        "queue.fixes" => {
            "сколько раз агент исправляет не прошедшее проверку; потом — вы (или сначала модель сильнее), 0–10"
        }
        "queue.stronger" => "после неудачных исправлений взять модель сильнее; проект: только выключить",
        "queue.whole_fixes" => {
            "сколько раз подряд очередь сама чинит упавший полный прогон, потом зовёт вас; 0 — сразу вас; проект: только меньше"
        }
        "queue.remerges" => {
            "сколько раз очередь берёт свежее и повторяет полный прогон, если основную ветку сдвинули; 0 — сразу зовёт вас; проект: только меньше"
        }
        "queue.split" => "слишком большую задачу очередь делит сама до начала; проект: только выключить",
        "queue.silence" => "занятая сессия молчит столько минут — её место отдают другой задаче, от 10",
        "checks.task_minutes" => "срок проверки задачи .bdvr/check, минуты; он же у bdvr revert",
        "checks.final_minutes" => "срок полного прогона .bdvr/final, минуты",
        "checks.accept_minutes" => "срок одной приёмочной проверки, минуты",
        "session.compact" => "на скольких токенах сессия сжимает контекст; auto — решает Claude Code",
        "session.mcp" => "давать сессии MCP-серверы из .mcp.json проекта; их описания идут в каждый запрос",
        "session.keep_plugins" => "плагины, которые остаются в сессии сверх security-guidance, через запятую",
        "session.tests" => "part — сессия гоняет тесты своей части; later — пишет, а запускает их прогон в конце эпика",
        "session.build" => {
            "папки сборки, которые копия задачи получает готовыми, через запятую; Rust — target/debug/build"
        }
        "session.long_output" => {
            "ответ команды длиннее стольких знаков — в файл, сессии начало, конец и строки с ошибками"
        }
        "models.simple" => "модель простой задачи",
        "models.medium" => "модель средней задачи",
        "models.hard" => "модель сложной задачи",
        "effort.simple" => "усилие простой задачи; model — уровень самой модели",
        "effort.medium" => "усилие средней задачи",
        "effort.hard" => "усилие сложной задачи",
        "advisor.simple" => "советник простой задачи",
        "advisor.medium" => "советник средней задачи",
        "advisor.hard" => "советник сложной задачи",
        "rate.enabled" => "оценивать сложность и риск; нет — без метки идёт на models.medium",
        "rate.model" => "модель оценщика",
        "review.enabled" => "ревью спецификации или группы перед слиянием; проект может только включить",
        "review.model" => "модель ревью; проект может только сильнее",
        "review.effort" => "усилие полного ревью; проект может только выше",
        "review.fixes_effort" => "усилие ревью исправлений; проект может только выше",
        "review.rounds" => "кругов «ревью — исправление», 1–3; проект может только больше",
        "review.small_budget" => "предел ревью до 100 изменённых строк, $, не выше review.budget; проект: только выше",
        "review.medium_budget" => "предел ревью от 101 до 500 строк, $, не выше review.budget; проект: только выше",
        "review.budget" => "верхний предел одного ревью, $; проект может только выше",
        "review.security_stop" => "плагин security-guidance проверяет сессии и в конце хода; коммиты — всегда",
        "ui.theme" => "цвета экрана; terminal — цвета самого терминала",
        "ui.card" => "где карточка задачи: right — справа от списка, bottom — под ним; не задана — по ширине окна",
        "ui.list_width" => "ширина списка в процентах экрана, когда карточка справа; не задана — по месту",
        "ui.round" => "закруглённые метки: auto — в терминалах, что рисуют их сами, on — всегда, off — никогда",
        "ui.view" => "вид задач: state, specs, groups — список, board — канбан; клавиша вида пишет сюда",
        "ui.open" => {
            "где открывать сессию: inside — справа от списка, here — поверх bdvr, tab — вкладкой (tmux, Herdr)"
        }
        "window.theme" => "тема окна для Mac: system — как в системе, light, dark",
        "window.session" => "где окно открывает сессию задачи: inside — справа от списка, window — в отдельном окне",
        "window.editor" => "чем окно открывает файлы и изменения; не задано — первым найденным редактором",
        "window.icon" => "значок в строке меню Mac: с ним программа живёт и без открытого окна",
        "window.login" => "открывать окно при входе в Mac",
        "keys.pause" => "остановить или продолжить очередь, в списке задач",
        "keys.answer" => "ответить на вопрос задачи, в списке задач",
        "keys.open" => "открыть сессию задачи, в списке задач",
        "keys.retry" => "вернуть отложенную задачу в работу, в списке задач",
        "keys.check" => "проверить работу как есть, в списке задач",
        "keys.stronger" => "отдать не прошедшую проверку задачу модели сильнее",
        "keys.unmet" => "убрать критерий, по которому задача не проходит",
        "keys.drop" => "убрать задачу из очереди или вернуть, в списке задач",
        "keys.search" => "поиск по ID и заголовку, в списке задач",
        "keys.filter" => "следующий фильтр списка задач, с Shift — предыдущий",
        "keys.closed" => "фильтр «Готово» и обратно, в списке задач",
        "keys.ready" => "фильтр «Начать» и обратно, в списке задач",
        "keys.groups" => "вид: по состоянию, по этапам, по группам или канбан",
        "keys.group" => "записать отмеченные или выбранную задачу в группу, в списке задач",
        "keys.start" => "начать очередь на отмеченных задачах или на выбранной строке",
        "keys.defer" => "отложить задачу или эпик, отложенную вернуть, в списке задач",
        "keys.copy" => "скопировать ID задачи, в списке задач",
        "keys.copy_command" => "скопировать команду, открывающую сессию задачи, в списке задач",
        "keys.found" => "записать находку ручной проверки, в списке задач; с Shift — разобрать записанное",
        _ => "",
    }
}

pub fn origin(origin: Origin) -> &'static str {
    match origin {
        Origin::Flag => "флаг запуска",
        Origin::Project => "этот проект",
        Origin::Person => "все проекты",
        Origin::Default => "умолчание",
    }
}

/// Название настройки на вкладке «Настройки».
pub fn setting_title(key: &str) -> &'static str {
    match key {
        "tasks.store" => "Где задачи",
        "tasks.backup_days" => "Дневных копий задач",
        "tasks.backup_months" => "Месячных копий задач",
        "queue.parallel" => "Задач сразу",
        "queue.ask" => "Спрашивать перед задачей",
        "queue.ahead" => "Следующая во время проверки",
        "queue.land_groups" => "Вливать готовые группы",
        "queue.accept_changes" => "Не ждать из-за тестов и скиллов",
        "queue.cap" => "Потолок цены задачи, $",
        "queue.cap_tokens" => "Потолок токенов, млн",
        "queue.cap_tokens_bug" => "Потолок токенов бага, млн",
        "queue.budget" => "Предел на запуск, $",
        "queue.day_budget" => "Предел на сутки, $",
        "queue.pace" => "Темп по лимиту подписки",
        "queue.week_limit" => "Предел недели, %",
        "queue.prompt" => "Команда сессии",
        "queue.effort" => "Усилие всех сессий",
        "queue.base" => "Основная ветка",
        "queue.min_free" => "Свободное место, ГБ",
        "queue.fresh_above" => "Новая сессия выше, тыс.",
        "queue.quiet" => "Без уведомлений",
        "queue.call_command" => "Своя команда уведомлений",
        "queue.hours" => "Часы очереди",
        "queue.auto_start" => "Начинать самой",
        "queue.present" => "Я на месте",
        "queue.hold_questions" => "Копить вопросы до вас",
        "queue.digest_at" => "Присылать итоги утром",
        "queue.awake" => "Не давать уснуть",
        "queue.plugged" => "Только от розетки",
        "queue.account" => "Аккаунт",
        "stops.simple" => "Простые",
        "stops.medium" => "Средние",
        "stops.hard" => "Сложные",
        "stops.bug" => "Баги",
        "stops.money" => "Деньги и вход",
        "stops.database" => "База данных",
        "stops.checks" => "Тронуты проверки",
        "answers.simple" => "Вопросы: простые",
        "answers.medium" => "Вопросы: средние",
        "answers.hard" => "Вопросы: сложные",
        "answers.bug" => "Вопросы: баги",
        "answers.money" => "Вопросы: деньги и вход",
        "answers.database" => "Вопросы: база данных",
        "answers.checks" => "Вопросы: проверки",
        "git.land" => "Кто вливает готовое",
        "git.push" => "Отправка на сервер",
        "git.release" => "Ветка выпусков",
        "git.secrets" => "Ключи перед отправкой",
        "queue.launches" => "Запусков задачи",
        "queue.fixes" => "Исправлений задачи",
        "queue.stronger" => "Модель сильнее",
        "queue.whole_fixes" => "Исправлений полного прогона",
        "queue.remerges" => "Повторов после сдвига ветки",
        "queue.split" => "Делить большие задачи",
        "retro.every" => "Уроки: каждые N эпиков",
        "queue.log_days" => "Хранить журналы, дней",
        "found.keep_days" => "Хранить снимки, дней",
        "clean.copies" => "Копии влитых задач",
        "clean.branches" => "Влитые ветки",
        "clean.logs" => "Старые журналы",
        "clean.shots" => "Ненужные снимки",
        "clean.servers" => "Серверы без проекта",
        "clean.boards" => "Доски без проекта",
        "queue.silence" => "Тишина сессии, мин",
        "checks.task_minutes" => "Срок проверки, мин",
        "checks.final_minutes" => "Срок прогона, мин",
        "checks.accept_minutes" => "Срок приёмки, мин",
        "session.compact" => "Потолок контекста",
        "session.mcp" => "MCP-серверы проекта",
        "session.keep_plugins" => "Оставить плагины",
        "session.tests" => "Тесты в сессиях",
        "session.build" => "Готовая сборка",
        "session.long_output" => "Длинные ответы в файл",
        "models.simple" | "effort.simple" | "advisor.simple" => "Простая задача",
        "models.medium" | "effort.medium" | "advisor.medium" => "Средняя задача",
        "models.hard" | "effort.hard" | "advisor.hard" => "Сложная задача",
        "rate.enabled" => "Оценивать задачи",
        "rate.model" => "Модель оценщика",
        "review.enabled" => "Ревью перед слиянием",
        "review.model" => "Модель ревью",
        "review.effort" => "Усилие ревью",
        "review.fixes_effort" => "Усилие ревью исправлений",
        "review.rounds" => "Кругов ревью",
        "review.small_budget" => "Ревью до 100 строк, $",
        "review.medium_budget" => "Ревью до 500 строк, $",
        "review.budget" => "Потолок ревью, $",
        "review.security_stop" => "Безопасность: конец хода",
        "ui.theme" => "Тема",
        "ui.card" => "Карточка",
        "ui.list_width" => "Ширина списка, %",
        "ui.round" => "Закругления",
        "ui.open" => "Открывать сессию",
        "ui.view" => "Вид задач",
        "window.theme" => "Тема окна",
        "window.session" => "Сессия в окне",
        "window.editor" => "Редактор файлов",
        "window.icon" => "Значок в строке меню",
        "window.login" => "Открывать при входе в Mac",
        "keys.pause" => "Пауза очереди",
        "keys.answer" => "Ответить",
        "keys.open" => "Открыть сессию задачи",
        "keys.retry" => "Вернуть в работу",
        "keys.check" => "Проверить как есть",
        "keys.stronger" => "Отдать модели сильнее",
        "keys.unmet" => "Убрать критерий",
        "keys.drop" => "Убрать задачу",
        "keys.search" => "Поиск",
        "keys.filter" => "Фильтр, с Shift назад",
        "keys.closed" => "Фильтр «Готово»",
        "keys.ready" => "Фильтр «Начать»",
        "keys.groups" => "Вид: список, канбан",
        "keys.group" => "Записать в группу",
        "keys.start" => "Начать очередь",
        "keys.defer" => "Отложить или вернуть",
        "keys.copy" => "Скопировать ID",
        "keys.copy_command" => "Скопировать команду входа",
        "keys.found" => "Записать находку",
        _ => "",
    }
}

pub const OWN_NAME: &str = "своё имя…";

pub const NOT_CHANGED: &str = "не изменено";

pub fn nothing_to_reset(to: Origin) -> String {
    format!("в «{}» эта настройка не задана — нечего убирать", origin(to))
}

pub fn weakens(to: Origin) -> String {
    format!("Это ослабляет проверки. Записать в «{}»? y — да", origin(to))
}

pub fn saved(to: Origin) -> String {
    format!("записано: {}", origin(to))
}

pub fn reset(to: Origin, now: &Value, from: Origin) -> String {
    format!("убрано из «{}»; действует {} — {}", origin(to), shown(now), origin(from))
}

pub fn saved_but(to: Origin, now: &Value, from: Origin, only_stronger: bool) -> String {
    let why = if only_stronger { ": проект может только усилить" } else { "" };
    format!("записано: {}, но здесь действует {} — {}{why}", origin(to), shown(now), origin(from))
}

/// Строка `bdvr config`: ключ, значение, откуда оно, пояснение.
pub fn setting(entry: &Entry, value: &Value, origin: Origin) -> String {
    let value = shown(value);
    let origin = self::origin(origin);
    format!("{:<21} {value:<5} {origin:<13} {}", entry.key, setting_help(entry.key))
}

pub fn shown(value: &Value) -> String {
    match value {
        Value::Bool(true) => "да".to_owned(),
        Value::Bool(false) => "нет".to_owned(),
        Value::Int(n) => n.to_string(),
        Value::Text(t) => t.to_string(),
        Value::Unset => "—".to_owned(),
    }
}

pub const NOT_MEASURED: &str = "не замерено";
pub const MEASURE_DEFAULT: &str = "умолчания";
pub const MEASURE_NOW: &str = "нынешние настройки";
pub const ONLY_NAME: &str = "Здесь хранятся только имена переменных: значение берётся из вашего окружения.";
pub const NOT_A_NAME: &str = "Это не имя переменной: латинские буквы, цифры и _, не с цифры.";
pub const CHECK_CHANGED: &str = "Файл проверки изменился после того, как вы его видели. Прочтите и запустите ещё раз.";

pub const NOT_PLAIN_PATH: &str = "Здесь только путь от папки проекта: без *, ?, .. и без / в начале.";

pub const NOT_A_PATH: &str = "Это не путь и не шаблон: пустое и строки с # в начале не принимаются.";

pub fn measure_without(without: Without) -> &'static str {
    match without {
        Without::Rule => "без правила очереди",
        Without::Memory => "без CLAUDE.md",
        Without::Files => "без Read, Edit, Write",
    }
}

/// Строка под ключом `session.*`: сколько токенов в начале сессии.
pub fn start_cost(default: Option<u64>, current: Option<u64>, key: &str) -> String {
    let shown = |n: Option<u64>| n.map_or_else(|| NOT_MEASURED.to_owned(), |n| n.to_string());
    if default.is_none() && current.is_none() {
        return format!("      старт сессии: {NOT_MEASURED}");
    }
    let note = if key == "session.compact" { " (от этого ключа не зависит)" } else { "" };
    format!("      старт сессии, токены: с умолчанием {}, сейчас {}{note}", shown(default), shown(current))
}

pub fn measured(what: &str, tokens: u64, dollars: f64) -> String {
    let price = format!("{dollars:.2}").replace('.', ",");
    format!("замер: {what} — {tokens} токенов на старте, сессия стоила ${price}")
}

/// Строка ленты: `resume` применил к идущей очереди другое значение.
pub fn changed(key: &str, was: &Value, now: &Value) -> String {
    format!("настройка {key}: было {}, стало {}", shown(was), shown(now))
}

/// Строка ленты: в окне поменяли «Звать меня».
pub fn called(accept: bool, always: bool) -> &'static str {
    if always {
        return "звать меня: всегда — каждая задача покажет план и встанет перед слиянием";
    }
    if accept {
        "«Звать меня»: только в беде"
    } else {
        "«Звать меня»: на важном"
    }
}

/// «Если бы так было последние 7 ночей».
pub fn whatif_would(calls: usize) -> String {
    format!("Позвала бы {}", times(calls))
}

pub fn whatif_actual(nights: usize, calls: usize) -> String {
    let span = match (nights % 10, nights % 100) {
        (1, n) if n != 11 => format!("эту {nights} ночь"),
        _ => format!("эти {nights} {}", many(nights as u64, ["ночь", "ночи", "ночей"])),
    };
    format!("На самом деле за {span} звала {}.", times(calls))
}

fn times(n: usize) -> String {
    format!("{n} {}", many(n as u64, ["раз", "раза", "раз"]))
}

/// Сколько ночей видно, когда не все; `None` — видны все.
pub fn whatif_seen(seen: usize) -> Option<String> {
    match seen {
        0 => Some("Истории ещё нет: считать не по чему.".into()),
        n if n < NIGHTS => Some(format!("Данные есть только за {n} из {NIGHTS} ночей.")),
        _ => None,
    }
}

pub fn whatif_missed(tasks: usize) -> String {
    let what = many(tasks as u64, ["задачу, которую", "задачи, которые", "задач, которые"]);
    format!("Пропустила бы {tasks} {what} вы потом правили:")
}

pub fn whatif_fix(fix: Fix) -> &'static str {
    match fix {
        Fix::Plan => "план",
        Fix::Held(Before::Check) => "проверка",
        Fix::Held(Before::Accept) => "приёмка",
        Fix::Held(Before::Merge) => "слияние",
        Fix::Reverted => "откат",
        Fix::Bug => "баг",
    }
}
