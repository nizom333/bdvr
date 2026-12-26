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

/// Куда смотрит человек: поворот, наклон, приближение и сдвиг в точках экрана.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub pan: Point,
}

impl Default for Look {
    fn default() -> Self {
        Self { yaw: YAW, pitch: PITCH, zoom: 1., pan: (0., 0.) }
    }
}

impl Look {
    pub fn turned(self, yaw: f32, pitch: f32) -> Self {
        Self {
            yaw: (self.yaw + yaw).clamp(YAWS.0, YAWS.1),
            pitch: (self.pitch + pitch).clamp(PITCHES.0, PITCHES.1),
            ..self
        }
    }

    /// Приближает к точке экрана: под указателем остаётся то же место.
    pub fn zoomed(self, by: f32, to: Point) -> Self {
        let zoom = (self.zoom * by).clamp(ZOOMS.0, ZOOMS.1);
        let k = zoom / self.zoom;
        Self { zoom, pan: (to.0 - (to.0 - self.pan.0) * k, to.1 - (to.1 - self.pan.1) * k), ..self }
    }

    pub fn moved(self, by: Point) -> Self {
        Self { pan: (self.pan.0 + by.0, self.pan.1 + by.1), ..self }
    }

    /// Долю пути `t` к цели; у самой цели — цель.
    pub fn toward(self, to: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| if (b - a).abs() < 0.002 { b } else { a + (b - a) * t };
        Self {
            yaw: mix(self.yaw, to.yaw),
            pitch: mix(self.pitch, to.pitch),
            zoom: mix(self.zoom, to.zoom),
            pan: (mix(self.pan.0, to.pan.0), mix(self.pan.1, to.pan.1)),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Camera {
    pub k: f32,
    o: Spot,
    c: Point,
    ca: f32,
    sa: f32,
    cb: f32,
    sb: f32,
}

impl Camera {
    /// При `Look::default` видна вся схема; слева место под названия веток, сверху под подписи.
    pub fn new(floors: &[Floor], (width, height): Point, look: Look) -> Self {
        let (a, b) = (look.pitch.to_radians(), look.yaw.to_radians());
        let left = floors.iter().map(|f| f.x).fold(f32::MAX, f32::min);
        let right = floors.iter().map(|f| f.x + f.w).fold(f32::MIN, f32::max);
        let top = floors.iter().map(|f| f.z).fold(0., f32::max);
        let mut at = Self {
            k: 1.,
            o: ((left + right) / 2., 0., top / 2.),
            c: (0., 0.),
            ca: a.cos(),
            sa: a.sin(),
            cb: b.cos(),
            sb: b.sin(),
        };
        let (mut l, mut r, mut t, mut low) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for f in floors {
            for x in [f.x, f.x + f.w] {
                for y in [-DEEP / 2., DEEP / 2.] {
                    let p = at.project((x, y, f.z));
                    (l, r, t, low) = (l.min(p.0), r.max(p.0), t.min(p.1), low.max(p.1));
                }
            }
        }
        let (pl, pr, pt, pb) = (if width < 560. { 104. } else { 136. }, 26., 66., 30.);
        let k = ((width - pl - pr) / (r - l)).min((height - pt - pb) / (low - t)).clamp(0.12, 1.7);
        let c = ((width + pl - pr) / 2. - k * (l + r) / 2., (height + pt - pb) / 2. - k * (t + low) / 2.);
        at.k = k * look.zoom;
        at.c = (c.0 * look.zoom + look.pan.0, c.1 * look.zoom + look.pan.1);
        at
    }

    pub fn shifted(self, by: Point) -> Self {
        Self { c: (self.c.0 + by.0, self.c.1 + by.1), ..self }
    }

    pub fn project(&self, (x, y, z): Spot) -> Point {
        let (x, y, z) = (x - self.o.0, y - self.o.1, z - self.o.2);
        (
            self.c.0 + self.k * (x * self.cb - y * self.sb),
            self.c.1 + self.k * ((x * self.sb + y * self.cb) * self.ca - z * self.sa),
        )
    }

    /// Чем больше, тем ближе к зрителю.
    pub fn depth(&self, (x, y, z): Spot) -> f32 {
        ((x - self.o.0) * self.sb + (y - self.o.1) * self.cb) * self.sa + z * self.ca
    }

    /// Видимые грани бруска: верх, перед, бок.
    pub fn faces(&self, (x, y, z): Spot, (w, d, h): Spot) -> [[Point; 4]; 3] {
        let p = |dx: f32, dy: f32, dz: f32| self.project((x + dx * w / 2., y + dy * d / 2., z + dz * h));
        [
            [p(-1., -1., 1.), p(1., -1., 1.), p(1., 1., 1.), p(-1., 1., 1.)],
            [p(-1., 1., 1.), p(1., 1., 1.), p(1., 1., 0.), p(-1., 1., 0.)],
            [p(1., 1., 1.), p(1., -1., 1.), p(1., -1., 0.), p(1., 1., 0.)],
        ]
    }
}

pub fn inside(p: Point, shape: &[Point]) -> bool {
    let mut odd = false;
    for (i, a) in shape.iter().enumerate() {
        let b = shape[(i + 1) % shape.len()];
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            odd = !odd;
        }
    }
    odd
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Floor> {
        use StepName::*;
        floors(&[Code, Check, Accept, Merge, Review, Run, Base, Release, Live], true, &[])
    }

    #[test]
    fn whole_scheme_fits_any_window() {
        for size in [(500., 280.), (812., 482.), (2200., 1100.)] {
            let camera = Camera::new(&all(), size, Look::default());
            for f in all() {
                let p = camera.project((f.x + f.w, DEEP / 2., f.z));
                assert!(p.0 <= size.0 && p.1 <= size.1 && p.0 >= 0. && p.1 >= 0., "{size:?} {p:?}");
            }
        }
    }

    #[test]
    fn zoom_keeps_the_place_under_the_pointer() {
        let (size, spot) = ((812., 482.), (120., 20., 100.));
        let before = Camera::new(&all(), size, Look::default()).project(spot);
        let after = Camera::new(&all(), size, Look::default().zoomed(1.8, before)).project(spot);
        assert!((before.0 - after.0).abs() < 0.01 && (before.1 - after.1).abs() < 0.01);
    }

    #[test]
    fn turning_stops_at_the_edges() {
        let look = Look::default().turned(900., -900.);
        assert_eq!((look.yaw, look.pitch), (YAWS.1, PITCHES.0));
    }
}
