use jiff::SignedDuration;

use crate::bench::{Bound, Range, Round, Score};
use crate::board::{Sum, Total};
use crate::journal::{Paid, Spend};
use crate::rate::Level;
use crate::security::Reviews;
use crate::sessions::SILENT;
use crate::spans::{Phase, Split};
use crate::study::{Cause, Edited, Part, Purpose, Turn};
use crate::summary::{ByModel, Group, Period, Reason, Returned, Row, Shares, Spread};

use super::*;

/// Назначения в порядке, в котором их показывают.
const PURPOSES: [(Purpose, &str); 7] = [
    (Purpose::Search, "поиск"),
    (Purpose::Read, "чтение файлов"),
    (Purpose::Edit, "правки"),
    (Purpose::Test, "тесты и сборка"),
    (Purpose::Git, "git и bd"),
    (Purpose::Returns, "возвраты"),
    (Purpose::Other, "прочее"),
];

/// Сводка `bdvr spend` по назначениям: о влитых задачах.
pub fn purposes(all: &[Shares]) -> Vec<String> {
    if all.iter().all(|s| s.tasks == 0) {
        return Vec::new();
    }
    let line =
        |name: &str, cells: Vec<String>| cells.iter().fold(format!("{name:<14}"), |line, c| format!("{line}  {c:>10}"));
    let title = |g| match g {
        Group::All => "все",
        Group::Simple => "простые",
        Group::Medium => "средние",
        Group::Hard => "сложные",
        Group::Unrated => "без оценки",
    };
    let mut out = vec![
        "на что ушли токены влитых задач: медиана доли, поэтому в сумме не ровно 100%; одна команда — доля запросов с одним вызовом из запросов с вызовами".to_owned(),
        line("назначение", all.iter().map(|s| title(s.group).to_owned()).collect()),
        line("задач", all.iter().map(|s| s.tasks.to_string()).collect()),
    ];
    out.extend(PURPOSES.iter().map(|(purpose, name)| {
        let cell = |s: &Shares| s.permille.get(purpose).map_or_else(|| "—".to_owned(), |n| share(*n, 1000));
        line(name, all.iter().map(cell).collect())
    }));
    out.push(line(
        "одна команда",
        all.iter().map(|s| s.alone.map_or_else(|| "—".to_owned(), |n| share(n, 1000))).collect(),
    ));
    out
}

/// Проверки безопасности, которых нет в цене задач: одной или всех `tasks`, о чьих проверках известно.
/// `price` — цена самих этих задач.
pub fn security(all: &Reviews, price: u64, tasks: Option<usize>) -> Option<String> {
    let (known, whose) = match tasks {
        Some(n) => (format!(" (задач с ними: {n})"), "этих задач"),
        None => (String::new(), "задачи"),
    };
    let more =
        if price == 0 { String::new() } else { format!(", ещё {} к цене {whose}", share(all.micros, price)) };
    (all.count > 0).then(|| {
        format!(
            "проверки безопасности Claude Code: {}{known}, {} токенов, {}{more}; в суммы и потолки не входят",
            all.count,
            tokens(all.tokens),
            money(all.micros)
        )
    })
}

