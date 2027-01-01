//! Слова о ветках, сервере и выпусках.

use super::{shown, tasks};
use crate::flow::{Flow, Land, Push, TEMPLATES, Template};
use crate::leak::{Leak, Place};
use crate::model::Issue;
use crate::release::Pending;
use crate::remote::Request;
use crate::settings::Value;
use crate::work::Range;

pub const NO_SERVER: &str = "отправлять некуда: у проекта нет удалённого репозитория";

fn from_to(range: &Range) -> String {
    format!("{}..{}", short(&range.0), short(&range.1))
}

pub fn sent(branch: &str, server: &str) -> String {
    format!("ветка {branch} отправлена на {server}")
}

/// Работа уже влита здесь, поэтому это не сбой, а несделанное: чем доделать — тут же.
pub fn not_sent(branch: &str, server: &str, why: &str) -> String {
    format!(
        "ветка {branch} не отправлена на {server}: {why}. Уйдёт со следующей готовой работой или сейчас: git push {server} {branch}"
    )
}

/// Где нашлось похожее на ключ или пароль. Самого значения нет: эти слова уходят в ленту.
pub fn leak(leak: &Leak) -> String {
    let kind = tasks::secret(leak.kind);
    let at = place(&leak.place);
    match &leak.place {
        Place::File { line, past, .. } => {
            let at = if *line == 0 { at } else { format!("{at}:{line}") };
            let past = past.as_ref().map(|id| format!("; потом убран, но остался в истории: git show {id}"));
            format!("{at} ({kind}{})", past.unwrap_or_default())
        }
        Place::Commit(_) | Place::Tag => format!("{at} ({kind})"),
    }
}

fn place(place: &Place) -> String {
    match place {
        Place::File { path, .. } => path.clone(),
        Place::Commit(id) => format!("текст коммита {id}"),
        Place::Tag => "текст тега".to_owned(),
    }
}

/// Места по одному в строке. Без них человек решал бы вслепую, а сотню за раз не прочтёт.
fn places(found: &[Leak]) -> String {
    const MOST: usize = 20;
    let mut lines: Vec<String> = found.iter().take(MOST).map(|one| format!("- {}\n", leak(one))).collect();
    lines.extend((found.len() > MOST).then(|| format!("- и ещё {}\n", found.len() - MOST)));
    lines.concat()
}

/// Перед местами, где он нашёлся.
const LOOKS_SECRET: &str = "похоже, в ней есть ключ или пароль";

pub fn push_yourself(branch: &str, server: &str) -> String {
    format!("git push {server} {branch}")
}

/// Работа уже влита здесь, а на сервер уйдёт только по слову человека: его слово — собственный `git push`.
pub fn held(branch: &str, server: &str, found: &[Leak]) -> String {
    let (fake, them, real) = match found {
        [_] => ("это не настоящий ключ", "нём", "настоящий"),
        _ => ("настоящих тут нет", "них", "есть настоящий"),
    };
    format!(
        "ветка {branch} не отправлена на {server}: {LOOKS_SECRET}:\n{}\
         Если {fake}, отправьте сами: {} — и больше я о {them} не спрошу.\n\
         Если {real}, сначала получите вместо него новый там, где он выдан, и только потом отправляйте: убрать его из \
         файла мало, он останется в истории ветки",
        places(found),
        push_yourself(branch, server)
    )
}

/// Ветка, сервер и места находки из строки ленты, которую написала [`held`].
pub fn held_branch(event: &str) -> Option<(&str, &str, Vec<&str>)> {
    let (first, places) = event.split_once('\n')?;
    let (branch, rest) = first.strip_prefix("ветка ")?.split_once(" не отправлена на ")?;
    let (server, _) = rest.split_once(&format!(": {LOOKS_SECRET}:"))?;
    Some((branch, server, places.lines().map_while(|line| line.strip_prefix("- ")).collect()))
}

/// То же, когда отправка — последний шаг: дальше работу принимают на сервере.
pub fn held_request(branch: &str, server: &str, found: &[Leak]) -> String {
    format!("всё проверено, но {}\nПотом — bdvr resume", held(branch, server, found))
}

