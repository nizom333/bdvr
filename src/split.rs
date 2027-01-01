//! Слишком большая задача — на части по порядку критериев, без модели. Обратное `bdvr merge`: план —
//! без bd и без диска, `apply` пишет план, `undo` возвращает недоделанное. Делят команда человека и очередь
//! с `queue.split`.

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context as _, Result, ensure};

use crate::forest::Forest;
use crate::model::{Issue, MERGING_PREFIX, PART_PREFIX, SPLIT_KEPT_PREFIX, SPLITTING_PREFIX, Status};
use crate::tasks::Door;
use crate::{accept, rate, words};

/// Одна часть: первая — сама исходная задача.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// `None` — ещё не заведена.
    pub id: Option<String>,
    pub title: String,
    pub description: String,
    /// Поле `acceptance_criteria`.
    pub acceptance: String,
    /// Метка, по которой повтор находит заведённую часть; у первой пустая.
    pub label: String,
    /// Заведена, но предыдущую часть не ждёт: связь надо поставить.
    pub unlinked: bool,
    /// Исходную отложил человек, а эта часть ещё нет: отложить и её.
    pub defer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub keep: String,
    /// Метка исходной на время деления.
    pub mark: String,
    /// Исходную прячем от очереди и потом возвращаем; отложенная человеком такой и остаётся.
    pub hold: bool,
    /// Метка уже стоит: прошлый запуск оборвался.
    pub marked: bool,
    pub parts: Vec<Part>,
    /// Кто ждёт исходную: будет ждать последнюю часть.
    pub waiters: Vec<String>,
    /// Из них те, кто последнюю уже ждёт.
    pub rewired: Vec<String>,
    pub parent: String,
    pub priority: i64,
    pub issue_type: String,
    pub notes: String,
    /// Метки новых частей: как у исходной.
    pub labels: Vec<String>,
}

