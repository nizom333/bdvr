use std::path::{Path, PathBuf};

use crate::tasks::said;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::Serialize;

use crate::board::{Delay, Reason as Delayed};
use crate::decided::{Case, What};
use crate::digest::{Digest, State};
use crate::dolt;
use crate::engine::{NotTaken, Parked, Pause, Why};
use crate::finish::Flaw;
use crate::flaky;
use crate::kinds::Before;
use crate::machine::Strain;
use crate::places;
use crate::plan;
use crate::rate::{self, Plan};
use crate::rules;
use crate::sessions::{Doing, Overview};
use crate::summary::Reason;
use crate::work::{Carrier, Stray};

use super::*;
use crate::forest::Target;

/// Заголовок и строки `status --sessions`.
pub fn sessions(all: &Overview) -> String {
    let (Some(rows), Some(without)) = (&all.sessions, &all.without_session) else {
        let why = all.error.as_deref().unwrap_or_default();
        return format!("список сессий не прочитался, что идёт — неизвестно: {why}");
    };
    let mut lines: Vec<String> = rows
        .iter()
        .map(|r| {
            let state = match r.state {
                Doing::WaitsForUser => "ждёт вас",
                Doing::Silent => "молчит",
                Doing::Working => "работает",
                Doing::WaitsForCommand => "ждёт свою команду",
                Doing::Done => "закончила",
            };
            let about = r.issue.as_deref().unwrap_or("—");
            format!("{}  {about}  {state}  {}", r.id, line(&r.name))
        })
        .collect();
    if rows.is_empty() {
        lines.push("сессий в проекте нет".to_owned());
    }
    if !without.is_empty() {
        lines.push(format!("в работе без сессии: {}", without.join(", ")));
    }
    lines.join("\n")
}

pub const UNLISTED: &str = "claude agents: список сессий недоступен, спрошу ещё раз";

pub fn no_tasks() -> &'static str {
    said(
        "bd list вернул пусто, хотя очередь ведёт задачи: считаю это сбоем чтения, а не концом работы. Если задачи удалены нарочно — bdvr stop",
        "список задач пуст, хотя очередь ведёт задачи: считаю это сбоем чтения, а не концом работы. Если задачи удалены нарочно — bdvr stop",
    )
}

pub const GUARDED: &str = "агент закончил: жду проверку безопасности его коммита";

pub const CHECKS: &str = "агент закончил: проверяю и вливаю";

/// Проверка проекта, начатая вместе с проверкой безопасности.
pub const CHECKS_EARLY: &str = "проверяю работу, не дожидаясь проверки безопасности: волью после неё";

pub const CHECK_OUTDATED: &str = "агент изменил работу во время проверки: её результат отброшен";

pub const CHECK_DROPPED: &str = "проверка остановлена, ничего не влито";

pub const DOLT_RAISED: &str = "сервер базы Dolt был остановлен — поднял его";

pub fn dolt_down(line: &str) -> String {
    format!("сервер базы Dolt остановлен ({line}). Поднять: {}", dolt::RAISE)
}

pub fn dolt_not_raised(why: &anyhow::Error) -> String {
    format!("{}. Жду и пробую не чаще раза в 5 минут; вручную: {}", not_raised(why), dolt::RAISE)
}

/// То же на запуске очереди: ждать здесь некому, процесс выходит.
pub fn dolt_not_started(why: &anyhow::Error) -> String {
    format!("{}; очередь не запущена. Поднимите сервер: {}, затем bdvr resume", not_raised(why), dolt::RAISE)
}

fn not_raised(why: &anyhow::Error) -> String {
    let why = why.downcast_ref::<dolt::Down>().map_or_else(|| format!("{why:#}"), |down| down.0.clone());
    format!("сервер базы Dolt остановлен, поднять его не вышло: {why}")
}

pub const UNGUARDED: &str = "проверка безопасности коммита не закончилась за пять минут: без вас не волью";

/// Начало события о работе, которая не прошла проверку: по нему считают возвраты.
pub const AFTER_SLEEP: &str =
    "после сна компьютера десять минут ни записи, ни команды: останавливаю и продолжаю с того же места";

pub const RETURNED: &str = "возвращаю агенту: ";

const NOT_MERGED: &str = "работа готова, но не влита: ";

const SAME_AGAIN: &str = "та же ошибка второй раз подряд, ";

/// Начало строки ленты о влитой задаче: по нему сводка узнаёт, что задача сделана и когда.
pub const DONE: &str = "сделана";

/// Незакоммиченное человека мешает сдвинуть основную ветку.
pub fn base_busy(base: &str) -> String {
    format!("ветка {base} открыта у вас, и мешают незакоммиченные файлы: закоммитьте или уберите их")
}

/// Команда, что переставит ветку с `fork` на `onto`. Не открытую нигде — в отдельной копии: `git rebase`
/// с именем ветки переключил бы на неё папку проекта вместе с незакоммиченным. Копию задачи очередь
/// возьмёт сама, копия общей ветки (`shared`) ей не нужна.
fn moved(carrier: &Carrier, onto: &str, fork: &str, shared: bool) -> String {
    let (branch, at) = (&carrier.branch, rules::quote(&carrier.at));
    if carrier.open {
        return format!("git -C {at} rebase --autostash --onto {onto} {fork}");
    }
    let gone = if shared { format!(" && git worktree remove {at}") } else { String::new() };
    format!("git worktree prune && git worktree add {at} {branch} && git -C {at} rebase --onto {onto} {fork}{gone}")
}

/// Общая ветка начата не от основной: чужие коммиты из неё или из веток задач попали бы в основную
/// без ведома человека.
pub fn stray_branch(branch: &str, base: &str, stray: &Stray) -> String {
    let Stray { fork, commits, shared, tasks } = stray;
    let moves: Vec<String> = tasks.iter().map(|task| moved(task, branch, fork, false)).collect();
    let moves = moves.join("\n");
    let how = match shared {
        None => format!("Их несут ветки задач, начатые от прежней {branch}. Переставьте их на неё:\n{moves}"),
        Some(own) => {
            let own = format!("Уберите их из ветки:\n{}", moved(own, base, fork, true));
            if tasks.is_empty() {
                own
            } else {
                format!("{own}\nИх несут и ветки задач — после этого переставьте и их:\n{moves}")
            }
        }
    };
    format!(
        "ветка {branch} начата не от {base}: вместе с задачами в {base} влились бы и чужие коммиты, последние из них:\n\
         {commits}\n\
         {how}\n\
         Нужны и они — сначала влейте их в {base} сами: git merge {fork}"
    )
}

/// Название и текст задачи о слиянии с основной веткой.
pub fn conflict(base: &str, files: &str) -> (String, String) {
    let text = format!(
        "Общая ветка не сливается с `{base}`. В своей рабочей копии выполните `git merge {base}`, разрешите конфликты, сохранив смысл обеих сторон, и закоммитьте. Запустите тесты этих файлов.\n\n\
         ## Acceptance criteria\n\n\
         - [ ] `git merge-base --is-ancestor {base} HEAD` в рабочей копии задачи заканчивается с кодом 0\n\
         - [ ] Тесты файлов из списка ниже проходят\n\nФайлы:\n{files}"
    );
    (format!("Слить {base} в общую ветку"), text)
}