/// Уведомление о том же: что делать, сказано в ленте. Номеров строк нет: они меняются от любой правки выше по файлу, а
/// звать о том же ключе второй раз незачем. Число мест есть: от нового ключа в том же файле оно растёт.
pub fn held_call(branch: &str, found: &[Leak]) -> String {
    const SHOWN: usize = 3;
    let mut files: Vec<String> = Vec::new();
    for file in found.iter().map(|leak| place(&leak.place)) {
        if !files.contains(&file) {
            files.push(file);
        }
    }
    let rest = if files.len() > SHOWN { " и другие" } else { "" };
    files.truncate(SHOWN);
    let count = if found.len() == 1 { String::new() } else { format!(", мест: {}", found.len()) };
    format!("ветка {branch} не отправлена на сервер: {LOOKS_SECRET}{count} — {}{rest}", files.join(", "))
}

pub fn not_looked(why: &str) -> String {
    format!("не вышло проверить, нет ли там ключей и паролей: {why}")
}

/// До сервера дело не дошло: назвать его и команду отправки здесь нечем.
pub fn unsent(branch: &str, why: &str) -> String {
    format!("ветка {branch} не отправлена на сервер: {why}. Уйдёт со следующей готовой работой")
}

/// Которая из двух веток верна, знает только человек: очередь вернула бы убранное или стёрла чужое.
fn rewritten(branch: &str, server: &str, so: &str) -> String {
    format!(
        "ветку {branch} переписали здесь или на {server}, {so}. Оставьте одну:\n\
         здешнюю — git fetch {server} && git push --force-with-lease {server} {branch}; коммиты, которые есть только там, пропадут\n\
         ту, что на {server}, — git fetch {server} && git switch {branch} && git reset --hard {server}/{branch}; \
         пропадут здешние"
    )
}

/// Посреди работы: очередь идёт дальше.
pub fn rewritten_here(branch: &str, server: &str) -> String {
    rewritten(branch, server, "и больше она не отправляется")
}

pub fn rewritten_apart(branch: &str, server: &str) -> String {
    format!("{}\nПотом — bdvr resume", rewritten(branch, server, "и слияние вернуло бы убранное"))
}

/// Общую ветку продолжил кто-то ещё; посреди работы чужое не вливается.
pub fn strangers(branch: &str) -> String {
    format!("на сервере в ветке {branch} есть коммиты, которых здесь нет: заберу их, когда задачи кончатся")
}

/// Отправить некому: очередь эту ветку больше не ведёт.
pub fn behind(branch: &str) -> String {
    format!(
        "ветка {branch} не отправлена: на сервере в ней есть коммиты, которых здесь нет. Слейте их и отправьте сами"
    )
}

pub fn server_silent(server: &str, why: &str) -> String {
    format!("{server} не ответил: {why}. Продолжаю с тем, что есть здесь")
}

/// Готовое отдано серверу, и дальше всё зависит от его ответа.
pub fn server_needed(server: &str, why: &str) -> String {
    format!(
        "{server} не ответил: {why}. Готовое уже там, а приняли ли его, без ответа не узнать\nПовторить — bdvr resume"
    )
}

pub fn refreshed(branch: &str, server: &str, range: &Range) -> String {
    format!("ветка {branch} обновлена с {server}: {}", from_to(range))
}

pub fn brought(branch: &str, from: &str, range: &Range) -> String {
    format!("в ветку {branch} добавлено то, что было в {from}: {}", from_to(range))
}

/// Две одноимённые ветки разошлись, а сливать их некому: спецификации, где это проверили бы, здесь нет.
pub fn parted(branch: &str, server: &str) -> String {
    format!(
        "ветка {branch} здесь и на {server} разошлись. Слейте их сами: git switch {branch} && git pull --no-rebase {server} {branch}"
    )
}

pub fn dropped_there(branch: &str, server: &str) -> String {
    format!("ветка {branch} убрана и с {server}")
}

pub fn left_there(branch: &str, server: &str, why: &str) -> String {
    format!("ветка {branch} на {server} осталась: {why}")
}

pub const NEW_THERE: &str = "в ней есть коммиты, которых нет в основной ветке";

/// То же о ветке, которую ещё только отправляют.
pub const OTHERS_THERE: &str = "там есть коммиты, которых здесь нет";

