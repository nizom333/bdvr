use std::collections::BTreeSet;

use crate::ending::{self};
use crate::review::{Finding, Place, Rules};
use crate::words::many;

/// Почему файл нужно прочитать человеку.
pub const RISKY_PATH: &str = "вход, доступ или схема базы";

/// Почему человеку читать влитую рискованную задачу.
pub const RISKY_TASK: &str = "рискованная задача";

/// Почему файл рискованной задачи нужно прочитать человеку.
pub fn risky_task(issue: &str, title: &str) -> String {
    format!("{RISKY_TASK} {issue} «{title}»")
}

/// Вид находки: сделанное, о чём задача не просила.
pub const BEYOND: &str = "сверх задачи";

/// Мелкое замечание последнего круга стало задачей `id`.
pub fn put_off(id: &str, what: &str) -> String {
    format!("мелкое замечание ревью отложено в {id}: {what}")
}

/// Мелкие замечания последнего круга не записались задачами: `left` — всё, что ещё держит слияние.
pub fn not_put_off(left: &[Finding], error: &str) -> String {
    format!(
        "не вышло завести задачу о мелком замечании ревью ({error}), слияние ждёт. Повторить — bdvr resume. Остались замечания:\n{}",
        points(left)
    )
}

/// Описание отложенной задачи о мелком замечании последнего круга. По отметке `mark` повтор узнаёт уже заведённую.
pub fn minor_defect(f: &Finding, mark: &str) -> String {
    format!("Мелкое замечание последнего круга ревью, слияния не держало. {mark}\n\n{}", old_defect(f))
}

pub fn broken_rule(rule: &str) -> String {
    format!("нарушено правило «{rule}»: ")
}

/// Что человеку прочитать самому, прежде чем работа уйдёт дальше.
pub fn read_places(places: &[Place]) -> String {
    let lines: Vec<_> = places.iter().map(|p| format!("  {} — {}", p.place, p.why)).collect();
    format!("прочтите сами:\n{}", lines.join("\n"))
}

/// То же перед слиянием в основную ветку: продолжить очередь — значит согласиться.
pub fn read_first(places: &[Place], base: &str, branch: &str) -> String {
    format!(
        "всё проверено, осталось влить в {base}. Перед этим {}\nВсе изменения: git diff {base}...{branch}\nСогласны — bdvr resume",
        read_places(places)
    )
}

pub const REVIEW_OFF: &str = "ревью: выключено настройкой";

/// Строка `run --dry-run`: будет ли ревью в конце спецификации или группы и какое.
pub fn review_plan(rules: &Rules, unseen: bool, no_branch: bool) -> String {
    if no_branch {
        "ревью: не будет — без общей ветки".into()
    } else if unseen {
        "ревью: выключено флагом --no-review".into()
    } else if !rules.enabled {
        REVIEW_OFF.into()
    } else {
        let Rules { model, effort, rounds, fixes_effort, budget, small_budget, medium_budget, .. } = rules;
        let (small, medium) = (small_budget.min(budget), medium_budget.min(budget));
        format!(
            "ревью: модель {model}, усилие {effort}, исправлений — {fixes_effort}, кругов не больше {rounds}, \
             предел ${budget} (до 100 строк — ${small}, до 500 — ${medium})"
        )
    }
}

/// Ревью потратило деньги и не ответило.
pub fn review_lost(error: &str) -> String {
    format!("ревью не ответило: {error}. Повторить — bdvr resume, обойтись без него — bdvr resume --no-review")
}

/// Ревью маленькой работы упёрлось в свой предел. `next` — предел следующего.
pub fn review_tight(limit: u32, next: Option<u32>) -> String {
    let next = next.map(|full| format!(", у следующего будет ${full}")).unwrap_or_default();
    format!("истрачен предел ${limit} для работы такого размера{next}")
}

/// Итог круга в ленте событий.
pub fn reviewed(round: u32, found: usize, cost: f64, secs: u64) -> String {
    let found = match found {
        0 => "замечаний нет".to_owned(),
        n => format!("{n} {}", many(n as u64, ["замечание", "замечания", "замечаний"])),
    };
    format!("ревью, круг {round}: {found}, ${cost:.2}, {secs} с")
}

