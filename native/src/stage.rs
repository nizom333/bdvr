//! «Схема»: что на ней под указателем, куда она едет и как рисуется.
use std::collections::HashMap;
use std::rc::Rc;

use bdvr::view::StepName;
use gpui::{App, Hsla, Window};

use crate::digits;
use crate::draw::{line, plate, put, shape, text, tip};
use crate::scheme::{Camera, Cube, DEEP, Floor, Key, Look, Point, Scene, Spot, Tone, inside};
use crate::theme::Theme;
use crate::words;

/// Сдвиг этажей за указателем, в точках экрана.
const LEAN: f32 = 6.;
/// Сколько едет картинка: за это время проходится две трети оставшегося пути.
const EASE: f32 = 0.075;

#[derive(Clone)]
pub struct Stage {
    pub scene: Rc<Scene>,
    pub look: Look,
    pub goal: Look,
    pub hover: Option<String>,
    pub floor: Option<Key>,
    pub pointer: Option<Point>,
    lean: Point,
    /// Где кубик нарисован сейчас и насколько приподнят: новое место он проезжает, а не прыгает.
    spots: HashMap<String, (Spot, f32)>,
}

/// Что показать на «Схеме», кроме самих задач.
pub struct Shown<'a> {
    pub picked: Option<&'a str>,
    /// Шаг выбранной задачи.
    pub here: Option<StepName>,
    pub notes: &'a Notes,
}

impl Stage {
    pub fn new() -> Self {
        let scene = Rc::new(Scene { floors: Vec::new(), cubes: Vec::new() });
        let look = Look::default();
        Self { scene, look, goal: look, hover: None, floor: None, pointer: None, lean: (0., 0.), spots: HashMap::new() }
    }

    pub fn show(&mut self, scene: Scene) {
        self.spots.retain(|id, _| scene.cubes.iter().any(|c| c.id == *id));
        for cube in &scene.cubes {
            // Новый кубик падает на своё место сверху.
            self.spots.entry(cube.id.clone()).or_insert((cube.at, cube.up + 60.));
        }
        self.scene = Rc::new(scene);
    }

    /// Состояние кадра для рисования: сцена общая, копируются только места кубиков.
    pub fn frame(&self) -> Self {
        self.clone()
    }

    /// Шаг движения; `false` — всё уже на местах, и новый кадр не нужен.
    pub fn step(&mut self, seconds: f32, size: Point, still: bool) -> bool {
        let t = if still { 1. } else { 1. - (-seconds / EASE).exp() };
        let look = self.look.toward(self.goal, t);
        let lean = match self.pointer {
            Some(p) if !still => ((p.0 / size.0 - 0.5) * 2. * LEAN, (p.1 / size.1 - 0.5) * 2. * LEAN),
            _ => (0., 0.),
        };
        let mix = |a: f32, b: f32| if (b - a).abs() < 0.05 { b } else { a + (b - a) * t };
        let lean = (mix(self.lean.0, lean.0), mix(self.lean.1, lean.1));
        let mut moved = look != self.look || lean != self.lean;
        for cube in &self.scene.cubes {
            let up = cube.up + if self.hover.as_ref() == Some(&cube.id) { 9. } else { 0. };
            let Some(now) = self.spots.get_mut(&cube.id) else { continue };
            let ((x, y, z), old) = *now;
            let next = ((mix(x, cube.at.0), mix(y, cube.at.1), mix(z, cube.at.2)), mix(old, up));
            moved |= next != *now;
            *now = next;
        }
        (self.look, self.lean) = (look, lean);
        moved
    }