pub const NOT_OURS: &str = "её завела не очередь";

/// Удалили бы — на сервере не осталось бы ни одной копии этой работы.
pub fn only_there(base: &str, branch: &str, server: &str) -> String {
    format!(
        "в {base} там её работы ещё нет. Отправите {base} (git push {server} {base}) — удалите и её: \
         git push {server} --delete {branch}"
    )
}

/// Код с тех пор не менялся: его проверили перед тем, как показать.
pub fn shown_passed(what: &str) -> String {
    format!("{what}: код тот же, что вам показали, повтор не нужен")
}

/// Человек удалил общую ветку, не влив её: молча вернуть или закрыть — одинаково неверно. `base` — куда её вливают.
pub fn shared_gone(branch: &str, base: Option<&str>, commit: &str) -> String {
    let unlanded = base.map(|base| format!(", и её изменений в {base} нет")).unwrap_or_default();
    format!(
        "ветки {branch} здесь больше нет{unlanded}\n\
         Вернуть — git branch {branch} {commit}, потом bdvr resume\n\
         Работа не нужна — bdvr stop"
    )
}

/// Готовое ждёт человека, который захотел посмотреть его сам (`git.land` = `ask`).
pub fn own_first(base: &str, branch: &str, online: bool) -> String {
    let there = if online {
        " Можно и через сервер: о пришедшем оттуда сначала скажу."
    } else {
        ""
    };
    format!(
        "всё проверено, осталось влить в {base}. Сначала посмотрите сами: так выбрано в git.land\n\
         Все изменения: git diff {base}...{branch}\n\
         Поправить: git switch {branch} и закоммитить — ваши коммиты проверит полный прогон, без ревью.{there}\n\
         Влить — bdvr resume"
    )
}

/// После показа в общую ветку на сервере добавили ещё: согласие было не об этом.
pub fn own_more(branch: &str, from: &str) -> String {
    format!(
        "в {from} появились коммиты, которых вы здесь ещё не видели\n\
         Посмотреть: git diff {branch}...{from}\n\
         Проверить и влить вместе с ними — bdvr resume"
    )
}

/// Человек продолжил очередь, а его правки в общей ветке ещё не закоммичены: влилось бы без них.
pub fn own_dirty(branch: &str, at: &str, files: &str) -> String {
    format!("в ветке {branch} есть ваши незакоммиченные правки ({at}): закоммитьте или уберите их\n{files}")
}

pub const NO_GH: &str = "программа gh не знает этого сервера";

pub const REQUEST_LOOKS_SECRET: &str = "похоже, в его тексте есть ключ или пароль, а текст — это названия задач";

pub fn not_requested(branch: &str, why: &str) -> String {
    format!("всё проверено, но ветка {branch} не отправлена на сервер: {why}\nПовторить — bdvr resume")
}

/// Что сделать, когда приняли с правками: по коду этого не видно, и очередь поверит только человеку. `more` — в ветке
/// есть и то, чего на сервер ещё не отдавали: заменив её основной, он бы это потерял.
fn accepted_so(base: &str, branch: &str, more: bool) -> String {
    if more {
        format!(
            "Приняли — git switch {branch} && git merge {base}, а где не сходится, оставьте как в {base}; потом bdvr resume. \
             В {branch} есть ещё изменения: они уйдут отдельно"
        )
    } else {
        format!("Приняли — git branch -f {branch} {base}, потом bdvr resume: он всё закроет")
    }
}

/// Ветку на сервере удалили, а её кода в основной не видно. Приняли её или отклонили, знает только человек: ошибись
/// очередь, она закрыла бы невлитую работу.
pub fn request_gone(base: &str, branch: &str, server: &str, more: bool) -> String {
    format!(
        "ветки {branch} на {server} больше нет, а в {base} её изменения не все\n\
         {}\n\
         Не приняли — bdvr resume отправит ветку снова\n\
         Работа не нужна — bdvr stop",
        accepted_so(base, branch, more)
    )
}

pub fn request_closed(url: &str, branch: &str) -> String {
    format!(
        "pull request закрыт непринятым: {url}\n\
         Открыть новый — bdvr resume\n\
         Работа не нужна — bdvr stop: ветка {branch} останется здесь"
    )
}