/// Разбор расхода сессии по строкам.
pub fn study(t: &Total) -> Vec<String> {
    let s = &t.study;
    if s.all.requests == 0 {
        return vec!["разбора нет: журнал сессии уже удалён".into()];
    }
    let part = |p: &Part| {
        // Разбор прежней версии токенов не считал, а журнала уже нет: доля остаётся по цене.
        if s.all.tokens == 0 {
            return format!("запросов {}, {} ({})", p.requests, money(p.micros), share(p.micros, t.spend.micros));
        }
        let share = share(p.tokens, t.spend.tokens());
        // Ноль — модели нет в прайсе.
        let price = if p.micros == 0 { String::new() } else { format!(" ({})", money(p.micros)) };
        format!("запросов {}, {} токенов, {share}{price}", p.requests, tokens(p.tokens))
    };
    let mut out = vec![format!("всего: {}", part(&s.all))];
    out.push(match &s.reading {
        Some(p) => format!("до первой правки: {}", part(p)),
        None => "файлы не правила".into(),
    });
    if let Some(edited) = s.first_edit {
        let what = match edited {
            Edited::Test => "тест",
            Edited::Code => "код",
            Edited::Both => "тест и код одним запросом",
        };
        out.push(format!("первая правка: {what}"));
    }
    if s.after.requests > 0 {
        out.push(format!("после READY, без просьбы очереди: {}", part(&s.after)));
    }
    if s.helpers.requests > 0 {
        out.push(format!("субагенты: {}", part(&s.helpers)));
    }
    out.push(format!("токены: {}", parts(&t.spend)));
    if !s.purposes.is_empty() {
        out.push("на что ушли токены:".into());
        out.extend(PURPOSES.iter().map(|(purpose, name)| {
            let p = s.purposes.get(purpose).copied().unwrap_or_default();
            format!(
                "  {name}: запросов {}, {} токенов, {}, вывод {} знаков",
                p.requests,
                tokens(p.tokens),
                share(p.tokens, t.spend.tokens()),
                p.chars
            )
        }));
    }
    let advisor = t.spend.advisor;
    if advisor.calls > 0 {
        let calls = match (advisor.calls % 10, advisor.calls % 100) {
            (_, 11..=14) => "вызовов",
            (1, _) => "вызов",
            (2..=4, _) => "вызова",
            _ => "вызовов",
        };
        out.push(format!(
            "советник: {} {calls}, вход {}, ответ {}",
            advisor.calls,
            tokens(advisor.input),
            tokens(advisor.output)
        ));
    }
    let short = t.spend.written - t.spend.hour.min(t.spend.written);
    out.push(format!(
        "кеш: записано {} на 5 минут и {} на час, прочитано {}",
        tokens(short),
        tokens(t.spend.hour),
        tokens(t.spend.read)
    ));
    if s.misses > 0 {
        out.push(format!("мимо кеша: запросов {}, записано заново {}", s.misses, tokens(s.missed)));
    }
    out.push(format!("контекст: в начале {}, самый большой {}", tokens(s.first), tokens(s.peak)));
    if !s.compacted.is_empty() {
        let after: Vec<_> = s.compacted.iter().map(u32::to_string).collect();
        out.push(format!("сжатий {}: после запросов {}", after.len(), after.join(", ")));
    }
    let mut tools: Vec<_> = s.tools.iter().collect();
    tools.sort_by_key(|(_, t)| std::cmp::Reverse(t.calls));
    let tools: Vec<_> = tools
        .iter()
        .map(|(name, t)| {
            if t.failed > 0 {
                format!("{name} {} (ошибок {})", t.calls, t.failed)
            } else {
                format!("{name} {}", t.calls)
            }
        })
        .collect();
    out.push(format!("вызовы: {}", tools.join(", ")));
    out.extend(
        s.biggest
            .iter()
            .filter(|o| o.chars > 0)
            .map(|o| format!("большой вывод: {} знаков, запрос {} — {}", o.chars, o.request, one_line(&o.what))),
    );
    // Один ход — это вся сессия: строки выше уже всё сказали. Но не то, что она начата ради возврата.
    if s.turns.len() > 1 || s.turns.first().is_some_and(|t| t.cause != Cause::Start) {
        out.extend(s.turns.iter().enumerate().map(|(i, turn)| turn_line(i + 1, turn, t.spend.tokens())));
    }
    out
}

/// Строка одного хода; `all` — токены всей сессии.
fn turn_line(n: usize, t: &Turn, all: u64) -> String {
    let mut why = vec![cause(t.cause).to_owned()];
    if t.compacted {
        why.push("со сжатием".into());
    }
    if let Some(pause) = t.pause {
        why.push(format!("пауза {}", lasted(SignedDuration::from_secs(pause as i64))));
        // После сжатия контекст новый: о прежнем кеше судить не по чему.
        if !t.compacted && t.requests > 0 {
            why.push(if t.again > 0 {
                format!("кеш остыл, записано заново {}", tokens(t.again))
            } else {
                "кеш тёплый".into()
            });
        }
    }
    format!(
        "ход {n} ({}): запросов {}, новое {}, ответ {}, из кеша {}, {}, контекст до {}",
        why.join(", "),
        t.requests,
        tokens(t.fresh),
        tokens(t.answered),
        tokens(t.read),
        share(t.fresh + t.answered + t.read, all),
        tokens(t.peak)
    )
}

fn cause(c: Cause) -> &'static str {
    match c {
        Cause::Start => "запуск",
        Cause::NoReady => "возврат: нет READY",
        Cause::Halted => "продолжение после обрыва",
        Cause::Answer => "ответ человека",
        Cause::Hint => "ответ в комментариях",
        Cause::Compaction => "сжатие контекста",
        Cause::Uncommitted => "возврат: незакоммиченное",
        Cause::Conflict => "возврат: конфликт слияния",
        Cause::NewCode => "возврат: новый код общей ветки",
        Cause::Moved => "возврат: копия менялась при проверке",
        Cause::Check => "возврат: проверка проекта",
        Cause::Accept => "возврат: приёмочные проверки",
        Cause::Review => "возврат: замечания ревью",
        Cause::Returned => "возврат от очереди",
    }
}

