//! Схема веток: этажи, клетки и то, что на них стоит. Чистый расчёт, о рисовании ничего не знает.
//! Раскладка и числа — из `window/ui/scheme.ts`.
mod cubes;
mod stock;

use bdvr::view::{Row, State, StepName};

pub const CUBE: f32 = 36.;
pub const DEEP: f32 = 190.;
const DROP: f32 = 50.;

pub const YAW: f32 = 25.;
pub const PITCH: f32 = 57.;
/// Дальше правая грань кубика пропадает или камера смотрит вдоль этажей.
pub const YAWS: (f32, f32) = (-3., 59.);
pub const PITCHES: (f32, f32) = (30., 71.);
pub const ZOOMS: (f32, f32) = (0.6, 3.);

pub type Point = (f32, f32);
pub type Spot = (f32, f32, f32);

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
    /// Уже сделанное, ждёт выпуска.
    Far,
    /// То, что у покупателей.
    Live,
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
    /// Насколько приподнят над этажом.
    pub up: f32,
    pub size: f32,
    /// Подпись с названием; без неё — только номер на грани.
    pub label: bool,
}

/// Коробка: не задача очереди, а уже сделанное или вся очередь разом.
pub struct Crate {
    pub id: &'static str,
    pub floor: Key,
    pub at: Spot,
    pub size: Spot,
    pub tone: Tone,
    pub number: Option<String>,
    pub epic: bool,
}

pub struct Scene {
    pub floors: Vec<Floor>,
    pub cubes: Vec<Cube>,
    pub crates: Vec<Crate>,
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

pub use cubes::place;

/// Шаг, на котором задача сейчас.
pub fn here(row: &Row) -> Option<StepName> {
    row.steps.iter().find(|s| matches!(s.state, State::Now | State::You)).map(|s| s.name)
}

/// Где стоят черты остановок: перед клеткой шага, а перед первой клеткой этажа — на краю предыдущего.
pub fn gates(floors: &[Floor], stops: &[StepName]) -> Vec<(StepName, Key, Spot)> {
    let at = |step: &StepName| {
        let i = floors.iter().position(|f| f.pads.iter().any(|p| p.step == Some(*step)))?;
        let floor = &floors[i];
        let pad = floor.pads.iter().position(|p| p.step == Some(*step))?;
        let spot = match (pad, i.checked_sub(1)) {
            (0, Some(before)) => {
                let f = &floors[before];
                (f.key, (f.x + f.w - 4., 0., f.z))
            }
            _ => (floor.key, (floor.pads[pad].x - floor.pads[pad].w / 2., 0., floor.z)),
        };
        Some((*step, spot.0, spot.1))
    };
    stops.iter().filter_map(at).collect()
}

pub use super::camera::{Camera, Look, inside};

#[cfg(test)]
mod tests;