/// Начало события о вопросе: по нему экран узнаёт и не повторяет вопрос.
pub const ASKS: &str = "спрашивает";

/// Ответ на вопрос сессии, когда её работу сдал человек: так он виден и в bd.
pub const HANDED: &str = "работа принята как есть: очередь проверит и вольёт её без этой сессии";

/// Что будет с задачами, которые не вышло оценить.
pub const UNRATED: &str = "Задачи без метки сложности пойдут как обычные";

/// Задача, которую очередь уже взяла: в beads она остаётся открытой.
pub const LED: &str = "уже у очереди, что с ней — bdvr status";

pub fn stands(why: &Pause) -> String {
    match why {
        Pause::User => "вы поставили её на паузу".into(),
        Pause::Stopped => "агента остановили".into(),
        Pause::NothingReady => "остальные задачи ждут вас или другие задачи".into(),
        Pause::Stuck { issues } => format!("подряд застряли {}: похоже, причина общая", issues.join(", ")),
        Pause::LaunchLost { issue } => format!("bdvr закрылся посреди запуска {issue}"),
        Pause::Unmerged { issue } => format!("{issue} закрыта, но её код не влит: он остался в её ветке"),
        Pause::Whole { error } => format!("задачи сделаны, но не всё: {error}"),
        Pause::TargetGone => "эпика или группы больше нет".into(),
        Pause::Ask { issue } => format!("следующая — {issue}"),
        Pause::Closed => "все задачи закрыты".into(),
        Pause::Budget { spent, limit, .. } => {
            format!("предел расходов: ${:.2} из ${:.2} — новых задач не беру", dollars(*spent), dollars(*limit))
        }
    }
}

/// Что уйдёт с первым сообщением сессии; `brief` — размер справки о задаче.
pub fn attached(brief: Option<usize>, files: &places::Attached) -> Vec<String> {
    let size = |bytes: u64| format!("{:.1} КиБ", bytes as f64 / 1024.0).replace('.', ",");
    let mut said = Vec::new();
    if let Some(n) = brief {
        said.push(format!("с первым сообщением уйдёт описание задачи с комментариями и эпиком ({})", size(n as u64)));
    }
    if !files.files.is_empty() {
        let list: Vec<String> = files.files.iter().map(|(f, n)| format!("{f} ({})", size(*n))).collect();
        said.push(format!("с первым сообщением уйдут файлы: {}", list.join(", ")));
    }
    if !files.parts.is_empty() {
        let cut = |p: &places::Part| format!("{}, строки {} ({})", p.path, p.ranges(), size(p.text.len() as u64));
        let list: Vec<String> = files.parts.iter().map(cut).collect();
        said.push(format!("с первым сообщением уйдут куски файлов: {}", list.join("; ")));
    }
    said
}

pub const INTERRUPTED: &str = "очередь прервана; продолжить: bdvr resume";

/// Папку проекта удалили или перенесли, пока шла очередь.
pub fn vanished(project: &Path) -> String {
    format!("папки проекта {} больше нет, очередь закончена; вернёте папку — продолжит bdvr resume", project.display())
}

/// Лента: описание задачи не собралось заранее.
pub fn no_brief(why: &str) -> String {
    format!("описание задачи с комментариями заранее не собрать: {why}. Сессия прочтёт их сама")
}

/// Причина одной строкой для уведомления: длинное экран всё равно обрежет.
pub fn line(why: &str) -> String {
    const LONGEST: usize = 200;
    let all = why.split_whitespace().collect::<Vec<_>>().join(" ");
    if all.chars().count() <= LONGEST {
        return all;
    }
    all.chars().take(LONGEST).chain(['…']).collect()
}

/// Уведомление: проект, задача и причина.
pub fn call(project: &str, issue: Option<&str>, why: &str) -> String {
    let about = issue.map(|i| format!(", {i}")).unwrap_or_default();
    format!("{project}{about}: {why}")
}

pub fn not_told(error: &str) -> String {
    format!("queue.call_command: {error}")
}

pub fn call_failed(program: &str, code: Option<i32>) -> String {
    let how = code.map_or_else(|| "убита сигналом".to_owned(), |code| format!("вышла с кодом {code}"));
    format!("{program} {how}")
}

pub fn not_called(error: &str) -> String {
    format!("уведомление не показать: {error}. Очередь идёт дальше, всё важное — в bdvr status")
}

/// Почему очередь стоит и какой командой продолжить.
pub fn pause(why: &Pause) -> String {
    if let Pause::Budget { day, .. } = why {
        let flag = if *day { "--day-budget" } else { "--budget" };
        return format!("{}; продолжить: bdvr resume {flag} …", stands(why));
    }
    let how = match why {
        Pause::User => "Дальше: bdvr resume",
        Pause::Stopped => "Продолжить его: bdvr resume",
        Pause::NothingReady => {
            "Вернуть отложенные: bdvr resume. Остановленные за цену и ждущие согласия она не тронет: им — bdvr retry <id>"
        }
        Pause::Stuck { .. } => "Исправьте её, затем bdvr resume",
        Pause::LaunchLost { .. } => "Проверьте claude agents, затем bdvr resume",
        Pause::Unmerged { .. } => said(
            "Чтобы влить, сначала откройте задачу снова: bd reopen. Затем bdvr resume",
            "Чтобы влить, сначала откройте задачу снова: bdvr task reopen. Затем bdvr resume",
        ),
        Pause::Whole { error } if error.contains("bdvr resume") => return stands(why),
        Pause::Whole { .. } => "Повторить: bdvr resume",
        Pause::TargetGone => "Забыть очередь: bdvr stop",
        Pause::Ask { .. } => "Начать: bdvr resume",
        Pause::Closed => "Проверить целое и закончить: bdvr resume",
        Pause::Budget { .. } => unreachable!("сказано выше"),
    };
    format!("{}. {how}", stands(why))
}

/// Действующие пределы расходов: в долларах, а у задачи ещё и в миллионах токенов.
pub fn limits(cap: u32, cap_tokens: u32, cap_bug: u32, run: Option<u32>, day: Option<u32>) -> String {
    let said = |limit: Option<u32>| limit.map_or("нет".to_owned(), |l| format!("${l}"));
    let bug = cap_tokens.min(cap_bug);
    format!(
        "пределы: задача ${cap} или {cap_tokens} млн токенов на все её сессии (баг — {bug} млн), запуск {}, сутки {}",
        said(run),
        said(day)
    )
}

/// Имена переменных, с которыми запустится сессия; значения не печатаются.
pub fn passed(names: &[String]) -> String {
    format!(
        "bdvr передаёт сессии: {}\n    фоновая служба Claude Code может добавить свои переменные: перекрыты только те, что видит bdvr",
        names.join(", ")
    )
}

/// Чего сессия и проверки не получат из окружения человека. `file` — где список проекта.
pub fn withheld(names: &[String], file: &str) -> String {
    if names.is_empty() {
        return "сессия и проверки получат всё ваше окружение: лишних переменных в нём нет".into();
    }
    format!(
        "сессия и проверки не получат переменных: {}\n    нужные проекту впишите в {file}, по имени в строке, и закоммитьте",
        names.join(", ")
    )
}