/// Доля в процентах.
pub fn share(part: u64, all: u64) -> String {
    format!("{:.0}%", part as f64 * 100.0 / all.max(1) as f64)
}

/// Токены в тысячах и миллионах.
pub fn tokens(n: u64) -> String {
    if n < 1_000 {
        n.to_string()
    } else if n < 999_500 {
        format!("{:.0} тыс.", n as f64 / 1e3)
    } else {
        format!("{:.1} млн", n as f64 / 1e6).replace('.', ",")
    }
}

/// Доллары по прайсу API.
pub fn money(micros: u64) -> String {
    format!("${:.2}", dollars(micros)).replace('.', ",")
}

/// Сколько длилось.
pub fn lasted(time: SignedDuration) -> String {
    let secs = time.as_secs().max(0);
    match secs {
        0..60 => format!("{secs} с"),
        60..3600 => format!("{} мин", secs / 60),
        _ => format!("{} ч {} мин", secs / 3600, secs % 3600 / 60),
    }
}

/// Токены, а цена справкой; без журнала токенов нет.
pub fn amount(s: &Spend) -> String {
    if s.tokens() == 0 {
        money(s.micros)
    } else if unpriced(s) {
        format!("{} токенов", tokens(s.tokens()))
    } else {
        format!("{} токенов ({})", tokens(s.tokens()), money(s.micros))
    }
}

/// Токены есть, а цены нет: модели нет в прайсе. «$0» сказало бы, что сессия бесплатна.
pub fn unpriced(s: &Spend) -> bool {
    s.micros == 0 && s.tokens() > 0
}

/// Расход задачи одной строкой: сначала токены, цена в конце.
fn total(sum: &Sum) -> String {
    let s = &sum.spend;
    let mut out = Vec::new();
    if s.tokens() > 0 {
        out.push(format!(
            "{} токенов: новое {}, ответ {}, из кеша {}",
            tokens(s.tokens()),
            tokens(s.fresh()),
            tokens(s.answered()),
            tokens(s.read)
        ));
    }
    let mut of_them: Vec<_> = [("ревью", sum.looked), ("возвраты", sum.returned)]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(name, n)| format!("{name} {}", tokens(n)))
        .collect();
    let advisor = s.advisor;
    if advisor.calls > 0 {
        of_them.push(format!("советник {} ({})", tokens(advisor.input + advisor.output), money(advisor.micros)));
    }
    if !of_them.is_empty() {
        out.push(format!("из них {}", of_them.join(", ")));
    }
    if sum.requests > 0 {
        out.push(format!("запросов {}", sum.requests));
    }
    out.extend((!unpriced(s)).then(|| format!("по прайсу API {}", money(s.micros))));
    out.join(" · ")
}

/// Верхняя граница сравнения.
pub fn bench_bound(b: &Bound, cap: u32) -> String {
    format!(
        "сессий: {}, каждая не дороже ${cap}. Верхняя граница — ${} по прайсу API, это не больше {} токенов, если всё читать из кеша. Потолок проверяется между запросами: последним сессия может его немного перебрать",
        b.sessions,
        b.dollars,
        tokens(b.tokens)
    )
}

pub fn bench_agree(dollars: u32) -> String {
    format!("ничего не запущено. Согласны на эту границу — та же команда с --agree {dollars}")
}

