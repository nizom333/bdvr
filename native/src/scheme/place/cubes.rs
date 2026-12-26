//! Кто где стоит: дорожки, колонки ждущих и кубик того, кто ждёт человека, перед чертой.
use std::collections::{HashMap, HashSet};

use bdvr::list::Mark;
use bdvr::view::{Row, State, StepName, View};

use super::{CUBE, Cube, Pad, Scene, Tone, floors, stock};

const LANES: usize = 4;
/// Дорожка задачи по её номеру в очереди: соседние не встают друг перед другом.
const ORDER: [usize; LANES] = [1, 3, 0, 2];
const OWN: [StepName; 4] = [StepName::Code, StepName::Check, StepName::Accept, StepName::Merge];
/// Ждущие, когда их больше двух, стоят через дорожку: на соседней передний кубик закрывает номер заднего.
const SPREAD: [usize; 2] = [3, 1];
/// Больше пяти мест ждущим не хватает: тогда четыре задачи и «+N».
const WAIT_ALL: usize = 5;
/// Кубики в колонках по четыре: у ждущих и сделанных они мельче и теснее.
const CALM: f32 = 34.;
const BUSY: f32 = 40.;
/// Подъём кубика того, кто ждёт человека.
const LIFT: f32 = 20.;

fn lane_y(lane: usize) -> f32 {
    (lane as f32 - 1.5) * 44.
}

fn tone(row: &Row) -> Tone {
    match row.mark {
        Mark::Done => Tone::Done,
        Mark::Yours => Tone::You,
        _ if row.paused.is_some() => Tone::Hold,
        Mark::Own => Tone::Mine,
        Mark::Works if row.program || row.step.unwrap_or(0) > 0 => Tone::Program,
        Mark::Works => Tone::Agent,
        _ => Tone::Wait,
    }
}

fn pad_of(row: &Row) -> Option<StepName> {
    row.step.map(|step| OWN.get(usize::from(step)).copied().unwrap_or(StepName::Merge))
}

fn calm(pad: Option<StepName>) -> bool {
    matches!(pad, None | Some(StepName::Merge))
}

/// Шаг всей очереди, на котором она сейчас: задачи тогда уже не по отдельности, а одной коробкой.
fn together(rows: &[Row]) -> Option<(StepName, bool)> {
    let whole = rows.first()?.steps.iter().filter(|s| !OWN.contains(&s.name));
    let now = whole.clone().find(|s| matches!(s.state, State::Now | State::You));
    let found = now.or_else(|| whole.clone().rfind(|s| s.state == State::Done))?;
    Some((found.name, found.state == State::You))
}

