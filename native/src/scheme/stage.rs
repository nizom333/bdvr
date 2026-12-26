//! «Схема» в движении: куда едет камера, где сейчас кубики и что под указателем.
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use super::camera::{slab, visible};
use super::place::{Camera, Cube, Key, Look, Point, Scene, Spot, inside};
use crate::parts::motion::{CUBE, CUBE_DOWN};

/// Сдвиг этажей за указателем, в точках экрана.
const LEAN: f32 = 6.;
/// Сколько едет картинка: за это время проходится две трети оставшегося пути.
const EASE: f32 = 0.075;
/// Насколько приподнимается кубик под указателем.
const RAISE: f32 = 9.;

/// Путь кубика со старого места на новое.
#[derive(Clone, Copy)]
struct Hop {
    from: Spot,
    to: Spot,
    start: Option<Instant>,
    /// Подъём над этажом: ждущий человека и тот, на кого навели.
    up: f32,
}

/// Доля пути и подъём в точках экрана: сначала вверх, потом к новому месту и вниз.
fn arc(t: f32) -> (f32, f32) {
    const WAY: [(f32, f32, f32); 4] = [(0., 0., 0.), (0.4, 0.52, 28.), (0.72, 0.93, 22.), (1., 1., 0.)];
    let t = CUBE.at(t);
    let next = WAY.iter().position(|w| w.0 >= t).unwrap_or(3).max(1);
    let (a, b) = (WAY[next - 1], WAY[next]);
    let share = (t - a.0) / (b.0 - a.0);
    (a.1 + (b.1 - a.1) * share, a.2 + (b.2 - a.2) * share)
}

impl Hop {
    fn at(&self, now: Instant) -> (Spot, f32) {
        let Some(start) = self.start else { return (self.to, 0.) };
        let (share, lift) = arc(now.saturating_duration_since(start).as_secs_f32() / CUBE_DOWN.as_secs_f32());
        let mix = |a: f32, b: f32| a + (b - a) * share;
        ((mix(self.from.0, self.to.0), mix(self.from.1, self.to.1), mix(self.from.2, self.to.2)), lift)
    }
}

#[derive(Clone)]
pub struct Stage {
    pub scene: Rc<Scene>,
    pub look: Look,
    pub goal: Look,
    pub hover: Option<String>,
    pub floor: Option<Key>,
    pub pointer: Option<Point>,
    lean: Point,
    hops: HashMap<String, Hop>,
    now: Instant,
}

impl Stage {
    pub fn new() -> Self {
        let scene = Rc::new(Scene { floors: Vec::new(), cubes: Vec::new(), crates: Vec::new() });
        let look = Look::default();
        Self {
            scene,
            look,
            goal: look,
            hover: None,
            floor: None,
            pointer: None,
            lean: (0., 0.),
            hops: HashMap::new(),
            now: Instant::now(),
        }
    }

    pub fn show(&mut self, scene: Scene) {
        self.hops.retain(|id, _| scene.cubes.iter().any(|c| c.id == *id));
        self.scene = Rc::new(scene);
    }

    /// Шаг движения; `false` — всё уже на местах, и новый кадр не нужен.
    pub fn step(&mut self, now: Instant, seconds: f32, size: Point, still: bool) -> bool {
        self.now = now;
        // Первый кадр ещё не знает размера.
        if !self.scene.floors.is_empty() && size.0 > 100. && size.1 > 100. {
            self.goal = visible(&self.scene.floors, size, self.goal);
        }
        let t = if still { 1. } else { 1. - (-seconds / EASE).exp() };
        let look = self.look.toward(self.goal, t);
        let lean = match self.pointer {
            Some(p) if !still => ((p.0 / size.0 - 0.5) * 2. * LEAN, (p.1 / size.1 - 0.5) * 2. * LEAN),
            _ => (0., 0.),
        };
        let mix = |a: f32, b: f32| if (b - a).abs() < 0.05 { b } else { a + (b - a) * t };
        let lean = (mix(self.lean.0, lean.0), mix(self.lean.1, lean.1));
        let mut moved = look != self.look || lean != self.lean;
        // Пришедший в уже показанную очередь кубик подпрыгивает на своём месте: видно, что он новый.
        let shown = !self.hops.is_empty();
        for cube in &self.scene.cubes {
            let up = cube.up + if self.hover.as_ref() == Some(&cube.id) { RAISE } else { 0. };
            let new = Hop { from: cube.at, to: cube.at, start: (shown && !still).then_some(now), up };
            let hop = self.hops.entry(cube.id.clone()).or_insert(new);
            if hop.to != cube.at {
                *hop = Hop { from: hop.at(now).0, to: cube.at, start: Some(now), up: hop.up };
                moved = true;
            }
            if hop.start.is_some_and(|s| still || now.saturating_duration_since(s) >= CUBE_DOWN) {
                hop.start = None;
                moved = true;
            }
            let next = mix(hop.up, up);
            moved |= next != hop.up || hop.start.is_some();
            hop.up = next;
        }
        (self.look, self.lean) = (look, lean);
        moved
    }

    /// Где кубик сейчас: место на этаже, подъём над ним и подъём пути в точках экрана.
    pub fn standing(&self, cube: &Cube) -> (Spot, f32, f32) {
        let Some(hop) = self.hops.get(&cube.id) else { return (cube.at, cube.up, 0.) };
        let (at, lift) = hop.at(self.now);
        (at, hop.up, lift)
    }

    pub fn camera(&self, size: Point) -> Camera {
        Camera::new(&self.scene.floors, size, self.look)
    }

    /// Камера этажа на высоте `z`: верхние ближе и сдвигаются за указателем сильнее.
    pub fn over(&self, camera: &Camera, z: f32) -> Camera {
        let top = self.scene.floors.first().map_or(1., |f| f.z.max(1.));
        let near = 0.15 + 0.85 * z / top;
        camera.shifted((self.lean.0 * near, self.lean.1 * near))
    }

    /// Грани кубика там, где он нарисован.
    pub fn faces(&self, camera: &Camera, cube: &Cube) -> [[Point; 4]; 3] {
        let (at, up, lift) = self.standing(cube);
        let camera = self.over(camera, at.2).shifted((0., -lift));
        camera.faces((at.0, at.1, at.2 + up), (cube.size, cube.size, cube.size))
    }

    /// Что под точкой схемы: ближний к зрителю кубик и этаж.
    pub fn find(&self, size: Point, p: Point) -> (Option<String>, Option<Key>) {
        if self.scene.floors.is_empty() {
            return (None, None);
        }
        let camera = self.camera(size);
        let hit = self
            .scene
            .cubes
            .iter()
            .filter(|c| self.faces(&camera, c).iter().any(|f| inside(p, f)))
            .max_by(|a, b| camera.depth(a.at).total_cmp(&camera.depth(b.at)));
        // Нижний в списке этаж нарисован поверх.
        let floor = self.scene.floors.iter().find(|f| inside(p, &slab(&self.over(&camera, f.z), f, 0., 0.)));
        (hit.map(|c| c.id.clone()), floor.map(|f| f.key))
    }
}