/// Приняли не туда: в основной ветке этой работы нет, и закрыть её было бы неверно.
pub fn request_elsewhere(url: &str, other: &str, base: &str, branch: &str) -> String {
    format!(
        "pull request принят в {other}, а не в {base}: {url}\n\
         Открыть новый, в {base}, — bdvr resume\n\
         В {base} эта работа не нужна — bdvr stop: ветка {branch} останется здесь"
    )
}

/// `more` — ветка, в которой есть и то, чего сервер не принимал.
pub fn accepted_there(base: &str, more: Option<&str>) -> String {
    let more = more.map(|branch| format!(". В {branch} есть ещё изменения: проверю их и отдам отдельно"));
    format!("сервер принял готовое, оно уже в {base}{}", more.unwrap_or_default())
}

/// Принятое лежит на сервере, а здесь основная ветка ушла в сторону.
pub fn accepted_apart(base: &str, server: &str) -> String {
    format!(
        "pull request принят, но {base} здесь и на {server} разошлись, и принятого здесь ещё нет\n\
         Слейте их: git switch {base} && git pull --no-rebase {server} {base}\n\
         Потом — bdvr resume"
    )
}

/// Без `gh` принятое с правками не отличить от настоящего конфликта, и агент стал бы разбирать готовое.
pub fn maybe_accepted(base: &str, branch: &str, files: &str, more: bool) -> String {
    format!(
        "отданное не сливается с {base}. Так бывает, когда pull request приняли с правками\n\
         {}\n\
         Не приняли — bdvr resume: конфликт разберёт агент\n\
         Файлы:\n{files}",
        accepted_so(base, branch, more)
    )
}

/// `again` — об этом же pull request очередь уже говорила.
pub fn requested(request: &Request, base: &str, branch: &str, again: bool) -> String {
    let after = format!("Примете — bdvr resume: он обновит {base} и уберёт ветку {branch}");
    match request {
        Request::Open(url) if again => format!("pull request ещё не принят: {url}\n{after}"),
        Request::Open(url) => format!("всё проверено, открыт pull request: {url}\n{after}"),
        Request::Offered { url, .. } if again => format!("ветка {branch} ещё не влита в {base}: {url}\n{after}"),
        Request::Offered { url, why } => format!(
            "всё проверено, ветка {branch} отправлена, но pull request не открыт: {why}. Откройте его сами: {url}\n{after}"
        ),
        Request::Not(why) => {
            format!("всё проверено, но pull request не открыт: {why}. Откройте его сами: из {branch} в {base}\n{after}")
        }
    }
}

/// Текст pull request: что сделано, задачами.
pub fn request_text(tasks: &[Issue]) -> String {
    let lines: Vec<String> = tasks.iter().map(|t| format!("- {}: {}", t.id, t.title)).collect();
    format!("Сделано:\n{}\n\nПроверка проекта и полный прогон пройдены.", lines.join("\n"))
}

/// Срочное исправление влито всюду; версию человек ставит сам.
pub fn urgent_landed(release: &str, also: &str) -> String {
    format!("исправление влито в {release} и в {also}. Поставить версию: bdvr release НОМЕР --fix")
}

/// Исправление уже выпущено, а в рабочую ветку не попало: следующий выпуск его потерял бы.
pub fn half_landed(from: &str, to: &str, why: &str) -> String {
    format!("влито в {from}, но не в {to}: {why}\nПотом — bdvr resume")
}

pub fn carrying(from: &str, to: &str) -> String {
    format!("вливаю {from} в {to}")
}

/// `at` — которая из двух рабочая: сводят ветки в ней.
fn joined_at((from, to): (&str, &str), at: &str) -> String {
    format!("git switch {at} && git merge {}", if at == to { from } else { to })
}

pub fn carry_conflict((from, to): (&str, &str), at: &str, files: &str) -> String {
    format!("ветка {from} не сливается с {to}, конфликт в файлах:\n{files}\nСлейте сами: {}", joined_at((from, to), at))
}