pub fn place(view: &View) -> Scene {
    let rows = &view.queue;
    let shared = view.road.branch.is_some();
    let steps: Vec<StepName> = rows.first().map(|r| r.steps.iter().map(|s| s.name).collect()).unwrap_or_default();
    if let Some(whole) = together(rows) {
        let floors = floors(&steps, shared, &[]);
        let crates = stock::crates(&floors, view, Some(whole));
        return Scene { floors, cubes: Vec::new(), crates };
    }
    // Ждущий человека виден всегда, остальные — по порядку очереди.
    let mut waiting: Vec<&Row> = rows.iter().filter(|r| pad_of(r).is_none()).collect();
    waiting.sort_by_key(|r| tone(r) != Tone::You);
    let folded: HashSet<&str> =
        waiting.iter().skip(WAIT_ALL - 1).filter(|_| waiting.len() > WAIT_ALL).map(|r| r.id.as_str()).collect();
    let spread = waiting.len() > SPREAD.len();
    let places = waiting.len() - folded.len() + usize::from(!folded.is_empty());
    let cols_waiting = places.div_ceil(SPREAD.len());
    let shown: Vec<&Row> = rows.iter().filter(|r| !folded.contains(r.id.as_str())).collect();
    let on = |pad| shown.iter().filter(|r| pad_of(r) == pad).count();
    let columns = |pad: Option<StepName>| {
        if pad.is_none() && spread { cols_waiting } else { on(pad).div_ceil(LANES) }
    };
    let mut pads: Vec<Option<StepName>> = shown.iter().map(|r| pad_of(r)).collect();
    pads.sort_by_key(|p| p.map(|s| s as u8));
    pads.dedup();
    let crowd: Vec<_> = pads
        .into_iter()
        .filter(|p| columns(*p) > 1)
        .map(|p| (p, columns(p) as f32 * if calm(p) { CALM } else { BUSY } + 14.))
        .collect();
    let floors = floors(&steps, shared, &crowd);
    let slots = slots(rows, &shown);
    let at = |step: Option<StepName>| {
        let found = floors.iter().enumerate().find_map(|(i, f)| Some((i, f.pads.iter().position(|p| p.step == step)?)));
        found.unwrap_or_default()
    };
    // Место `i`-го ждущего: колонка от ближней к клетке кода и дорожка.
    let seat = |pad: &Pad, i: usize| {
        let col = (i / SPREAD.len()) as f32;
        (pad.x + ((cols_waiting as f32 - 1.) / 2. - col) * CALM, lane_y(SPREAD[i % SPREAD.len()]))
    };
    let mut cubes = Vec::with_capacity(shown.len());
    for row in &shown {
        let step = pad_of(row);
        let (i, p) = at(step);
        let (Some(floor), Some(&slot)) = (floors.get(i), slots.get(row.id.as_str())) else { continue };
        let pad: &Pad = &floor.pads[p];
        let (col, cols) = ((slot / LANES) as f32, columns(step));
        let x = if calm(step) {
            pad.x + ((cols.max(2) as f32 - 1.) / 2. - col) * if cols > 2 { CALM } else { 38. }
        } else {
            pad.x + ((cols as f32 - 1.) / 2. - col) * BUSY
        };
        let sat = (step.is_none() && spread).then(|| waiting.iter().position(|w| w.id == row.id)).flatten();
        let (x, y) = sat.map_or((x, lane_y(slot % LANES)), |n| seat(pad, n));
        let tone = tone(row);
        let mut at = (x, y, floor.z);
        let mut key = floor.key;
        // Ждущий человека перед шагом стоит у его края: на клетку без него нельзя.
        if tone == Tone::You && row.step.is_some_and(|s| s > 0 && s < 4) && step.is_some_and(|s| row.stops.contains(&s))
        {
            match i.checked_sub(1).filter(|_| p == 0).and_then(|b| floors.get(b)) {
                Some(before) => (key, at) = (before.key, (before.x + before.w - 15., y, before.z)),
                None => at.0 = pad.x - pad.w / 2.,
            }
        }
        let scale = match (calm(step), cols > 2 && sat.is_none()) {
            (false, _) => 1.,
            (true, false) => 0.84,
            (true, true) => 0.75,
        };
        cubes.push(Cube {
            id: row.id.clone(),
            number: row.number.clone(),
            title: row.title.clone(),
            tone,
            floor: key,
            at,
            up: if tone == Tone::You { LIFT } else { 0. },
            size: CUBE * scale,
            label: matches!(row.mark, Mark::Works | Mark::Yours),
        });
    }
    let mut crates = stock::crates(&floors, view, None);
    if !folded.is_empty() {
        let (i, p) = at(None);
        if let Some(floor) = floors.get(i) {
            let (x, y) = seat(&floor.pads[p], places - 1);
            let number = Some(format!("+{}", folded.len()));
            crates.push(stock::rest(floor, (x, y), number));
        }
    }
    Scene { floors, cubes, crates }
}

/// Место каждого кубика в его клетке: дорожка и колонка одним номером.
fn slots<'a>(rows: &'a [Row], shown: &[&'a Row]) -> HashMap<&'a str, usize> {
    let yours = |row: &Row| tone(row) == Tone::You;
    let mut order = shown.to_vec();
    // Ждущие человека выбирают место первыми.
    order.sort_by_key(|r| !yours(r));
    let mut taken: HashMap<Option<u8>, HashSet<usize>> = HashMap::new();
    // Дорожки прямо перед ждущим человека: кубик там закрыл бы его.
    let mut shadow: HashMap<Option<u8>, HashSet<usize>> = HashMap::new();
    let mut slots = HashMap::new();
    for row in order {
        let step = pad_of(row);
        let used = taken.entry(step.map(|s| s as u8)).or_default();
        let dark = shadow.entry(step.map(|s| s as u8)).or_default();
        let room = shown.iter().filter(|r| pad_of(r) == step).count().div_ceil(LANES) * LANES;
        // Свой ряд у задачи один на всех шагах; занят — первое свободное место.
        let index = rows.iter().position(|r| r.id == row.id).unwrap_or(0);
        let own = if calm(step) { 0 } else { ORDER[index % LANES] };
        let free: Vec<usize> = std::iter::once(own).chain(0..room).filter(|s| !used.contains(s)).collect();
        let slot = free.iter().find(|s| !dark.contains(s)).or(free.first()).copied().unwrap_or(0);
        used.insert(slot);
        slots.insert(row.id.as_str(), slot);
        if yours(row) && slot % LANES < LANES - 1 {
            dark.extend((0..room / LANES).map(|col| col * LANES + slot % LANES + 1));
        }
    }
    slots
}