/// Почему новые задачи ждут: в папке проекта мало места.
pub fn cramped(free: u64, need: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let gb = |bytes: u64| format!("{:.1}", bytes as f64 / 1e9);
    format!(
        "на диске свободно {} ГБ, а для рабочей копии задачи нужно {}: новые задачи ждут (порог — --min-free; место Docker не проверяется)",
        gb(free),
        gb(need)
    )
}

/// Новые задачи ждут: компьютер не справляется с тем, что уже идёт.
pub fn strained(strain: Strain) -> String {
    format!("новые задачи ждут: {}", strained_why(strain))
}

const fn strained_why(strain: Strain) -> &'static str {
    match strain {
        Strain::Load => "компьютер перегружен. Быстрее будет, если закрыть лишние программы",
        Strain::Memory => "на компьютере кончилась память. Закройте лишние программы",
    }
}

/// Текст задачи об упавшем полном прогоне. Самого вывода в нём нет: там бывают ключи, а трекер
/// уходит дальше этого компьютера. `file` — какой скрипт запускали.
pub fn whole(file: &str, code: i32, log: &str) -> String {
    format!(
        "Все задачи влиты, но `{file}` на общей ветке закончился с кодом {code}. Виноваты могут быть эти задачи вместе, прежний код или сам запуск.\n\n\
         Вывод прогона на этом компьютере, начать с последних строк: {log}\n\n\
         Сначала найти, что упало: тест или сам процесс (код 137 — его убили, часто из-за нехватки памяти, \
         139 — он упал сам). Затем запустить те же упавшие тесты на ветке, от которой начата общая. Падают там так же — значит, эти задачи их не ломали: \
         здесь их не чинить, а записать комментарий `QUESTION:` со списком этих тестов и советом завести на них отдельную задачу, и закончить. \
         Иначе исправить причину. Запускать только упавшие проверки: весь прогон очередь повторит сама. \
         Если устарело само ожидание теста, исправить тест и записать `DECISION:` почему.\n\n\
         ## Acceptance criteria\n\n\
         - [ ] Каждая упавшая в этом прогоне проверка проходит, а если она падает и на ветке, от которой начата общая, — названа в комментарии `QUESTION:`"
    )
}

/// Одно нестабильное падение в ленте.
pub fn unstable(issue: &str, tail: &str) -> String {
    let first: String = flaky::failures(tail).into_iter().next().unwrap_or_default().chars().take(100).collect();
    if first.is_empty() { issue.to_owned() } else { format!("{issue} — {first}") }
}

/// Задача о проверке, которая мигает: название и текст.
pub fn unstable_task(repeat: &flaky::Repeat) -> (String, String) {
    let line = repeat.seen.last().map_or("", |(_, _, line)| line);
    let title: String = line.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
    let seen: Vec<_> = repeat
        .seen
        .iter()
        .map(|(at, issue, line)| format!("    {} {issue}: {line}", at.strftime("%d.%m.%Y")))
        .collect();
    let text = format!(
        "Проверка падает и проходит на том же коде. Так было уже раз: {}. Из-за неё очередь каждый раз запускает проверки дважды.\n\n\
         Строки падения:\n\n{}\n\n\
         Задачу завела очередь. Браться ли за неё, решает человек: пока она отложена.\n\n\
         ## Acceptance criteria\n\n\
         - [ ] Названа причина, по которой проверка то падает, то проходит: порядок тестов, время, сеть или общие данные\n\
         - [ ] Причина устранена, а проверка не удалена, не пропущена и не повторяется внутри самой себя\n\
         - [ ] Она проходит 20 раз подряд",
        repeat.seen.len(),
        seen.join("\n"),
    );
    (format!("Нестабильная проверка: {title}"), text)
}

/// Пометка задачи, в которой не сказано, что значит «готово».
pub const NO_CRITERIA: &str = "нет критериев приёмки";

pub fn reverted(base: &str, commit: &str) -> String {
    format!("убрана из {base} коммитом {commit}")
}

/// Комментарий задачи после отката. Без предупреждения вторая попытка слила бы старую ветку, а git
/// счёл бы её уже влитой.
pub fn revert_comment(base: &str, commit: &str) -> String {
    format!(
        "Работа задачи убрана из `{base}` коммитом {commit}. Делать заново — в новой ветке от `{base}`: прежнюю ветку git считает уже влитой, и её изменения не вернутся. Вернуть всё как было: `git revert {commit}`."
    )
}

pub fn revert_conflict(base: &str, files: &str) -> String {
    format!("не откатить: более поздняя работа меняла те же строки. В {base} ничего не изменилось. Файлы:\n{files}")
}

/// Проверка не уложилась в срок: сколько ждали и каким ключом это меняют.
pub fn late(minutes: u32, key: &str) -> String {
    format!("не уложилась в срок {minutes} мин (настройка {key})")
}

pub fn revert_failed(base: &str, code: Option<i32>, tail: &str, minutes: u32) -> String {
    let how = code.map_or_else(|| late(minutes, "checks.task_minutes"), |c| format!("не прошла, код {c}"));
    format!("не откатить: без этой задачи проверка проекта {how}. В {base} ничего не изменилось.\n{tail}")
}

/// Что сделать самому, если `bd` не ответил после отката.
pub fn by_hand(id: &str) -> String {
    if said("beads", "own") == "own" {
        return format!("bdvr task edit {id} --add-label ready-for-human, затем bdvr task reopen {id}");
    }
    format!("bd label add {id} ready-for-human, затем bd reopen {id}")
}

/// Состояния задачи «По шагам» до кода.
pub const PLANNING: &str = "составляет план";
pub const SHOWS_PLAN: &str = "показывает план";

/// Что скажет очередь, получив замечание к плану.
pub const REPLAN: &str = "замечание принято: составлю план заново";

/// Лента: ответ человека дошёл до задачи.
pub const ANSWERED: &str = "ответ принят";

/// Начало записи ленты о вставшей очереди.
pub const QUEUE_STANDS: &str = "очередь стоит: ";

/// О чём эта запись ленты — для счёта прошлых зовов. Очередь встала, и не по слову человека.
pub fn queue_called(event: &str) -> bool {
    let own = |why: &str| [Pause::User, Pause::Stopped].iter().any(|p| why.starts_with(&stands(p)));
    // Предел расходов пишется без общего начала.
    event.strip_prefix(QUEUE_STANDS).is_some_and(|why| !own(why)) || event.starts_with("предел расходов: ")
}

/// Агента остановил человек.
pub fn agent_stopped(event: &str) -> bool {
    event.strip_prefix(QUEUE_STANDS).is_some_and(|why| why.starts_with(&stands(&Pause::Stopped)))
}

/// Задача показала план.
pub fn plan_shown(event: &str) -> bool {
    event.starts_with(SHOWS_PLAN)
}

/// Перед каким шагом сданная работа встала по режиму или виду задачи.
pub fn held_shown(event: &str) -> Option<Before> {
    let why = event.strip_prefix(NOT_MERGED)?;
    Before::ALL.into_iter().find(|before| why.starts_with(&flaw(&Flaw::Held { mark: String::new(), before: *before })))
}