pub fn carry_failed((from, to): (&str, &str), at: &str, code: i32, log: &str) -> String {
    // В ту, что уже рабочая, другая влита шагом раньше: сводить нечего.
    let mend = if at == from {
        format!("Поправьте в {at}")
    } else {
        format!("Слейте сами и поправьте: {}", joined_at((from, to), at))
    };
    format!("вместе с {to} полный прогон не прошёл, код {code}. Вывод: {log}\n{mend}")
}

/// Вливать нечего, но самой ветки ещё никто не проверял. `mend` — где её чинить.
pub fn unfit(branch: &str, mend: &str, code: i32, log: &str) -> String {
    let mend = if mend == branch { "прямо в ней".to_owned() } else { format!("в {mend}") };
    format!("ветка {branch} не прошла полный прогон, код {code}. Вывод: {log}\nПоправьте {mend}")
}

pub fn released(tag: &str, to: &str, commit: &str) -> String {
    format!("выпущена {tag}: {to} на коммите {}", short(commit))
}

/// Начало коммита: его хватает и git, и человеку.
fn short(commit: &str) -> String {
    commit.chars().take(8).collect()
}

/// Тег здесь уже стоит, а на сервере его нет, и поставил его не `bdvr release`. `out_of` — ветка выпусков, если в ней
/// этого коммита нет.
pub fn tag_unproven(tag: &str, commit: &str, out_of: Option<&str>, server: &str) -> String {
    let why = out_of.map_or_else(
        || "полного прогона этого коммита bdvr не помнит".to_owned(),
        |to| format!("в {to} этого коммита нет"),
    );
    format!(
        "{tag} уже стоит на коммите {}, но {why}: сам я его не отправлю. Проверить и выпустить — git tag -d {tag}, \
         потом та же команда; отправить как есть — git push {server} {tag}",
        short(commit)
    )
}

/// Полный прогон прошёл, а доска этого не запомнила.
pub fn fit_unsaved(why: &str) -> String {
    format!("полный прогон прошёл, но не записан: выпуск версии повторит его. Почему: {why}")
}

/// Ветку сдвинули в тот самый миг, когда очередь её двигала.
pub fn just_moved(branch: &str) -> String {
    format!("ветку {branch} только что сдвинули: повторите bdvr resume")
}

pub fn tag_sent(tag: &str, server: &str) -> String {
    format!("тег {tag} отправлен на {server}")
}

pub fn tag_not_sent(tag: &str, server: &str, why: &str) -> String {
    format!("тег {tag} не отправлен на {server}: {why}. Отправить: git push {server} {tag}")
}

pub fn tag_held(tag: &str, server: &str, found: &[Leak]) -> String {
    format!(
        "тег {tag} не отправлен на {server}: похоже, в нём есть ключ или пароль:\n{}Если это не так, отправьте сами: git push \
         {server} {tag}",
        places(found)
    )
}

/// Тег без ветки показал бы на сервере выпуск, которого в ветке выпусков нет.
pub fn tag_waits(tag: &str, to: &str, server: &str) -> String {
    format!("тег {tag} не отправлен: сначала нужна ветка {to}. Отправить вместе: git push --atomic {server} {to} {tag}")
}

pub fn tag_taken(tag: &str, server: &str) -> String {
    format!("{tag} уже выпущена: тег есть на {server}, его поставили не здесь")
}

pub fn release_only_here(to: &str, tag: &str) -> String {
    format!("на сервер ничего не отправлено (git.push = none). Отправить: git push origin {to} {tag}")
}

/// Текст тега: версия и что в неё вошло.
pub fn release_text(tag: &str, done: &[String]) -> String {
    if done.is_empty() { tag.to_owned() } else { format!("{tag}\n\n{}", done.join("\n")) }
}

/// `again` — команда, которой это повторить.
pub fn not_released(why: &str, again: &str) -> String {
    format!("версия не выпущена: {why}\nПотом — снова {again}")
}