    /// Что под указателем: ближний к зрителю кубик, иначе этаж.
    pub fn find(&self, size: Point, p: Point) -> (Option<String>, Option<Key>) {
        if self.scene.floors.is_empty() {
            return (None, None);
        }
        let camera = Camera::new(&self.scene.floors, size, self.look);
        let mut hits: Vec<&Cube> =
            self.scene.cubes.iter().filter(|c| self.faces(&camera, c).iter().any(|f| inside(p, f))).collect();
        hits.sort_by(|a, b| camera.depth(a.at).total_cmp(&camera.depth(b.at)));
        let floor = self.scene.floors.iter().rev().find(|f| inside(p, &slab(&self.over(&camera, f.z), f, 0., 0.)));
        (hits.last().map(|c| c.id.clone()), floor.map(|f| f.key))
    }

    /// Камера этажа на высоте `z`: верхние ближе и сдвигаются за указателем сильнее.
    fn over(&self, camera: &Camera, z: f32) -> Camera {
        let top = self.scene.floors.first().map_or(1., |f| f.z.max(1.));
        let near = 0.15 + 0.85 * z / top;
        camera.shifted((self.lean.0 * near, self.lean.1 * near))
    }

    fn faces(&self, camera: &Camera, cube: &Cube) -> [[Point; 4]; 3] {
        let (at, up) = self.spots.get(&cube.id).copied().unwrap_or((cube.at, cube.up));
        self.over(camera, at.2).faces((at.0, at.1, at.2 + up), (cube.size, cube.size, cube.size))
    }

    pub fn paint(
        &self,
        (origin, size): (Point, Point),
        c: &Theme,
        Shown { picked, here, notes }: Shown,
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.scene.floors.is_empty() {
            return;
        }
        let camera = Camera::new(&self.scene.floors, size, self.look).shifted(origin);
        for floor in self.scene.floors.iter().rev() {
            self.floor(&self.over(&camera, floor.z), floor, c, here, window);
        }
        let chosen = self.scene.cubes.iter().find(|x| Some(x.id.as_str()) == picked);
        if let Some(cube) = chosen {
            self.route(&camera, cube, c, window);
        }
        let mut order: Vec<&Cube> = self.scene.cubes.iter().collect();
        order.sort_by(|a, b| camera.depth(a.at).total_cmp(&camera.depth(b.at)));
        for cube in order {
            self.cube(&camera, cube, c, Some(cube.id.as_str()) == picked, window);
        }
        for floor in &self.scene.floors {
            self.signs(&self.over(&camera, floor.z), floor, c, (here, notes), window, cx);
        }
        self.labels(&camera, (origin, size), c, picked, window, cx);
        self.tips(&camera, (origin, size), c, notes, window, cx);
    }

    fn floor(&self, camera: &Camera, floor: &Floor, c: &Theme, here: Option<StepName>, window: &mut Window) {
        let hover = self.floor == Some(floor.key) && self.hover.is_none();
        for (grow, alpha) in [(14., 0.02), (9., 0.03), (4., 0.04)] {
            shape(window, &slab(camera, floor, grow, -22.), gpui::black().opacity(alpha));
        }
        shape(window, &slab(camera, floor, 0., -7.), c.edge);
        shape(window, &slab(camera, floor, 0., 0.), if hover { c.floor.blend(c.agent.opacity(0.07)) } else { c.floor });
        let p = |x: f32, y: f32| camera.project((x, y, floor.z));
        for pad in &floor.pads {
            let (l, r) = (pad.x - pad.w / 2., pad.x + pad.w / 2.);
            if pad.step.is_some() && pad.step == here {
                shape(window, &[p(l + 3., -86.), p(r - 3., -86.), p(r - 3., 86.), p(l + 3., 86.)], c.wash);
            }
            if l > floor.x + 10. {
                line(window, &[p(l, -86.), p(l, 86.)], 1., c.line, None);
            }
        }
        for y in [-66., -22., 22., 66.] {
            line(window, &[p(floor.x + 10., y), p(floor.x + floor.w - 10., y)], 1., c.line, Some([3., 4.]));
        }
    }