/// Прогон рядом с прошлым.
pub fn bench_table(new: &Round, old: Option<&Round>) -> String {
    let about = |r: &Round| format!("{} {}, {}", r.model, r.effort, clock(r.at));
    let range = |r: &Range, say: fn(u64) -> String| format!("{} ({}–{})", say(r.median), say(r.min), say(r.max));
    let time = |s: u64| lasted(SignedDuration::from_secs(i64::try_from(s).unwrap_or(i64::MAX)));
    let row = |who: &str, s: &Score| {
        format!("  {who:<8} {}/{}  {}  {}", s.accepted, s.runs, range(&s.tokens, tokens), range(&s.secs, time))
    };
    let mut out = vec![format!("стало: {}", about(new))];
    out.extend(old.map(|o| format!("было:  {}", about(o))));
    out.push("принято, токены и время: медиана (от–до)".into());
    for task in new.tasks() {
        out.push(task.to_owned());
        let Some(now) = new.score(task) else { continue };
        let was = old.and_then(|o| o.score(task));
        out.extend(was.iter().map(|w| row("было", w)));
        out.push(row("стало", &now));
        if let Some(was) = was {
            let said = |what: &str, a: &Range, b: &Range| match a.meets(b) {
                true => format!("{what} — в пределах разброса"),
                false if b.median < a.median => format!("{what} — меньше"),
                false => format!("{what} — больше"),
            };
            out.push(format!(
                "  {}, {}",
                said("токены", &was.tokens, &now.tokens),
                said("время", &was.secs, &now.secs)
            ));
        }
    }
    let whole = |r: &Round| {
        let sum = |of: fn(&crate::bench::Cell) -> u64| r.cells.iter().map(of).sum::<u64>();
        let accepted = r.cells.iter().filter(|c| c.accepted).count();
        format!(
            "принято {accepted} из {}, {} токенов, {} ({})",
            r.cells.len(),
            tokens(sum(|c| c.tokens)),
            time(sum(|c| c.secs)),
            money(sum(|c| c.micros))
        )
    };
    out.extend(old.map(|o| format!("всего было:  {}", whole(o))));
    out.push(format!("всего стало: {}", whole(new)));
    out.join("\n")
}

/// Строка ленты о сделанной задаче.
pub fn done(time: Option<SignedDuration>, sum: &Sum) -> String {
    let time = time.map_or_else(String::new, |t| format!(" за {}", lasted(t)));
    let mut line = format!("{DONE}{time} · {}", total(sum));
    if sum.outgrown() {
        // Журнала с размером контекста может не быть, а о сжатии известно.
        let upto = if sum.peak > 0 {
            format!("контекст до {}", tokens(sum.peak))
        } else {
            "было сжатие".into()
        };
        line.push_str(&format!(" · {upto}: задача была велика"));
    }
    line
}

/// Хвост строки о сделанной задаче: на что ушло долгое время и сколько компьютер спал. `time` —
/// уже без сна; `split` — только когда очередь отмечала, что с задачей происходит.
pub fn went(time: SignedDuration, split: Option<&Split>) -> String {
    let Some(split) = split else { return String::new() };
    let mut out = String::new();
    if let Some((phase, most)) = split.most().filter(|_| time > LONG_TASK) {
        let on = match phase {
            Phase::Works => "работу агента",
            Phase::Checks | Phase::Accept => "проверки",
            Phase::Merge => "слияние",
            Phase::Limit => "ожидание лимита или очереди",
            Phase::Human => "ожидание вас",
            Phase::Silent => "молчание агента",
            Phase::Closed => unreachable!("Split::most не называет закрытую"),
        };
        out = format!(" · больше всего ушло на {on}: {}", lasted(most));
    }
    if split.asleep >= SignedDuration::from_mins(1) {
        out.push_str(&format!(" · {}", slept(split.asleep)));
    }
    out
}

/// С какого времени задача долгая и о ней стоит сказать, на что оно ушло.
const LONG_TASK: SignedDuration = SignedDuration::from_mins(30);

pub fn slept(time: SignedDuration) -> String {
    format!("сон компьютера {} не в счёт", lasted(time))
}

pub fn silent(quiet: SignedDuration) -> String {
    format!("молчит {}", lasted(quiet))
}

pub fn wrote(ago: SignedDuration) -> String {
    format!("писал в журнал {} назад", lasted(ago))
}

/// Что сейчас с задачей в работе, для `bdvr status`.
pub struct Live<'a> {
    pub time: SignedDuration,
    pub asleep: SignedDuration,
    /// Что отметила идущая очередь.
    pub phase: Option<Phase>,
    /// Сколько назад агент писал в журнал; `None` — журнала ещё нет.
    pub quiet: Option<SignedDuration>,
    /// Работу сдала сессия словом READY или человек за неё.
    pub handed: bool,
    pub ended: bool,
    /// Ведёт ли очередь кто-нибудь: без неё сданное никто не проверяет и не вливает.
    pub running: bool,
    /// Очередь ждёт проверку безопасности коммита.
    pub reviewing: bool,
    /// Идущий вызов; пусто — агент думает.
    pub doing: &'a str,
}