/// Ответ `bdvr release` без номера.
pub fn release_pending(pending: &Pending, from: &str, to: &str, done: &[String]) -> String {
    let last = pending.last.as_deref();
    let mut lines = vec![last.map_or("выпусков ещё не было".to_owned(), |tag| format!("последний выпуск: {tag}"))];
    if pending.untagged > 0 {
        let next = last.and_then(|tag| next(tag, true)).unwrap_or_default();
        lines.push(format!(
            "в {to} есть исправление без версии, коммитов: {}. Выпустить только его: bdvr release {next} --fix",
            pending.untagged
        ));
    }
    if pending.commits == 0 {
        lines.push(format!("в {from} нет ничего нового"));
        return lines.join("\n");
    }
    lines.push(format!("в {from} сверх {to} — коммитов: {}", pending.commits));
    lines.extend_from_slice(done);
    let next = last.and_then(|tag| next(tag, false)).unwrap_or_else(|| "0.1.0".to_owned());
    lines.push(format!("Выпустить: bdvr release {next}"));
    lines.join("\n")
}

/// Номер, который идёт за этим тегом: `fix` — исправление, иначе растёт середина.
fn next(tag: &str, fix: bool) -> Option<String> {
    let main = tag.strip_prefix('v')?.split(['-', '+']).next()?;
    let parts: Vec<u32> = main.split('.').map(str::parse).collect::<Result<_, _>>().ok()?;
    let [major, minor, patch] = parts[..] else { return None };
    Some(if fix { format!("{major}.{minor}.{}", patch + 1) } else { format!("{major}.{}.0", minor + 1) })
}

pub fn release_git(what: &str, version: &str) -> String {
    format!("{what}\nСогласны — bdvr release {version} --agree")
}

pub const RELEASE_GOES: &str = "версию этого проекта уже выпускают в другом окне";

/// Где то же самое уже проверено: «то же дерево уже проверено в …».
pub const THIS_RELEASE: &str = "этом же выпуске";

pub const NO_RELEASES: &str =
    "ветка выпусков не задана (git.release): выберите порядок веток, например bdvr flow git-flow";

pub fn bad_version(version: &str) -> String {
    format!("«{version}» — не номер версии: нужен вид 1.2.0")
}

fn lands(land: Land, base: &str) -> String {
    match land {
        Land::Auto => format!("готовое очередь вливает в {base} сразу"),
        Land::Ask => format!("готовое сначала смотрите вы, потом bdvr resume вливает его в {base}"),
        Land::Pr => format!("готовое уходит на сервер, и открывается pull request в {base}: принимаете его вы"),
    }
}

/// `also` — куда ещё вливается готовое: на сервер уходит и эта ветка.
fn sends(flow: &Flow, base: &str, also: Option<&str>) -> String {
    let sends = match (flow.push, also) {
        _ if flow.land == Land::Pr => "на сервер уходит ветка спецификации".to_owned(),
        (Push::None, _) => "на сервер ничего не уходит".to_owned(),
        (Push::Base, None) => format!("на сервер уходит {base}"),
        (Push::Base, Some(also)) => format!("на сервер уходят {base} и {also}"),
        (Push::All, None) => format!("на сервер уходят {base} и ветка спецификации"),
        (Push::All, Some(also)) => format!("на сервер уходят {base}, {also} и ветка спецификации"),
    };
    if flow.trusting && flow.online() {
        sends + ", ключи и пароли в них не ищутся"
    } else {
        sends
    }
}

/// Строка `run` о том, куда попадёт работа. `base` нет — готовое никуда не вливается; `also` — куда ещё уйдёт срочное
/// исправление.
pub fn branches(flow: &Flow, into: &str, base: Option<&str>, also: Option<&str>) -> String {
    let Some(base) = base else {
        let sends = if flow.push == Push::All { ", она же уходит на сервер" } else { "" };
        return format!("ветки: готовое остаётся в {into}{sends}");
    };
    let then = also.map(|also| format!(", потом и в {also}")).unwrap_or_default();
    format!("ветки: задачи — в {into}, {}{then}; {}", lands(flow.land, base), sends(flow, base, also))
}