/// Задача спросила о другом: следующий ответ — на это.
pub fn asked(event: &str) -> bool {
    event.starts_with(ASKS) || plan_shown(event) || event.starts_with(NOT_MERGED) && held_shown(event).is_none()
}

/// Режим задачи по его метке; `None` — без остановок.
pub fn mode(label: Option<&str>) -> &'static str {
    match label {
        Some(rate::STEPS) => "по шагам: сначала план, код — после вашего согласия, потом остановка перед слиянием",
        Some(rate::STOP) => "с остановкой перед слиянием",
        _ => "без остановок",
    }
}

pub const PLAN_LIMIT: &str = "план меняли уже три раза: согласитесь с ним или поправьте саму задачу";

/// Почему замечание к плану не передать.
pub fn no_more_plans(id: &str) -> String {
    format!(
        "{id}: план меняли уже {} раза, это предел. Согласиться с ним: bdvr retry {id}, изменить саму задачу: bdvr task edit {id}, убрать её из очереди: bdvr drop {id}",
        plan::REMARKS
    )
}

/// Сданное человеком не прошло; агенту о нём не говорят.
pub const YOURS_NOT_MERGED: &str = "ваша работа не влита: ";

/// Человек сдал свою работу.
pub const CHECKS_YOURS: &str = "проверяю вашу работу и вливаю";

/// Как сдать свою работу и как отдать её агенту.
pub fn hand_over(id: &str) -> String {
    format!("сдать на проверку: bdvr mine {id} --check, дальше пусть пишет агент: bdvr mine {id} --agent")
}

/// Копия готова, и код пишет человек.
pub fn yours(folder: &str) -> String {
    format!("пишите код здесь: {folder}. Сохранённое проверяется само, коммитить не обязательно")
}

/// Почему задачу нельзя взять себе.
pub fn not_taken(why: &NotTaken) -> String {
    match why {
        NotTaken::Alone => "взять себе нельзя: очередь идёт без общей ветки, и своей копии у задачи нет".into(),
        NotTaken::Checked => "взять себе поздно: её работу уже проверяют и вливают".into(),
        NotTaken::Yours => "она уже у вас".into(),
        NotTaken::Unknown => "такой задачи нет".into(),
        NotTaken::Held(hold) => format!("взять себе нельзя: {}", super::hold(hold)),
    }
}

/// Отложенная работа человека: агенту о ней сказать нечего.
pub fn parked_yours(p: &Parked) -> String {
    match &p.why {
        Why::Check { flaw, .. } => {
            let id = &p.issue;
            format!("{YOURS_NOT_MERGED}{}\n  согласиться и влить: bdvr retry {id}, {}", self::flaw(flaw), hand_over(id))
        }
        _ => parked(p),
    }
}

/// Задачу взял человек; о готовой копии скажут отдельно.
pub const TAKEN: &str = "теперь ваша: готовлю рабочую копию";

pub const HANDED_YOURS: &str = "сдана на проверку";

pub const NOT_READY: &str = "сдавать пока нечего: копия ещё готовится или работу уже проверяют";

/// Над задачей работает сессия, которую начала не очередь.
pub fn session_in_the_way(session: &str) -> String {
    format!("взять себе нельзя: над ней работает сессия {session} не из очереди. Остановить: claude stop {session}")
}

/// Сессию не остановить, и задача осталась за ней.
pub fn not_stopped(session: &str, error: &str) -> String {
    format!("сессию {session} остановить не вышло, задача осталась за агентом: {error}")
}

pub const NOT_YOURS: &str = "отдавать нечего: код пишете не вы или работу сейчас проверяют";

pub const GIVEN: &str = "дальше пишет агент: начнёт с вашего места, как освободится место";

/// Чем кончилась проверка сохранённого; `None` — сказать нечего.
pub fn trial(passed: Option<bool>, tail: &str) -> Option<String> {
    match passed {
        Some(true) => Some("сохранённое проходит проверку проекта".into()),
        Some(false) => Some(format!("сохранённое не проходит проверку проекта\n{tail}")),
        None => (!tail.is_empty()).then(|| format!("сохранённое не проверено: {tail}")),
    }
}

/// Почему задача отложена.
pub fn trouble(why: &Why) -> String {
    match why {
        Why::Limit { until } => format!("лимит подписки потрачен, продолжу в {}", clock(*until)),
        Why::Server { until } => format!("сбой сети или сервера, продолжу в {}", clock(*until)),
        Why::Ready => "ждёт свободного места".into(),
        Why::Question { text } => format!("{ASKS}: {text}"),
        Why::Dialog => "просит разрешения".into(),
        Why::Silent => "давно ничего не пишет".into(),
        Why::Ended => "раз за разом заканчивает, а задача открыта".into(),
        Why::Launches => "запускали несколько раз, а она всё открыта".into(),
        Why::NotLaunched { error } => format!("не запустилась: {error}"),
        Why::Broken => "сбои сети или сервера не проходят".into(),
        Why::NoAccess => "Claude Code не пускают: проверьте вход и оплату".into(),
        Why::Cost { tokens, by_tokens: true, .. } => {
            format!("потрачено {} токенов, больше потолка", self::tokens(*tokens))
        }
        Why::Cost { micros, .. } => format!("стоит уже ${:.2}, больше потолка", dollars(*micros)),
        Why::NoCriteria => NO_CRITERIA.into(),
        Why::HasSession => "у неё уже есть сессия не из очереди".into(),
        Why::Check { flaw, repeated } => {
            let again = if *repeated { SAME_AGAIN } else { "" };
            format!("{NOT_MERGED}{again}{}", self::flaw(flaw))
        }
        Why::Recheck => "проверю её работу ещё раз".into(),
        Why::Planning => PLANNING.into(),
        Why::Plan { steps, .. } => format!("{SHOWS_PLAN}\n{}", plan::numbered(steps)),
        Why::NoPlan { error } => format!("план не составлен: {error}"),
        Why::Taking => "готовлю вам рабочую копию".into(),
        Why::Mine { flaw: None } => "код пишете вы".into(),
        Why::Mine { flaw: Some(flaw) } => format!("{YOURS_NOT_MERGED}{}", self::flaw(flaw)),
    }
}

/// Причина возврата по записи ленты: начала строк [`flaw`]. Проверку, которую убили, очередь не
/// возвращает, а откладывает, поэтому узнаётся и такая запись [`parked`].
pub fn returned_for(event: &str) -> Option<Reason> {
    let Some(why) = event.strip_prefix(RETURNED) else {
        let (_, held) = event.split_once(NOT_MERGED)?;
        let held = held.strip_prefix(SAME_AGAIN).unwrap_or(held);
        return held.starts_with("проверка проекта ").then_some(Reason::Busy);
    };
    let starts = [
        ("не прошла проверка проекта", Reason::Check),
        // Остальное с этого начала — не уложилась в срок или оборвалась.
        ("проверка проекта ", Reason::Busy),
        ("не прошла приёмка", Reason::Accept),
        ("конфликт с общей веткой", Reason::Conflict),
        ("не всё закоммичено", Reason::Uncommitted),
        ("новый код общей ветки", Reason::NewCode),
        ("работа изменилась", Reason::Moved),
        ("пока шла проверка", Reason::Moved),
        // Так возвращало прежнее ревью каждой задачи.
        ("взгляд со стороны нашёл дефекты", Reason::Review),
    ];
    Some(starts.iter().find(|(start, _)| why.starts_with(start)).map_or(Reason::Other, |(_, r)| *r))
}