/// Круги ревью кончились, а замечания остались.
pub fn review_stuck(findings: &[Finding], rounds: u32) -> String {
    format!(
        "замечания остались, а кругов ревью уже {rounds}:\n{}\nДать ещё круг: исправить их или посмотреть сделанное после — bdvr resume --rounds 1, влить как есть — bdvr resume --no-review",
        points(findings)
    )
}

/// В ветке есть сделанное после последнего круга.
pub const ROUNDS_SPENT: &str =
    "после последнего круга ревью в работе есть новое: его ревью не видело, а круги кончились";

/// Человек дал ещё `more` кругов: всего их может быть `until`.
pub fn rounds_given(more: u32, until: u32) -> String {
    format!("вы дали ревью ещё {more} {}: всего не больше {until}", many(more.into(), ["круг", "круга", "кругов"]))
}

fn points(findings: &[Finding]) -> String {
    findings.iter().map(|f| format!("- {}", f.text())).collect::<Vec<_>>().join("\n")
}

/// Название и текст задачи о замечаниях ревью. Второй абзац — по замеру 22–24.12.2026: после
/// исправлений ревью нашло дефекты ещё 13 раз, 8 — тот же в другом месте, 5 принесла сама правка.
/// `earlier` — что прежние круги говорили о тех же файлах: без этого исправление возвращало старое.
pub fn defects(findings: &[Finding], earlier: &[Vec<Finding>]) -> (String, String) {
    let named =
        |file: &str| earlier.iter().filter(|round| round.iter().any(|f| ending::file(&f.place) == file)).count();
    let files: BTreeSet<&str> = findings.iter().map(|f| ending::file(&f.place)).collect();
    // Третий частный случай подряд значит, что правят не то правило.
    let again: Vec<_> = files.into_iter().map(|file| (file, named(file) + 1)).filter(|(_, n)| *n > 2).collect();
    let again: Vec<_> = again.iter().map(|(file, n)| format!("`{file}` в {n}-й раз")).collect();
    let table = if again.is_empty() {
        String::new()
    } else {
        "- [ ] Таблица случаев записана комментарием к задаче, каждую строку о поведении проверяет тест\n".to_owned()
    };
    let mut text = format!(
        "Все задачи влиты и проверены, а ревью нашло дефекты. Каждый сначала докажите сами. Настоящий исправьте вместе с тестом, который без исправления падает. Неверный оставьте и запишите комментарием `DECISION:` почему: ревью это прочтёт.\n\n\
         Пример в замечании — один случай, а исправить нужно правило. До правки найдите поиском все места, где решается то же самое: другая сторона условия, соседний вызов, вложенный случай. Исправьте их вместе. Потом проверьте саму правку: данные, сохранённые до неё, отказ между её шагами, случаи, которых она раньше не касалась. Следующее ревью чаще всего находит именно это.\n\n\
         Если такую ошибку может поймать линтер проекта, добавьте правило, а в его сообщении скажите, как исправить: следующая сессия её не повторит.\n\n\
         ## Acceptance criteria\n\n\
         - [ ] Каждый дефект либо исправлен вместе с тестом, который без исправления падает, либо оставлен с комментарием `DECISION:`\n\
         - [ ] В отчёте для каждого исправленного названы другие места с тем же правилом, исправленные или проверенные\n\
         {table}\n\
         ## Дефекты\n\n{}",
        points(findings)
    );
    if !earlier.is_empty() {
        text += "\n\n## Что это ревью уже находило в этих файлах\n\nПрошлые круги это исправили или отклонили с доводами: не верните прежнее. Если новое замечание спорит со старым, найдите поведение, которое устраивает оба, и запишите его комментарием `DECISION:`.";
        if !again.is_empty() {
            text += &format!(
                " Ревью называет {}: не правьте ещё один случай, а выпишите таблицей все сочетания условий, от которых зависит ответ, и что должно выйти в каждом. Сверьте с ней код.",
                again.join(", ")
            );
        }
        text += &format!("\n\n{}", points(&earlier.concat()));
    }
    ("Исправить замечания ревью".into(), text)
}

/// Описание отложенной задачи о дефекте: давнем, который ревью нашло по дороге, или мелком.
pub fn old_defect(f: &Finding) -> String {
    let rule = if f.rule.is_empty() { String::new() } else { broken_rule(&f.rule) };
    format!(
        "{}\n\n{rule}{}\n\n{}\n\n## Acceptance criteria\n\n- [ ] Дефект исправлен вместе с тестом, который без исправления падает",
        f.place, f.what, f.example
    )
}