pub fn plan(forest: &Forest, id: &str, taken: &HashSet<String>) -> Result<Plan> {
    let x = forest.get(id).ok_or_else(|| anyhow::anyhow!("нет задачи {id}"))?;
    let refused = |why: &str| words::split_refused(id, why);
    ensure!(!x.closed(), refused("закрыта"));
    ensure!(x.issue_type != "epic", refused("это эпик"));
    ensure!(x.status != Status::InProgress && !taken.contains(id), refused("уже в работе"));
    ensure!(!forest.has_children(id), refused("у неё есть подзадачи"));
    ensure!(x.merging().next().is_none(), refused("в неё вливают другие: сначала доделайте bdvr merge"));
    let count = rate::criteria(x);
    ensure!(count > 0, refused("нет критериев приёмки"));
    let limit = rate::limit(x);
    let text = format!("{limit}\0{}\0{}", x.description, x.acceptance_criteria);
    let hash: String = accept::fingerprint(text.as_bytes()).chars().take(8).collect();
    let old = x.labels.iter().find(|l| l.starts_with(SPLITTING_PREFIX) || l.starts_with(SPLIT_KEPT_PREFIX));
    let (mark, hold) = match old {
        // Части уже заведены по прежнему тексту: по новому критерии пропали бы или задвоились.
        Some(mark) => {
            ensure!(mark.ends_with(&format!(":{hash}")), words::split_changed(id, mark));
            (mark.clone(), mark.starts_with(SPLITTING_PREFIX))
        }
        None => {
            ensure!(count > limit, words::split_small(id, count, limit));
            let hold = x.status == Status::Open;
            let prefix = if hold { SPLITTING_PREFIX } else { SPLIT_KEPT_PREFIX };
            (format!("{prefix}{hash}"), hold)
        }
    };

    let total = count.div_ceil(limit);
    let mut parts: Vec<Part> = Vec::with_capacity(total);
    let mut from = 0;
    for k in 0..total {
        // Поровну: первые части на один критерий больше остальных.
        let range = from..from + count / total + usize::from(k < count % total);
        from = range.end;
        let mut index = 0;
        let description = only(&x.description, &range, &mut index);
        let acceptance = only(&x.acceptance_criteria, &range, &mut index);
        let (found, title, label) = if k == 0 {
            (Some(x), x.title.clone(), String::new())
        } else {
            let label = format!("{PART_PREFIX}{id}:{hash}:{}", k + 1);
            let found = forest.issues().find(|p| p.labels.contains(&label));
            (found, words::split_title(&x.title, k + 1, total), label)
        };
        let previous = parts.last().and_then(|p| p.id.as_deref());
        let unlinked =
            k > 0 && found.is_some_and(|p| !p.closed() && previous.is_none_or(|on| !p.blockers().any(|b| b == on)));
        // Открытая часть отложенной работы попала бы в набор очереди и ждала бы отложенную.
        let defer = k > 0 && x.status == Status::Deferred && !hold && found.is_none_or(|p| p.status == Status::Open);
        let id = found.map(|p| p.id.clone());
        parts.push(Part { id, title, description, acceptance, label, unlinked, defer });
    }

    let own: HashSet<&str> = parts.iter().filter_map(|p| p.id.as_deref()).collect();
    let last = parts.last().and_then(|p| p.id.as_deref());
    let waiting: Vec<&Issue> = forest
        .issues()
        .filter(|w| !w.closed() && !own.contains(w.id.as_str()) && w.blockers().any(|b| b == id))
        .collect();
    let rewired = waiting.iter().filter(|w| w.blockers().any(|b| Some(b) == last)).map(|w| w.id.clone()).collect();
    let waiters = waiting.iter().map(|w| w.id.clone()).collect();

    let service = [MERGING_PREFIX, SPLITTING_PREFIX, SPLIT_KEPT_PREFIX, PART_PREFIX];
    let labels = x.labels.iter().filter(|l| !service.iter().any(|p| l.starts_with(p))).cloned().collect();
    Ok(Plan {
        keep: id.to_owned(),
        mark,
        hold,
        marked: old.is_some(),
        parts,
        waiters,
        rewired,
        parent: x.parent.clone(),
        priority: x.priority,
        issue_type: x.issue_type.clone(),
        notes: x.notes.clone(),
        labels,
    })
}

/// Текст с критериями только из `range`; счёт `index` — общий для описания и поля. Критерий — строка
/// «- [ ]» вместе со строками под ней с большим отступом; остальной текст достаётся каждой части.
fn only(text: &str, range: &std::ops::Range<usize>, index: &mut usize) -> String {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut out = String::new();
    // Отступ критерия, под которым идём, и оставлен ли он.
    let mut under: Option<(usize, bool)> = None;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("- [ ]") {
            under = Some((indent(line), range.contains(index)));
            *index += 1;
        } else if under.is_some_and(|(depth, _)| line.trim().is_empty() || indent(line) <= depth) {
            under = None;
        }
        if under.is_none_or(|(_, kept)| kept) {
            out.push_str(line);
        }
    }
    out
}

/// Пишет план и возвращает ID частей. Сначала прячется исходная, потом заводятся части — каждая сразу
/// ждёт предыдущую, поэтому очередь не возьмёт ни одну раньше времени. Критерии уходят из исходной
/// последней командой, вместе с меткой: до неё повтор видит весь прежний текст и доделывает
/// остальное, после неё доделывать нечего.
pub fn apply(tasks: &Door, checks: &Path, tree: &Path, plan: &Plan) -> Result<Vec<String>> {
    for c in accept::list(checks, tree, &plan.keep)? {
        ensure!(!c.changed(), "{}: проверка {} изменена после записи", plan.keep, c.name);
    }
    write(tasks, checks, tree, plan).context(words::split_half(&plan.keep))
}