/// Что очередь сделает с задачей, которую вернул человек.
pub fn retried(why: &Why) -> &'static str {
    match why {
        Why::Check { flaw: Flaw::Held { before, .. }, .. } => match before {
            Before::Check => "разрешение принято: проверю",
            Before::Accept => "разрешение принято: начну приёмку",
            Before::Merge => "разрешение принято: волью",
        },
        Why::Check {
            flaw:
                Flaw::TestsCut { .. }
                | Flaw::ChecksChanged { .. }
                | Flaw::GitChanged { .. }
                | Flaw::PersonChanged { .. }
                | Flaw::Unreviewed,
            ..
        } => "согласие принято: проверю остальное и волью",
        Why::Check { .. } => "проверю работу ещё раз",
        Why::Plan { .. } => "согласие с планом принято: код начнут, как будет место",
        Why::NoPlan { .. } => "составлю план ещё раз",
        _ => "вернётся, как будет место",
    }
}

/// Заголовки отчёта агента: правило сессии пишут по-английски, а читает отчёт человек.
pub fn heading(title: &str) -> String {
    match title.to_ascii_lowercase().as_str() {
        "changed" => "Изменено".into(),
        "why" => "Почему так".into(),
        "commits" => "Коммиты".into(),
        "files" => "Файлы".into(),
        "checks" => "Проверки очереди".into(),
        "verified" => "Проверял агент".into(),
        "not verified" => "Не проверено".into(),
        "needs a decision" => "Нужно решение".into(),
        _ => title.to_owned(),
    }
}

/// Цена ответа на вопрос: сессия ждала дольше, чем живёт кеш, и перечитает всё заново.
pub fn wake_price(micros: u64, check: char) -> String {
    format!(
        "ответ разбудит сессию: около ${:.2} за остывший кеш; если работа уже в коммите, {check} проверит её без сессии",
        dollars(micros)
    )
}

/// Процесса очереди нет.
pub const NOBODY: &str = "очередь никто не ведёт";

/// Пометка к причине остановки: вся строка [`OUTDATED`] рядом с ней не помещается.
pub const OUTDATED_MARK: &str = "bdvr прежней версии";

/// Почему готовое снова ждёт «Влить» после паузы.
pub const HELD_ON_PAUSE: &str = "полный прогон нужен заново, а на паузе очередь его не начинает";

pub fn landing_unwritten(error: &str) -> String {
    format!("не записать, ждёт ли готовое слова человека: {error}")
}

/// Ответ на паузу очереди, что и так ждёт слова человека.
pub const STANDS_ALREADY: &str = "очередь и так стоит: дальше решаете вы";

pub const OUTDATED: &str = "очередь идёт на прежней версии bdvr. Перейти: bdvr pause, дождаться начатых, bdvr resume";

pub const LEFT_FOR_NEW: &str = "программу заменили, очередь вышла: bdvr resume запустит новую версию";

/// Последнее слово очереди, которая сделала всё: по нему `bdvr wait` отличает конец от `bdvr stop`.
pub const ALL_DONE: &str = "всё сделано";

/// «Сама» берёт следующий эпик или группу.
pub fn chain_next(target: &Target) -> String {
    let what = match target {
        Target::Epic(_) => "эпик",
        _ => "группу",
    };
    format!("очередь сама берёт следующее: {what} {}", target.name())
}

/// Отложенный запуск: пока срок не настал, очередь только ждёт.
pub fn begins(at: Timestamp) -> String {
    format!("начну в {}: до этого задач не беру", clock(at))
}

/// Сколько строк выводит `bdvr wait`: его читает сессия, и это остаётся в её контексте.
pub const WAIT_LINES: usize = 20;

/// Команда, которая сдвинет отложенную задачу; `None` — вернётся сама.
pub fn back(p: &Parked) -> Option<String> {
    let id = &p.issue;
    match (&p.why, &p.session) {
        (why, _) if why.returns() => None,
        (Why::Question { .. }, _) => Some(format!("bdvr answer {id} \"…\"")),
        (Why::Mine { .. }, _) => Some(format!("bdvr mine {id} --check")),
        (Why::Dialog | Why::Silent, Some(session)) => Some(format!("claude attach {session}")),
        _ => Some(format!("bdvr retry {id}")),
    }
}

/// Что с очередью проекта; порядок — в каком их перечислять.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    Waits,
    Stands,
    Runs,
    Unreadable,
}

/// Строка `bdvr status --all` об одном проекте.
#[derive(Debug, Serialize)]
pub struct Project {
    pub name: String,
    /// `None` — доска не знает, где проект.
    pub path: Option<PathBuf>,
    pub state: Standing,
    /// Почему стоит.
    pub why: Option<String>,
    pub working: usize,
    pub done: usize,
    /// Задачи, что ждут человека.
    pub waiting: Vec<String>,
    pub command: Option<String>,
    /// Почему доска не читается.
    pub error: Option<String>,
}

impl Project {
    pub fn unreadable(name: String, error: String) -> Self {
        let (path, why, command, error) = (None, None, None, Some(error));
        Self { name, path, state: Standing::Unreadable, why, working: 0, done: 0, waiting: Vec::new(), command, error }
    }
}

pub fn project(p: &Project) -> String {
    let name = &p.name;
    let state = match p.state {
        Standing::Waits => format!("ждёт вас (задач: {})", p.waiting.len()),
        Standing::Stands => format!("стоит: {}", p.why.as_deref().unwrap_or(NOBODY)),
        Standing::Runs => "идёт".into(),
        Standing::Unreadable => {
            return line(&format!("{name} — доска не читается: {}", p.error.as_deref().unwrap_or_default()));
        }
    };
    // Режется только причина: числа нужны по каждому проекту.
    let mut out = line(&format!("{name} — {state}"));
    out.push_str(&format!(" · в работе {}, сделано {}", p.working, p.done));
    if let Some(command) = &p.command {
        out.push_str(&format!("\n  дальше: {command}"));
    }
    out
}

/// Та же команда для проекта в другой папке.
pub fn at_project(command: &str, path: &Path) -> String {
    let at = format!("'{}'", path.display().to_string().replace('\'', r"'\''"));
    match command.strip_prefix("bdvr ") {
        Some(rest) => format!("bdvr -C {at} {rest}"),
        // Команду из двух (`bd reopen … && bdvr resume`) флагом не перенаправить.
        None => format!("cd {at} && {command}"),
    }
}

pub fn run_from_copy(command: &str) -> String {
    format!("из рабочей копии очередь не ведут: доска и база задач — в основной папке. Запустите: {command} …")
}