/// Ответ `bdvr flow`: что действует и что ещё бывает. `there` — есть ли основная ветка: без неё вливать некуда.
pub fn flow(flow: &Flow, there: bool) -> String {
    let base = flow.main();
    let release = match &flow.release {
        Some(release) => format!("Версии выпускает bdvr release: {base} — в {release}, с тегом."),
        None => "Ветки выпусков нет.".to_owned(),
    };
    let mut text = if there {
        format!("Сейчас: {}; {}. {release}\n", lands(flow.land, base), sends(flow, base, None))
    } else {
        format!("Сейчас: ветки {base} нет, и готовое остаётся в ветке спецификации.\n")
    };
    let now = Template::now(flow).map(|t| t.name);
    for template in &TEMPLATES {
        let mark = if now == Some(template.name) { "●" } else { " " };
        text += &format!("\n{mark} {:9} {}", template.name, about(template));
    }
    text + "\n\nВыбрать: bdvr flow git-flow. С отправкой на сервер: bdvr flow git-flow --push"
}

fn about(template: &Template) -> &'static str {
    match template.name {
        "git-flow" => "вся работа — в develop, главная ветка двигается только выпусками с тегом",
        "review" => "как git-flow, но готовое сначала смотрите вы и сами решаете, когда влить",
        "pr" => "как git-flow, но готовое принимаете на сервере через pull request",
        "trunk" => "одна основная ветка, без develop и выпусков",
        _ => "",
    }
}

pub fn no_flow(name: &str) -> String {
    let names: Vec<&str> = TEMPLATES.iter().map(|t| t.name).collect();
    format!("нет порядка «{name}», есть: {}", names.join(", "))
}

pub const NO_MAIN: &str = "ни master, ни main нет: назовите главную ветку, --main ИМЯ";

pub fn branch_made(branch: &str, from: &str) -> String {
    format!("создана ветка {branch} от {from}")
}

/// Строка о записанном ключе; без значения — ключ убран.
pub fn flow_key(key: &str, value: Option<&Value>) -> String {
    value.map_or_else(|| format!("  {key} — не задана"), |value| format!("  {key} = {}", shown(value)))
}

pub fn flow_saved(path: &str) -> String {
    format!("записано в {path}: закоммитьте его, и порядок будет у всех, кто работает с проектом")
}

/// Файл проекта не может ослабить то, что человек выбрал для себя.
pub fn flow_stricter(land: &str) -> String {
    format!("в вашем файле git.land = {land}, и он строже: действует он")
}

/// `resume` прочёл файл проекта не там, где очередь начали; `was` — где, `None` — этого никто не записал.
pub fn flow_kept(open: Option<&str>, was: Option<&str>) -> String {
    let commit = |place: &str| place.len() >= 40 && place.bytes().all(|b| b.is_ascii_hexdigit());
    let named = |place: &str| if commit(place) { short(place) } else { place.to_owned() };
    let open = open.map_or_else(|| "не на ветке".to_owned(), |open| format!("на {}", named(open)));
    let Some(was) = was else {
        return format!(
            "папка проекта открыта {open}, а с чего начата очередь, не записано: порядок веток остаётся прежним. Новый возьмёт следующая очередь, bdvr run"
        );
    };
    let back = if commit(was) { "git switch --detach" } else { "git switch" };
    let was = named(was);
    format!(
        "папка проекта открыта {open}, а очередь начата с {was}: порядок веток остаётся прежним. Нужен новый — {back} {was}, потом bdvr resume"
    )
}

/// Порядок веток сменили вместе с основной, а начатая очередь свою помнит.
pub fn flow_rebased(was: &str, now: &str) -> String {
    format!(
        "основная ветка в настройках была {was}, стала {now}: начатая очередь идёт прежним порядком веток. Нужен новый — bdvr stop, потом bdvr run"
    )
}

/// Срочному исправлению некуда идти дальше ветки выпусков: следующий выпуск его потерял бы.
pub fn urgent_alone(release: &str, usual: &str) -> String {
    format!("ветки {usual} здесь нет: исправление попадёт только в {release}, а в {usual} его нужно будет влить самим")
}

/// Настройки читаются из папки проекта, а она отстаёт от основной ветки.
pub fn flow_elsewhere(open: &str, base: &str) -> String {
    format!("папка проекта открыта на {open}, а настройки читаются из неё: переключите её, git switch {base}")
}

/// Конец спецификации не вышел, и чинить его сама очередь больше не будет.
pub fn whole_stuck(title: &str, seen: &str, tried: bool) -> String {
    let after = if tried { "и после исправлений не выходит: " } else { "" };
    format!("{after}{title}. {seen}")
}