    fn cube(&self, camera: &Camera, cube: &Cube, c: &Theme, picked: bool, window: &mut Window) {
        let (at, _) = self.spots.get(&cube.id).copied().unwrap_or((cube.at, cube.up));
        let under = self.over(camera, at.2);
        let half = cube.size / 2.;
        let foot = |grow: f32| {
            [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]
                .map(|(x, y): Point| under.project((at.0 + x * (half + grow), at.1 + y * (half + grow), at.2)))
        };
        shape(window, &foot(3.), gpui::black().opacity(0.10));
        if picked {
            let mut ring = foot(6.).to_vec();
            ring.push(ring[0]);
            ring.push(ring[1]);
            line(window, &ring, 2., c.text, None);
        }
        let (color, ink) = c.cube(cube.tone);
        let [top, front, side] = self.faces(camera, cube);
        let lit = |l: f32| Hsla { l: (color.l + l).clamp(0., 1.), ..color };
        shape(window, &side, lit(-0.10));
        shape(window, &front, color);
        shape(window, &top, lit(0.09));
        // Номер лежит в плоскости передней грани.
        let (lines, wide) = digits::number(&cube.number);
        let unit = (0.44 / 10_f32).min(0.76 / wide.max(1.));
        let on = |(x, y): Point| {
            let (u, v) = (0.5 + (x - wide / 2.) * unit, 0.5 + (y - 5.) * unit);
            let along = |a: Point, b: Point, t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            along(along(front[0], front[1], u), along(front[3], front[2], u), v)
        };
        for stroke in lines {
            let stroke: Vec<Point> = stroke.into_iter().map(on).collect();
            line(window, &stroke, (cube.size * camera.k * unit * 1.75).max(1.), ink, None);
        }
    }

    /// Пунктир от выбранной задачи по клеткам впереди.
    fn route(&self, camera: &Camera, cube: &Cube, c: &Theme, window: &mut Window) {
        if cube.tone == Tone::Done {
            return;
        }
        let ahead = self
            .scene
            .floors
            .iter()
            .flat_map(|f| f.pads.iter().map(move |p| (p.x, f.z)))
            .filter(|(x, _)| *x > cube.at.0 + 20.);
        let mut points = vec![self.over(camera, cube.at.2).project(cube.at)];
        points.extend(ahead.map(|(x, z)| self.over(camera, z).project((x, cube.at.1 * 0.5, z))));
        line(window, &points, 2.5, c.text.opacity(0.75), Some([2.5, 5.]));
    }

    fn signs(
        &self,
        camera: &Camera,
        floor: &Floor,
        c: &Theme,
        (here, notes): (Option<StepName>, &Notes),
        window: &mut Window,
        cx: &mut App,
    ) {
        let (name, note) = notes.of(floor.key);
        let (x, y) = camera.project((floor.x, DEEP / 2., floor.z));
        let title = text(window, name, 12.5, true, c.text);
        let below = text(window, note, 11.5, false, c.dim);
        put(&title, (x - 16. - f32::from(title.width()), y - 14.), 16., window, cx);
        // На мелкой схеме вторая строка налезла бы на соседний этаж.
        if camera.k > 0.5 {
            put(&below, (x - 16. - f32::from(below.width()), y + 1.), 16., window, cx);
        }
        if camera.k < 0.62 {
            return;
        }
        for pad in &floor.pads {
            if floor.pads.len() == 1 {
                continue;
            }
            let now = pad.step.is_some() && pad.step == here;
            let sign = text(window, words::step(pad.step), 11.5, now, if now { c.program_on } else { c.dim });
            let (x, y) = camera.project((pad.x, DEEP / 2., floor.z));
            let w = f32::from(sign.width());
            if now {
                plate(window, (x - w / 2. - 7., y + 8.), (w + 14., 19.), 6., c.program);
            }
            put(&sign, (x - w / 2., y + 9.5), 16., window, cx);
        }
    }