pub fn live(l: &Live) -> String {
    let now = match (l.phase, l.quiet) {
        _ if l.reviewing => super::tasks::REVIEWING.to_owned(),
        _ if l.running && l.handed || matches!(l.phase, Some(Phase::Checks | Phase::Merge)) => {
            "проверки и слияние".to_owned()
        }
        (Some(Phase::Human), _) => "ждёт вас".to_owned(),
        (Some(Phase::Limit), _) => "ждёт лимит или очередь".to_owned(),
        (_, None) => SESSION_STARTS.to_owned(),
        // Раньше молчания: сданная и законченная сессия и не должна писать.
        _ if l.handed || l.ended => TURN_OVER.to_owned(),
        (_, Some(quiet)) if quiet >= SILENT => silent(quiet),
        _ if l.doing.is_empty() => "агент думает".to_owned(),
        _ => format!("агент работает: {}", l.doing),
    };
    let mut out = format!("идёт {} · {now}", lasted(l.time));
    if let Some(quiet) = l.quiet {
        out.push_str(&format!(" · {}", wrote(quiet)));
    }
    if l.asleep >= SignedDuration::from_mins(1) {
        out.push_str(&format!(" · {}", slept(l.asleep)));
    }
    out
}

/// Первая строка разбора задачи.
pub fn summary(issue: &str, time: Option<SignedDuration>, sum: &Sum) -> String {
    let time = time.map_or_else(String::new, |t| format!("{} · ", lasted(t)));
    format!("{issue}: {time}{}", total(sum))
}

/// Заголовок `bdvr spend`.
pub fn table_head() -> String {
    columns(["задача", "время", "токенов", "запросов", "модель", "по прайсу API"])
}

/// Строка `bdvr spend`; прочерк — чего не знает ни журнал, ни доска.
pub fn row(name: &str, time: Option<SignedDuration>, going: bool, sum: &Sum, model: &str) -> String {
    let dash = || "—".to_owned();
    let mut time = time.map_or_else(dash, lasted);
    if going {
        time += ", идёт";
    }
    let count = if sum.spend.tokens() == 0 { dash() } else { tokens(sum.spend.tokens()) };
    let requests = if sum.requests == 0 { dash() } else { sum.requests.to_string() };
    let price = if unpriced(&sum.spend) { dash() } else { money(sum.spend.micros) };
    columns([name, &time, &count, &requests, model, &price])
}

fn columns([name, time, tokens, requests, model, money]: [&str; 6]) -> String {
    format!("{name:<14}  {time:<14}  {tokens:>9}  {requests:>8}  {model:<18}  {money}")
}

/// Сводка `bdvr spend` по сложности: о влитых задачах.
pub fn levels(rows: &[Row]) -> Vec<String> {
    let dash = || "—".to_owned();
    let pair = |s: Option<Spread>, of: &dyn Fn(u64) -> String| {
        s.map_or_else(dash, |s| format!("{} / {}", of(s.median), of(s.max)))
    };
    let line = |[name, tasks, first, head, time, requests, tokens]: [&str; 7]| {
        format!("{name:<12}  {tasks:>5}  {first:>13}  {head:>6}  {time:<20}  {requests:<10}  {tokens}")
    };
    let mut out = vec![
        "влитые задачи по сложности; время, запросы и токены — медиана / наибольшее".to_owned(),
        line(["сложность", "задач", "с первого раза", "начало", "время", "запросов", "токенов"]),
    ];
    out.extend(rows.iter().map(|r| {
        let name = match r.level {
            Some(Level::Simple) => "простые",
            Some(Level::Medium) => "средние",
            Some(Level::Hard) => "сложные",
            None => "без оценки",
        };
        let first = if r.tasks == 0 { dash() } else { r.first_try.to_string() };
        line([
            name,
            &r.tasks.to_string(),
            &first,
            &r.head.map_or_else(dash, |(part, all)| share(part, all)),
            &pair(r.time, &|secs| lasted(SignedDuration::from_secs(i64::try_from(secs).unwrap_or(i64::MAX)))),
            &pair(r.requests, &|n| n.to_string()),
            &pair(r.tokens, &tokens),
        ])
    }));
    out
}