/// Команда, которая сдвинет стоящую очередь.
pub fn go_on(why: &Pause) -> String {
    match why {
        Pause::Budget { day: true, .. } => "bdvr resume --day-budget …".into(),
        Pause::Budget { .. } => "bdvr resume --budget …".into(),
        Pause::TargetGone => "bdvr stop".into(),
        Pause::Unmerged { issue } => format!("{} {issue} && bdvr resume", said("bd reopen", "bdvr task reopen")),
        _ => "bdvr resume".into(),
    }
}

/// Почему `bdvr wait` закончил ждать и чем двинуть дальше; не длиннее `WAIT_LINES` строк.
/// `pause` — почему очередь стоит, `None` — она идёт; `last` — последнее, что она сказала.
pub fn waited(tasks: &[&Parked], stands: bool, pause: Option<&Pause>, last: Option<&str>) -> String {
    // По две строки на задачу, две на саму очередь и одна о тех, кто не поместился.
    const TASKS: usize = (WAIT_LINES - 3) / 2;
    let mut out = Vec::new();
    for p in tasks.iter().take(TASKS) {
        out.push(line(&format!("{}: {}", p.issue, trouble(&p.why))));
        out.extend(back(p).map(|c| format!("  дальше: {c}")));
    }
    if tasks.len() > TASKS {
        out.push(format!("и ещё задач: {} — bdvr status", tasks.len() - TASKS));
    }
    if stands {
        let why = match (pause, last) {
            (Some(why), _) => format!("очередь стоит: {}", self::stands(why)),
            (None, Some(last)) => format!("{NOBODY}; последнее: {last}"),
            (None, None) => NOBODY.to_owned(),
        };
        out.push(line(&why));
        out.push(format!("  дальше: {}", pause.map_or_else(|| "bdvr resume".into(), go_on)));
    }
    out.join("\n")
}

/// Одна строка для `bdvr wait`, у которого вышел срок.
pub fn still_going(working: &[&str], done: usize, last: Option<&str>) -> String {
    let now = if working.is_empty() {
        last.unwrap_or("задач в работе нет").to_owned()
    } else {
        format!("в работе {}", working.join(", "))
    };
    line(&format!("срок вышел, очередь идёт: {now}; сделано задач: {done}"))
}

/// Что очередь решила сама и почему.
pub fn decision(case: &Case) -> (String, String) {
    match case {
        Case::Repeated { line, .. } => ("повторила упавшую проверку, и она прошла".into(), line.clone()),
        Case::AfterLimit { until } => {
            ("продолжила после сброса лимита".into(), format!("лимит подписки ждали до {}", clock(*until)))
        }
        Case::Merged { into, .. } => {
            (format!("влила в {into}"), "проверки прошли, остановки перед слиянием нет".into())
        }
        Case::Landed { base, .. } => {
            (format!("влила в {base}"), "все задачи готовы, проверки прошли, и ваше слово здесь не нужно".into())
        }
        Case::Stronger { level, why, .. } => (format!("взяла модель сильнее: {}", level.model()), why.clone()),
        Case::Answered { question, advised, waited, .. } => {
            let what = advised.as_ref().map_or_else(
                || "отдала вопрос агенту: он решил сам".into(),
                |a| format!("отдала вопрос агенту, он советовал: {}", line(a)),
            );
            (what, format!("{}. Вопрос: {question}", unanswered(SignedDuration::from_secs(*waited))))
        }
        Case::Accepted { lines, .. } => ("приняла изменения в тестах и скиллах".into(), lines.join("; ")),
        Case::Risky { places, .. } => ("не стала ждать, пока вы прочтёте рискованные места".into(), places.join("; ")),
        Case::ByClock { begin } => ("началась по часам".into(), format!("вы назначили начало на {}", clock(*begin))),
    }
}

const fn way_back(what: What) -> &'static str {
    match what {
        What::Revert => "вернуть",
        What::Answer => "ответить иначе",
        What::Flaky => "завести задачу о проверке",
    }
}

/// Решение очереди не записалось на доску.
pub fn not_kept(error: &str) -> String {
    format!("решение очереди не записано для сводки: {error}")
}

/// Утренняя сводка для терминала.
pub fn digest(d: &Digest) -> String {
    let named = |id: &str, title: &str| if title.is_empty() { id.to_owned() } else { format!("{id} «{title}»") };
    let mut out = vec![format!("с {} по {}", clock(d.since), clock(d.until))];
    if d.queue == State::None {
        out[0] += ", очереди сейчас нет";
    }
    if d.quiet() {
        out.push("ничего не было, и вас ничего не ждёт".into());
        return out.join("\n");
    }
    if !d.landed.is_empty() {
        out.push("\nДошло до основной ветки:".into());
        out.extend(d.landed.iter().map(|w| format!("  {}  {} → {}", clock(w.at), named(&w.name, &w.title), w.base)));
    }
    out.push(if d.merged.is_empty() {
        "\nНи одна задача не сделана".into()
    } else {
        "\nСделано:".into()
    });
    for m in &d.merged {
        let time = i64::try_from(m.seconds).map(SignedDuration::from_secs).unwrap_or_default();
        let back = if m.reverted { ", потом откачена" } else { "" };
        out.push(format!("  {}  {}, {}{back}", clock(m.at), named(&m.issue, &m.title), lasted(time)));
    }
    if !d.accepted.is_empty() {
        out.push("\nПринято без вас:".into());
        out.extend(d.accepted.iter().map(|a| format!("  {} — {}", named(&a.issue, &a.title), a.line)));
    }
    if !d.decided.is_empty() {
        out.push("\nРешила сама:".into());
        for one in &d.decided {
            let who = one.issue.as_deref().map_or("вся очередь".into(), |id| named(id, &one.title));
            let why = if one.why.is_empty() { String::new() } else { format!(": {}", one.why) };
            out.push(format!("  {}  {who} — {}{why}", clock(one.at), one.what));
            if let Some(first) = one.back.first() {
                // Одной строкой: отказ одного отката остановит и остальные.
                let commands: Vec<&str> = one.back.iter().map(|b| b.command.as_str()).collect();
                out.push(format!("    {}: {}", way_back(first.what), commands.join(" && ")));
            }
        }
    }
    if !d.stuck.is_empty() {
        out.push("\nСтоит:".into());
        for s in &d.stuck {
            let who = s.issue.as_deref().map_or("вся очередь".into(), |id| named(id, &s.title));
            let how = s.command.as_deref().map_or("вернётся сама".into(), |c| format!("дальше: {c}"));
            out.push(format!("  {who} — {}\n    {how}", s.why));
        }
    }
    if !d.held.is_empty() {
        out.push("\nНе отправлено на сервер: похоже на ключ или пароль".into());
        for h in &d.held {
            out.push(format!("  ветка {}:", h.branch));
            out.extend(h.places.iter().map(|place| format!("    {place}")));
            out.push(format!("    не настоящий — отправьте сами: {}; настоящий сначала замените новым", h.command));
        }
    }
    if !d.read.is_empty() {
        out.push("\nПрочтите сами:".into());
        for r in &d.read {
            out.push(format!("  {} — {}", named(&r.issue, &r.title), r.why));
            if !r.files.is_empty() {
                out.push(format!("    {}", r.files.join(", ")));
            }
            out.push(format!("    {}", r.command));
        }
    }
    let s = &d.spent;
    let plans = if s.plans > 0 { format!(", планы {}", tokens(s.plans)) } else { String::new() };
    out.push(format!(
        "\nПотрачено {} токенов, из них ревью {}, оценка задач {}{plans}; по прайсу API {}",
        tokens(s.tokens),
        tokens(s.review),
        tokens(s.rating),
        money(s.micros)
    ));
    out.extend(s.tasks.iter().map(|t| format!("  {}: {}", named(&t.issue, &t.title), tokens(t.tokens))));
    out.join("\n")
}