    /// Подписи идущих задач: каждая следующая встаёт выше, если место занято.
    fn labels(
        &self,
        camera: &Camera,
        (origin, size): (Point, Point),
        c: &Theme,
        picked: Option<&str>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut taken: Vec<(Point, Point)> = Vec::new();
        let wanted = |x: &&Cube| x.label || Some(x.id.as_str()) == picked;
        for cube in self.scene.cubes.iter().filter(wanted) {
            let [top, ..] = self.faces(camera, cube);
            let head = ((top[0].0 + top[2].0) / 2., (top[0].1 + top[2].1) / 2.);
            let mut title: String = cube.title.chars().take(34).collect();
            if title.len() < cube.title.len() {
                title.push('…');
            }
            let you = cube.tone == Tone::You;
            let words =
                text(window, format!("{}  {title}", cube.number), 12.5, you, if you { c.you_on } else { c.text });
            let (w, h) = (f32::from(words.width()) + 18., 25.);
            let x = (head.0 - w / 2.).clamp(origin.0 + 6., (origin.0 + size.0 - w - 6.).max(origin.0 + 6.));
            let mut y = head.1 - h - 16.;
            while y > origin.1 + 4.
                && taken.iter().any(|(a, b)| x < a.0 + b.0 && x + w > a.0 && y < a.1 + b.1 && y + h > a.1)
            {
                y -= 6.;
            }
            taken.push(((x - 3., y - 3.), (w + 6., h + 6.)));
            line(window, &[(head.0, y + h), head], 1.5, if you { c.you } else { c.dim }, None);
            window.paint_layer(|window| {
                plate(window, (x, y + 1.5), (w, h), 7., gpui::black().opacity(0.10));
                plate(window, (x, y), (w, h), 7., if you { c.you } else { c.raised });
                put(&words, (x + 9., y + 4.), 17., window, cx);
            });
        }
    }

    fn tips(&self, camera: &Camera, area: (Point, Point), c: &Theme, notes: &Notes, window: &mut Window, cx: &mut App) {
        if let Some(cube) = self.scene.cubes.iter().find(|x| Some(&x.id) == self.hover.as_ref()) {
            let [top, ..] = self.faces(camera, cube);
            let said = notes.tasks.get(&cube.id).cloned().unwrap_or_default();
            tip(window, cx, area, ((top[0].0 + top[2].0) / 2., top[1].1), &said, c.program, c.program_on);
        } else if let (Some(key), Some(p)) = (self.floor, self.pointer) {
            let on = self.scene.cubes.iter().filter(|x| x.floor == key).count();
            if on > 0 {
                let said = [notes.of(key).0, words::tasks(on)];
                tip(window, cx, area, (area.0.0 + p.0, area.0.1 + p.1), &said, c.program, c.program_on);
            }
        }
    }
}

/// Слова для схемы: названия этажей и что сказать о задаче под указателем.
pub struct Notes {
    pub floors: Vec<(Key, String, String)>,
    pub tasks: HashMap<String, Vec<String>>,
}

impl Notes {
    fn of(&self, key: Key) -> (String, String) {
        self.floors.iter().find(|f| f.0 == key).map(|f| (f.1.clone(), f.2.clone())).unwrap_or_default()
    }
}

/// Плита этажа со скруглёнными углами.
fn slab(camera: &Camera, floor: &Floor, grow: f32, drop: f32) -> Vec<Point> {
    let (r, l, t) = (14. + grow, floor.x - grow, -DEEP / 2. - grow);
    let (right, low) = (floor.x + floor.w + grow, DEEP / 2. + grow);
    let mut out = Vec::with_capacity(28);
    for (i, (x, y)) in
        [(right - r, t + r), (right - r, low - r), (l + r, low - r), (l + r, t + r)].into_iter().enumerate()
    {
        for step in 0..=6 {
            let a = (i as f32 * 90. - 90. + step as f32 * 15.).to_radians();
            out.push(camera.project((x + a.cos() * r, y + a.sin() * r, floor.z + drop)));
        }
    }
    out
}
