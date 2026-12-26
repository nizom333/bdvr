//! Схема веток: этажи, места кубиков и камера. Чистый расчёт, о рисовании ничего не знает.
//! Раскладка и числа — из `window/ui/scheme.ts`.
use std::collections::{BTreeMap, HashSet};

use bdvr::list::Mark;
use bdvr::view::{Row, State, StepName};

pub const CUBE: f32 = 36.;
pub const DEEP: f32 = 190.;
const DROP: f32 = 50.;
const LANES: usize = 4;
/// Дорожка задачи по её номеру в очереди: соседние не встают друг перед другом.
const ORDER: [usize; LANES] = [1, 3, 0, 2];
const OWN: [StepName; 4] = [StepName::Code, StepName::Check, StepName::Accept, StepName::Merge];

pub const YAW: f32 = 25.;
pub const PITCH: f32 = 57.;
/// Дальше правая грань кубика пропадает или камера смотрит вдоль этажей.
pub const YAWS: (f32, f32) = (-3., 59.);
pub const PITCHES: (f32, f32) = (30., 71.);
pub const ZOOMS: (f32, f32) = (0.6, 4.);

pub type Point = (f32, f32);
pub type Spot = (f32, f32, f32);

fn lane_y(lane: usize) -> f32 {
    (lane as f32 - 1.5) * 44.
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    Task,
    Epic,
    Base,
    Release,
    Live,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Agent,
    Program,
    You,
    Mine,
    Hold,
    Wait,
    Done,
}

/// Клетка этажа; без шага — место ещё не начатых.
pub struct Pad {
    pub step: Option<StepName>,
    pub x: f32,
    pub w: f32,
}

pub struct Floor {
    pub key: Key,
    pub pads: Vec<Pad>,
    pub x: f32,
    pub w: f32,
    pub z: f32,
}

pub struct Cube {
    pub id: String,
    pub number: String,
    pub title: String,
    pub tone: Tone,
    pub floor: Key,
    pub at: Spot,
    pub up: f32,
    pub size: f32,
    /// Подпись с названием; без неё — только номер на грани.
    pub label: bool,
}

pub struct Scene {
    pub floors: Vec<Floor>,
    pub cubes: Vec<Cube>,
}

fn branch(step: StepName, shared: bool) -> Key {
    match step {
        StepName::Code | StepName::Check | StepName::Accept => Key::Task,
        StepName::Merge if !shared => Key::Base,
        StepName::Merge | StepName::Review | StepName::Run => Key::Epic,
        StepName::Base => Key::Base,
        StepName::Release => Key::Release,
        StepName::Live => Key::Live,
    }
}

fn floors(steps: &[StepName], shared: bool, crowd: &[(Option<StepName>, f32)]) -> Vec<Floor> {
    let mut groups: Vec<(Key, Vec<Option<StepName>>)> = Vec::new();
    for &step in steps {
        let key = branch(step, shared);
        if groups.last().is_none_or(|g| g.0 != key) {
            groups.push((key, if key == Key::Task { vec![None] } else { Vec::new() }));
        }
        if let Some(last) = groups.last_mut() {
            last.1.push(Some(step));
        }
    }
    let (count, mut x) = (groups.len(), 0.);
    let build = |(i, (key, cells)): (usize, (Key, Vec<Option<StepName>>))| {
        let one = cells.len() == 1;
        let mut w = 9.;
        let pads = cells
            .into_iter()
            .map(|step| {
                let base = match step {
                    _ if one => 96.,
                    None => 86.,
                    Some(StepName::Merge) => 90.,
                    Some(_) => 74.,
                };
                let wide = crowd.iter().find(|c| c.0 == step).map_or(0., |c| c.1).max(base);
                w += wide;
                Pad { step, x: x + w - wide / 2., w: wide }
            })
            .collect();
        w += if i + 1 < count && !one { 24. } else { 9. };
        let floor = Floor { key, pads, x, w, z: (count - 1 - i) as f32 * DROP };
        x += w + 14.;
        floor
    };
    groups.into_iter().enumerate().map(build).collect()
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

pub fn place(rows: &[Row], shared: bool) -> Scene {
    let steps: Vec<StepName> = rows.first().map(|r| r.steps.iter().map(|s| s.name).collect()).unwrap_or_default();
    let mut groups: BTreeMap<u8, (Option<StepName>, Vec<&Row>)> = BTreeMap::new();
    for row in rows {
        groups.entry(row.step.map_or(0, |s| s.min(3) + 1)).or_insert_with(|| (pad_of(row), Vec::new())).1.push(row);
    }
    // Ждущие и сделанные стоят теснее: их только считают.
    let calm = |pad: Option<StepName>| matches!(pad, None | Some(StepName::Merge));
    let pitch = |pad| if calm(pad) { 38. } else { 42. };
    let crowd: Vec<_> = groups
        .values()
        .filter(|(_, rows)| rows.len() > LANES)
        .map(|(pad, rows)| (*pad, rows.len().div_ceil(LANES) as f32 * pitch(*pad) + 14.))
        .collect();
    let floors = floors(&steps, shared, &crowd);
    let mut cubes = Vec::with_capacity(rows.len());
    for (step, group) in groups.values() {
        let Some((floor, pad)) = floors.iter().find_map(|f| Some((f, f.pads.iter().find(|p| p.step == *step)?))) else {
            continue;
        };
        let cols = group.len().div_ceil(LANES);
        let mut taken = HashSet::new();
        for (i, row) in group.iter().enumerate() {
            let own = if calm(*step) || cols > 1 { i } else { ORDER[index(rows, row) % LANES] };
            let slot = std::iter::once(own).chain(0..).find(|s| !taken.contains(s)).unwrap_or(i);
            taken.insert(slot);
            let col = (slot / LANES) as f32;
            let x = pad.x + ((cols as f32 - 1.) / 2. - col) * pitch(*step);
            let tone = tone(row);
            cubes.push(Cube {
                id: row.id.clone(),
                number: row.number.clone(),
                title: row.title.clone(),
                tone,
                floor: floor.key,
                at: (x, lane_y(slot % LANES), floor.z),
                up: if tone == Tone::You { 20. } else { 0. },
                size: if calm(*step) { CUBE * 0.72 } else { CUBE },
                label: matches!(row.mark, Mark::Works | Mark::Yours),
            });
        }
    }
    Scene { floors, cubes }
}

fn index(rows: &[Row], row: &Row) -> usize {
    rows.iter().position(|r| r.id == row.id).unwrap_or(0)
}

/// Шаг, на котором задача сейчас.
pub fn here(row: &Row) -> Option<StepName> {
    row.steps.iter().find(|s| matches!(s.state, State::Now | State::You)).map(|s| s.name)
}

pub use super::camera::{Camera, Look, inside};

#[cfg(test)]
mod tests;