fn write(tasks: &Door, checks: &Path, tree: &Path, plan: &Plan) -> Result<Vec<String>> {
    let keep = &plan.keep;
    if !plan.marked {
        if plan.hold {
            tasks.hide(keep, std::slice::from_ref(&plan.mark))?;
        } else {
            tasks.label(keep, &plan.mark)?;
        }
    }
    let mut ids = vec![keep.clone()];
    for part in plan.parts.iter().skip(1) {
        let previous = ids.last().map_or(keep.as_str(), String::as_str);
        let id = match &part.id {
            Some(id) => {
                if part.unlinked {
                    tasks.block(id, previous)?;
                }
                id.clone()
            }
            None => tasks.part(plan, part, previous)?,
        };
        if part.defer {
            tasks.defer(&id)?;
        }
        ids.push(id);
    }
    let last = ids.last().map_or(keep.as_str(), String::as_str);
    for waiter in &plan.waiters {
        if !plan.rewired.contains(waiter) {
            tasks.block(waiter, last)?;
        }
        tasks.unblock(waiter, keep)?;
    }
    accept::transfer(checks, tree, keep, last)?;
    accept::remove(checks, tree, keep, None)?;
    let first = plan.parts.first().context("нет частей")?;
    tasks.trim(keep, &first.description, &first.acceptance, plan.hold, &plan.mark)?;
    Ok(ids)
}

/// Части законченного деления по порядку. Метка с исходной снимается вместе с её лишними критериями, поэтому
/// одно отсутствие метки ничего не значит: деление могло и не начаться.
pub fn finished(forest: &Forest, id: &str) -> Option<Vec<String>> {
    let x = forest.get(id).filter(|x| !x.splitting() && rate::oversized(x).is_none())?;
    let own = format!("{PART_PREFIX}{id}:");
    let number = |l: &String| l.strip_prefix(&own)?.rsplit(':').next()?.parse::<usize>().ok();
    let mut parts: Vec<(usize, &str)> =
        forest.issues().filter_map(|p| Some((p.labels.iter().find_map(number)?, p.id.as_str()))).collect();
    parts.sort_unstable();
    let ids: Vec<String> =
        [x.id.as_str()].into_iter().chain(parts.iter().map(|(_, id)| *id)).map(str::to_owned).collect();
    (ids.len() > 1).then_some(ids)
}

/// Собирает недоделанное деление обратно: ждавшие снова ждут исходную, проверки у неё, заведённые части
/// закрыты как её дубли. Критерии исходная отдаёт последней командой `apply`, поэтому они ещё целы. Метка
/// деления снимается последней: оборванный возврат можно повторить. Без неё возвращать нечего.
pub fn undo(tasks: &Door, checks: &Path, tree: &Path, forest: &Forest, id: &str) -> Result<()> {
    let x = forest.get(id).ok_or_else(|| anyhow::anyhow!("нет задачи {id}"))?;
    let Some(mark) = x.labels.iter().find(|l| l.starts_with(SPLITTING_PREFIX)) else { return Ok(()) };
    let own = format!("{PART_PREFIX}{id}:{}:", mark.trim_start_matches(SPLITTING_PREFIX));
    let label = |p: &Issue| p.labels.iter().find(|l| l.starts_with(&own)).cloned();
    let parts: Vec<(&Issue, String)> = forest.issues().filter_map(|p| Some((p, label(p)?))).collect();
    let part = |id: &str| parts.iter().any(|(p, _)| p.id == id);
    for waiter in forest.issues().filter(|w| !w.closed() && !part(&w.id)) {
        let on: Vec<&str> = waiter.blockers().filter(|b| part(b)).collect();
        if !on.is_empty() && !waiter.blockers().any(|b| b == id) {
            tasks.block(&waiter.id, id)?;
        }
        for part in on {
            tasks.unblock(&waiter.id, part)?;
        }
    }
    for (part, label) in &parts {
        accept::transfer(checks, tree, &part.id, id)?;
        accept::remove(checks, tree, &part.id, None)?;
        if !part.closed() {
            tasks.duplicate(&part.id, id)?;
        }
        // По ней новое деление приняло бы закрытую часть за готовую, и её критерии пропали бы.
        tasks.unlabel(&part.id, label)?;
    }
    tasks.unhide(id, std::slice::from_ref(mark))
}