/// Задачи до даты и с неё: две строки и, если с одной стороны меньше пяти задач, — что выводы рано.
pub fn since(day: &str, before: &Period, after: &Period) -> Vec<String> {
    let dash = || "—".to_owned();
    let secs = |n: u64| lasted(SignedDuration::from_secs(i64::try_from(n).unwrap_or(i64::MAX)));
    let line = |name: String, s: &Period| {
        let first = if s.tasks == 0 {
            dash()
        } else {
            format!("{} ({})", s.first_try, share(s.first_try as u64, s.tasks as u64))
        };
        let back = if s.studied == 0 { dash() } else { share(s.returned, s.studied) };
        format!(
            "{name:<12}  задач {:>3}  с первого раза {first:>10}  токенов {:>8}  время {:>10}  токенов на возвраты {back}",
            s.tasks,
            s.tokens.map_or_else(dash, tokens),
            s.secs.map_or_else(dash, secs),
        )
    };
    let mut out = vec![
        format!("задачи, начатые до {day} и с него; дата включительно, по часам этого Mac"),
        line(format!("до {day}"), before),
        line(format!("с {day}"), after),
    ];
    if before.tasks.min(after.tasks) < 5 {
        out.push("с одной стороны меньше 5 задач: выводы делать рано".to_owned());
    }
    out
}

/// Неверная дата у `--since`: с примером, как её писать.
pub fn since_bad(text: &str) -> String {
    format!("не понять --since «{text}»: нужна дата ГГГГ-ММ-ДД, например 2026-12-24")
}

/// Причины возвратов для `bdvr spend`; возвратов не было — пусто.
pub fn returns(all: &[Returned]) -> Vec<String> {
    let line = |r: &Returned| {
        let name = match r.reason {
            Reason::Check => "проверка проекта",
            Reason::Accept => "приёмочные проверки",
            Reason::Conflict => "конфликт слияния",
            Reason::Uncommitted => "незакоммиченное",
            Reason::NoReady => "нет READY",
            Reason::Review => "замечания ревью",
            Reason::NewCode => "новый код общей ветки",
            Reason::Moved => "копия менялась при проверке",
            Reason::Other => "другое",
            Reason::Flaky => "нестабильная проверка",
            Reason::Busy => "занятый компьютер",
        };
        format!("{name:<28}  {:>5}", r.tasks.len())
    };
    let mut out = Vec::new();
    let heads = [
        (true, "почему возвращались влитые задачи, задач; одна задача бывает в нескольких строках"),
        (false, "не по вине задачи, «с первого раза» это не портит"),
    ];
    for (fault, head) in heads {
        let own: Vec<_> = all.iter().filter(|r| r.fault == fault).map(line).collect();
        if !own.is_empty() {
            out.push(head.to_owned());
            out.extend(own);
        }
    }
    out
}

/// Доля с первого раза по моделям; на меньше чем пяти задачах процент ничего не значит.
pub fn models(all: &[ByModel]) -> Vec<String> {
    if all.is_empty() {
        return Vec::new();
    }
    let line = |name: &str, tasks: &str, first: &str| format!("{name:<28}  {tasks:>5}  {first}");
    let mut out = vec![line("модель", "задач", "с первого раза")];
    out.extend(all.iter().map(|m| {
        let name = if m.model.is_empty() { "журнала нет" } else { &m.model };
        let mut first = m.first_try.to_string();
        if m.tasks >= 5 {
            first += &format!(" ({})", share(m.first_try as u64, m.tasks as u64));
        }
        line(name, &m.tasks.to_string(), &first)
    }));
    out
}

/// Токены задачи по видам и с ценой. Чтение кеша обычно в десятки раз больше остального и стоит
/// в десятки раз дешевле записи: одна сумма токенов пугала бы зря.
pub fn volume(s: &Spend) -> String {
    // Записи на доске до цен по видам: без цены, чем с нулём.
    let priced = s.paid != Paid::default();
    let part = |n: u64, micros: u64| {
        if priced { format!("{} (${:.2})", tokens(n), dollars(micros)) } else { tokens(n) }
    };
    let mut new = format!("новое {}", part(s.fresh(), s.paid.new));
    if s.again > 0 {
        new += &format!(", из них {} заново: кеш остыл", part(s.again, s.paid.again));
    }
    let rest = [("ответ", s.answered(), s.paid.output), ("из кеша", s.read, s.paid.read)];
    let rest =
        rest.into_iter().filter(|(_, n, _)| *n > 0).map(|(name, n, micros)| format!(" · {name} {}", part(n, micros)));
    new + &rest.collect::<String>()
}

/// Токены задачи по видам.
pub fn parts(s: &Spend) -> String {
    format!(
        "вход {}, ответ {}, запись в кеш {}, чтение кеша {}",
        tokens(s.input),
        tokens(s.output),
        tokens(s.written),
        tokens(s.read)
    )
}

pub fn dollars(micros: u64) -> f64 {
    micros as f64 / 1e6
}