/// Почему задача отложена и какой командой ей помочь.
pub fn parked(p: &Parked) -> String {
    let id = &p.issue;
    let session = p.session.as_deref().unwrap_or("—");
    let what = trouble(&p.why);
    match &p.why {
        Why::Limit { .. } | Why::Server { .. } | Why::Ready | Why::Recheck | Why::Planning | Why::Taking => what,
        Why::Mine { .. } => format!("{what}\n  {}", hand_over(id)),
        Why::Plan { left, .. } => {
            let change = match left {
                0 => "менять план больше нельзя".to_owned(),
                n => format!("поменять план (осталось раз: {n}): bdvr answer {id} \"…\""),
            };
            format!("{what}\n  кода ещё нет. Писать код: bdvr retry {id}, {change}")
        }
        Why::Question { .. } => format!(
            "{what}\n  ответить: bdvr answer {id} \"…\", принять работу как есть, не будя сессию: bdvr retry {id} --checks"
        ),
        Why::Dialog => format!("{what}. Ответить: claude attach {session}"),
        Why::Silent => format!("{what}. Посмотреть: claude attach {session}, вернуть: bdvr retry {id}"),
        Why::Ended => format!("{what}. Что сказал агент: bdvr log {id}, вернуть: bdvr retry {id}"),
        Why::Cost { .. } => {
            format!("{what}. Что сказал агент: bdvr log {id}, разрешить ещё столько же: bdvr retry {id}")
        }
        Why::Check { flaw, .. } => {
            let again = match flaw {
                Flaw::TestsCut { .. }
                | Flaw::ChecksChanged { .. }
                | Flaw::GitChanged { .. }
                | Flaw::PersonChanged { .. }
                | Flaw::Unreviewed => "согласиться",
                Flaw::Held { before: Before::Check, .. } => "проверить",
                Flaw::Held { before: Before::Accept, .. } => "начать приёмку",
                Flaw::Held { before: Before::Merge, .. } => "влить",
                _ => "проверить ещё раз",
            };
            format!("{what}\n  {again}: bdvr retry {id}, сказать агенту, что делать: bdvr answer {id} \"…\"")
        }
        Why::NoCriteria => format!("{what}: допишите их или верните как есть — bdvr retry {id}"),
        Why::HasSession => format!("{what}. Начать новую: bdvr retry {id}"),
        Why::Launches | Why::NotLaunched { .. } | Why::NoPlan { .. } | Why::Broken | Why::NoAccess => {
            format!("{what}. Вернуть: bdvr retry {id}")
        }
    }
}

/// Чужой текст в одну строку: перевод строки в нём стал бы новым разделом описания.
pub fn one_line(text: &str) -> String {
    text.split(|c: char| c.is_control()).map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Почему новые задачи ждут лимита подписки.
pub fn limit_holds(name: &str, how: &str, until: Timestamp) -> String {
    format!("лимит «{name}» {how}: новые задачи — с {}", clock(until))
}

pub const SPENT_HOW: &str = "потрачен";

pub const PACE_HOW: &str = "тратится быстрее времени";

/// Почему задача ждёт чужую сессию.
pub fn session_works(session: &str) -> String {
    format!("над ней уже работает сессия {session}: подожду")
}

/// Не часы очереди (`queue.hours`): начатое она доводит.
pub fn off_hours(until: Timestamp) -> String {
    format!("сейчас не часы очереди: новых задач не беру, продолжу в {}", clock(until))
}

/// Утренние итоги одним уведомлением; `stuck` — сколько задач застряло за ночь.
pub fn morning(all: &Digest, stuck: usize) -> String {
    let counted = [
        ("сделано задач", all.merged.len()),
        ("влито целиком", all.landed.len()),
        ("застряло", stuck),
        ("решила сама", all.decided.len() + all.accepted.len()),
        ("посмотрите сами", all.read.len()),
        ("ждёт отправки веток", all.held.len()),
    ];
    let said: Vec<String> = counted.iter().filter(|(_, n)| *n > 0).map(|(what, n)| format!("{what}: {n}")).collect();
    let said =
        if said.is_empty() { "готового нет, работа шла".to_owned() } else { said.join(", ") };
    format!("итоги ночи — {said}. Подробно: bdvr digest")
}

pub const UNPLUGGED: &str = "компьютер не в розетке: новых задач не беру, начатые доведу";

pub const POWER_UNKNOWN: &str = "не узнать, в розетке ли компьютер: беру задачи как обычно";

/// Вопросы, что накопились, пока человека не было, одним уведомлением. `stands` — почему стоит очередь.
pub fn questions_kept(asked: &[(String, String)], stands: Option<&str>) -> String {
    let asked = match asked {
        [] => None,
        [(issue, why)] => Some(format!("{issue}: {why}")),
        _ => {
            let ids: Vec<&str> = asked.iter().map(|(issue, _)| issue.as_str()).collect();
            Some(format!("пока вас не было, накопилось вопросов: {} — {}", asked.len(), ids.join(", ")))
        }
    };
    line(&asked.iter().map(String::as_str).chain(stands).collect::<Vec<_>>().join("; "))
}

/// Настали часы очереди, и она начала следующее без человека (`queue.auto_start`).
pub fn woken(target: &Target) -> String {
    format!("настали часы очереди: {}", chain_next(target))
}

pub const NOTHING_TO_WAKE: &str = "настали часы очереди, но начинать нечего: готовых задач нет";

pub fn not_woken(why: &str) -> String {
    format!("настали часы очереди, но начать не вышло: {why}")
}

/// Задержка одной строкой `bdvr status`: кто ждёт и почему.
pub fn delay(delay: &Delay) -> String {
    let wait = if delay.tasks.len() == 1 { "ждёт" } else { "ждут" };
    format!("{wait} {}: {}", delay.tasks.join(", "), delayed_why(&delay.why))
}

fn delayed_why(why: &Delayed) -> String {
    match why {
        Delayed::Spent { window, until } => limit_holds(&window.name(), SPENT_HOW, *until),
        Delayed::Pace { window, until } => limit_holds(&window.name(), PACE_HOW, *until),
        Delayed::WeekLimit { window, limit, .. } => week_limit(&window.name(), window.used, *limit, window.resets),
        Delayed::Disk { free, need } => cramped(*free, *need),
        Delayed::File { path, .. } => format!("{} — {path}", delayed_task(why)),
        Delayed::Session { session } => session_works(session),
        Delayed::Hours { until } => off_hours(*until),
        Delayed::Unplugged => UNPLUGGED.into(),
        Delayed::Machine { strain } => strained_why(*strain).into(),
    }
}

/// Задержка на месте «готова к началу» в списке экрана: там строка около 30 знаков.
pub fn delayed_task(why: &Delayed) -> String {
    match why {
        Delayed::Spent { until, .. } => format!("лимит потрачен: с {}", clock(*until)),
        Delayed::Pace { until, .. } => format!("опережает темп: с {}", clock(*until)),
        Delayed::WeekLimit { window, .. } => format!("предел недели: сброс {}", clock(window.resets)),
        Delayed::Disk { .. } => "мало места на диске".into(),
        Delayed::File { with, .. } => format!("общий файл с {with}"),
        Delayed::Session { session } => format!("занята сессией {session}"),
        Delayed::Hours { until } => format!("не часы очереди: с {}", clock(*until)),
        Delayed::Unplugged => "нет розетки".into(),
        Delayed::Machine { strain: Strain::Load } => "компьютер перегружен".into(),
        Delayed::Machine { strain: Strain::Memory } => "не хватает памяти".into(),
    }
}

/// Задержка в строке экрана о том, почему очередь стоит. У предела недели команда стоит раньше
/// названия окна и срока: на 80 колонках обрезается конец.
pub fn delayed_news(delay: &Delay) -> String {
    let count = delay.tasks.len();
    let wait = if count % 10 == 1 && count % 100 != 11 { "Ждёт" } else { "Ждут" };
    let why = match &delay.why {
        Delayed::WeekLimit { window, limit, .. } => format!(
            "предел недели {limit}% · bdvr config set queue.week_limit <N>, bdvr resume · лимит «{}», сброс {}",
            window.name(),
            clock(window.resets)
        ),
        why => delayed_why(why),
    };
    format!("{wait} {count}: {why}")
}

/// Недельный лимит дошёл до предела человека: сколько, где предел, когда сброс и как поднять.
pub fn week_limit(name: &str, used: f64, limit: u32, resets: Timestamp) -> String {
    format!(
        "лимит «{name}»: потрачено {used:.0}%, предел {limit}%, сброс {}. Поднять: bdvr config set queue.week_limit <N>, затем bdvr resume",
        clock(resets)
    )
}

/// Показание лимитов старше получаса: как давно его сняли.
pub fn stale(age: SignedDuration) -> String {
    format!("устарело, {}", long_ago(age))
}

/// Лимиты не прочитались: очередь идёт по прежнему показанию.
pub fn limits_unread(e: &anyhow::Error) -> String {
    format!("лимиты: {e:#}")
}

/// Давность одним словом: точнее пары часов её не читают.
pub fn long_ago(age: SignedDuration) -> String {
    let mins = age.as_secs().max(0) / 60;
    match mins {
        0..60 => format!("{mins} мин назад"),
        60..1440 => format!("{} ч назад", mins / 60),
        _ => format!("{} дн назад", mins / 1440),
    }
}

/// Слова Claude Code, на которых оборвалась сессия.
pub fn claude_said(text: &str) -> String {
    format!("Claude Code ответил: {}", one_line(text))
}

/// Claude Code не принял `--advisor`: `why` — его слова.
pub fn no_advisor(why: &str) -> String {
    format!("советник не подключён, сессии идут без него: {why}")
}

pub fn removed(count: usize) -> String {
    format!("из списка Claude убрано законченных сессий: {count}")
}

pub fn shelved(count: usize, to: &Path) -> String {
    format!("переписка законченных сессий перенесена из папки Claude Code в {}: {count}", to.display())
}

pub fn not_shelved(count: usize, first: &str) -> String {
    format!("переписка осталась в папке Claude Code (сессий: {count}): {first}")
}

pub fn not_removed(count: usize, first: &str) -> String {
    format!("claude rm отказал, сессии остались в списке ({count}): {first}")
}

/// Строка `--dry-run` о сессии задачи; `unrated` — метки нет, а оценщик выключен.
pub fn planned(issue: &str, plan: Plan, unrated: bool) -> String {
    let note = if unrated {
        " (без метки сложности, оценка выключена: как средняя)"
    } else {
        ""
    };
    format!("{issue}: {}{note}", plan_line(plan))
}

/// Модель, усилие и советник задачи.
pub fn plan_line(plan: Plan) -> String {
    let later = "после оценки сложности";
    let model = plan.model.map_or_else(
        || format!("модель — {later}"),
        |m| m.map_or_else(|| "модель аккаунта".to_owned(), |m| format!("модель {m}")),
    );
    let effort = plan_effort(plan);
    let advisor = plan.advisor.map_or_else(
        || format!("советник — {later}"),
        |a| a.map_or_else(|| "без советника".to_owned(), |a| format!("советник {a}")),
    );
    format!("{model}, {effort}, {advisor}")
}

pub fn plan_effort(plan: Plan) -> String {
    plan.effort.map_or_else(
        || "усилие — после оценки сложности".to_owned(),
        |e| e.map_or_else(|| "усилие модели".to_owned(), |e| format!("усилие {e}")),
    )
}

/// Местное время, а не сегодня — с датой.
pub fn clock(at: Timestamp) -> String {
    let zone = TimeZone::system();
    let (at, now) = (at.to_zoned_datetime(zone.clone()), Timestamp::now().to_zoned_datetime(zone));
    at.strftime(if at.date() == now.date() { "%H:%M" } else { "%d.%m %H:%M" }).to_string()
}

/// Сервер базы, поднятый в удаляемой копии, не остановился.
pub fn dolt_left(copy: &Path, pid: u32) -> String {
    let name = copy.file_name().unwrap_or_default().to_string_lossy();
    format!("сервер базы в копии {name} не остановился (процесс {pid}): остановите его сами")
}

pub fn deps_left(folders: &[String], why: &str) -> String {
    format!("зависимости не принесены в копию ({}): клон невозможен — {why}", folders.join(", "))
}

pub fn build_left(folder: &str, why: &str) -> String {
    format!("готовая сборка {folder} не принесена в копию, сессия соберёт сама: {why}")
}

pub fn not_brought(paths: &std::collections::BTreeSet<String>) -> String {
    // Журналов бывают сотни, а строка ленты одна.
    let shown: Vec<&str> = paths.iter().take(10).map(String::as_str).collect();
    let more = paths.len() - shown.len();
    let more = if more == 0 { String::new() } else { format!(" и ещё {more}") };
    format!("из .worktreeinclude не принесены сборка, кеш и журналы: {}{more}", shown.join(", "))
}

pub fn deps_behind(command: &str, folder: &str) -> String {
    let folder = if folder.is_empty() { String::new() } else { format!(" в папке {folder}") };
    format!("зависимости в копии отстали от lock-файла ветки: нужна {command}{folder}")
}

/// Человек поменял задачи местами.
pub const REORDERED: &str = "порядок запуска изменён";

/// «Сама» не смогла взять следующий эпик или группу.
pub fn next_not_begun(why: &str) -> String {
    format!("следующая очередь не начата: {why}")
}

/// На доске нет записи, с какими настройками шла прошлая очередь: следующую вести не с чем.
pub const HOW_FORGOTTEN: &str = "неизвестно, как вели прошлую очередь";

/// Просьба остановиться пришла, пока «сама» записывала следующую очередь.
pub const CHAIN_HALTED: &str = "следующее очередь не берёт: вы просили остановиться";
