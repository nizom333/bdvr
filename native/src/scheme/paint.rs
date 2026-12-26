//! Рисование мира «Схемы»: этажи, пунктир пути, кубики и коробки. Надписи — в `signs.rs`.
use bdvr::view::StepName;
use gpui::{App, Hsla, Window};

use super::camera::{rounded, slab};
use super::digits;
use super::place::{Camera, Cube, DEEP, Floor, Key, Point, Spot, Tone, gates};
use super::stage::Stage;
use crate::parts::draw::{line, plate, shape};
use crate::parts::{Icon, paint_icon, step_icon};
use crate::theme::Theme;

const RAILS: [f32; 4] = [-66., -22., 22., 66.];
/// Черта остановки: маленький брусок поперёк дорожек.
const GATE: Spot = (8., 42., 30.);

/// Что выбрано и на что смотрят.
pub struct Shown<'a> {
    pub picked: Option<&'a str>,
    /// Шаг выбранной задачи.
    pub here: Option<StepName>,
    /// Перед какими шагами черта и на какой дорожке она в ветке задачи.
    pub stops: &'a [StepName],
    pub opened: Option<Key>,
}

fn mix(over: Hsla, under: Hsla, share: f32) -> Hsla {
    under.blend(over.opacity(share))
}

/// Цвет кубика и того, что на нём написано.
pub(crate) fn colors(c: &Theme, tone: Tone) -> (Hsla, Hsla) {
    let dark: Hsla = gpui::rgb(0x14161c).into();
    match tone {
        Tone::Agent => (c.blue, c.bluet),
        Tone::Program => (c.btn, c.btnt),
        Tone::You => (c.you, c.yout),
        Tone::Mine => (mix(c.you, c.win, 0.34), c.ink),
        Tone::Hold => (mix(c.blue, c.win, 0.36), c.ink),
        Tone::Wait => (mix(c.ink, c.win, 0.17), c.ink),
        Tone::Done => (mix(c.ink, c.win, 0.74), c.win),
        Tone::Far => (mix(c.ink, c.win, 0.40), dark),
        // Коробка у покупателей белая и в тёмной теме: стоит на тёмном этаже.
        Tone::Live => (gpui::white(), dark),
    }
}

fn closed(mut points: Vec<Point>) -> Vec<Point> {
    let start: Vec<Point> = points.iter().take(2).copied().collect();
    points.extend(start);
    points
}

pub fn world(stage: &Stage, camera: &Camera, c: &Theme, shown: &Shown, window: &mut Window, cx: &mut App) {
    for floor in stage.scene.floors.iter().rev() {
        ground(stage, &stage.over(camera, floor.z), floor, c, shown, window, cx);
    }
    // Путь выбранной задачи и той, на которую навели.
    let lit = stage.hover.as_deref().filter(|h| Some(*h) != shown.picked);
    for (id, alpha) in [(shown.picked, 0.62), (lit, 0.9)] {
        if let Some(cube) = stage.scene.cubes.iter().find(|x| Some(x.id.as_str()) == id) {
            route(stage, camera, cube, c.ink.opacity(alpha), window);
        }
    }
    solids(stage, camera, c, shown, window, cx);
}

fn ground(stage: &Stage, camera: &Camera, floor: &Floor, c: &Theme, shown: &Shown, window: &mut Window, cx: &mut App) {
    let live = floor.key == Key::Live;
    let (face, side) = if live { (mix(c.btn, c.floor, 0.89), c.live_edge) } else { (c.floor, c.edge) };
    for (grow, share) in [(14., 0.12), (9., 0.16), (4., 0.2)] {
        shape(window, &slab(camera, floor, grow, -40.), c.deep.opacity(c.deep.a * share));
    }
    for drop in [-10., -8., -6., -4., -2.] {
        shape(window, &slab(camera, floor, 0., drop), side);
    }
    let top = slab(camera, floor, 0., 0.);
    let hover = stage.floor == Some(floor.key) && stage.hover.is_none();
    shape(window, &top, if hover { mix(c.ink, face, 0.04) } else { face });
    let current = shown.here.is_some_and(|h| floor.pads.iter().any(|p| p.step == Some(h)));
    let (width, edge) = match () {
        () if shown.opened == Some(floor.key) => (2.5, c.ink),
        () if current => (1.5, c.ink.opacity(0.34)),
        () => (1., c.ink.opacity(0.05)),
    };
    line(window, &closed(top), width, edge, None);
    let k = camera.k;
    if floor.pads.len() > 1 {
        for pad in &floor.pads {
            let (from, to) = ((pad.x - pad.w / 2. + 3., -DEEP / 2. + 8.), (pad.x + pad.w / 2. - 3., DEEP / 2. - 8.));
            let here = pad.step.is_some() && pad.step == shown.here;
            let tint = if live { c.btnt.opacity(0.08) } else { c.ink.opacity(if here { 0.11 } else { 0.04 }) };
            shape(window, &rounded(camera, from, to, 7., floor.z), tint);
            let glyph = pad.step.map_or(Icon::Wait, step_icon);
            let ink = if live { mix(c.btnt, c.btn, 0.38) } else { mix(c.ink, c.win, 0.34) };
            let center = camera.project((pad.x, DEEP / 2. - 27., floor.z));
            let (x, y) = (camera.along((1., 0., 0.)), camera.along((0., 1., 0.)));
            paint_icon(window, glyph, center, x, y, ink, cx);
        }
    }
    let rails: &[f32] = if floor.key == Key::Task { &RAILS } else { &[0.] };
    for &y in rails {
        let p = |x: f32| camera.project((x, y, floor.z));
        let ends = [p(floor.x + 6.), p(floor.x + floor.w - 6.)];
        line(window, &ends, (1.4 * k).max(0.6), c.dim.opacity(0.4), Some([2. * k, 4. * k]));
    }
}

/// Пунктир от кубика по клеткам впереди; на другой этаж — дугой.
fn route(stage: &Stage, camera: &Camera, cube: &Cube, color: Hsla, window: &mut Window) {
    if cube.tone == Tone::Done {
        return;
    }
    let (at, ..) = stage.standing(cube);
    let dot = |p: Spot| stage.over(camera, p.2).project(p);
    let mut points = vec![dot(at)];
    let mut last = at;
    let pads = stage.scene.floors.iter().flat_map(|f| f.pads.iter().map(move |p| (p.x, f.z)));
    for (x, z) in pads.filter(|(x, _)| *x > cube.at.0 + 20.) {
        let next = (x, cube.at.1 * 0.5, z);
        if z == last.2 {
            points.push(dot(next));
        } else {
            let mid = ((last.0 + next.0) / 2., (last.1 + next.1) / 2., last.2 + 30.);
            let (a, b, m) = (dot(last), dot(next), dot(mid));
            points.extend((1..=12).map(|i| {
                let t = i as f32 / 12.;
                let bend = |a: f32, m: f32, b: f32| (1. - t).powi(2) * a + 2. * (1. - t) * t * m + t * t * b;
                (bend(a.0, m.0, b.0), bend(a.1, m.1, b.1))
            }));
        }
        last = next;
    }
    let mut over = 0.;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let long = (b.0 - a.0).hypot(b.1 - a.1);
        while over < long {
            let t = over / long;
            plate(window, (a.0 + (b.0 - a.0) * t - 1.3, a.1 + (b.1 - a.1) * t - 1.3), (2.6, 2.6), 1.3, color);
            over += 8.;
        }
        over -= long;
    }
}

/// Брусок на этаже; чем ближе к зрителю, тем позже рисуется.
struct Solid<'a> {
    camera: Camera,
    at: Spot,
    up: f32,
    lift: f32,
    size: Spot,
    tone: Tone,
    number: Option<&'a str>,
    epic: bool,
    picked: bool,
    ring: bool,
}

fn cube<'a>(stage: &Stage, camera: &Camera, x: &'a Cube, picked: Option<&str>) -> (f32, Solid<'a>) {
    let (at, up, lift) = stage.standing(x);
    let solid = Solid {
        camera: stage.over(camera, at.2),
        at,
        up,
        lift,
        size: (x.size, x.size, x.size),
        tone: x.tone,
        number: Some(x.number.as_str()),
        epic: false,
        picked: Some(x.id.as_str()) == picked,
        ring: matches!(x.tone, Tone::Agent | Tone::Program),
    };
    (solid.camera.depth(x.at), solid)
}

fn solids(stage: &Stage, camera: &Camera, c: &Theme, shown: &Shown, window: &mut Window, cx: &mut App) {
    let still = |at: Spot, size, tone, number, epic| {
        let camera = stage.over(camera, at.2);
        let solid = Solid { camera, at, up: 0., lift: 0., size, tone, number, epic, picked: false, ring: false };
        (camera.depth(at), solid)
    };
    let mut all: Vec<(f32, Solid)> = stage.scene.cubes.iter().map(|x| cube(stage, camera, x, shown.picked)).collect();
    for x in &stage.scene.crates {
        let (depth, solid) = still(x.at, x.size, x.tone, None, x.epic);
        all.push((depth, Solid { number: x.number.as_deref(), ..solid }));
    }
    // Забор стоит на дорожке выбранной задачи.
    let lane = stage.scene.cubes.iter().find(|x| Some(x.id.as_str()) == shown.picked).map_or(0., |x| x.at.1);
    for (_, floor, (x, _, z)) in gates(&stage.scene.floors, shown.stops) {
        let y = if floor == Key::Task { lane } else { 0. };
        all.push(still((x, y, z), GATE, Tone::You, None, false));
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, solid) in all {
        block(&solid, c, window, cx);
    }
}

fn block(s: &Solid, c: &Theme, window: &mut Window, cx: &mut App) {
    let camera = s.camera.shifted((0., -s.lift));
    let (w, d, h) = s.size;
    let foot = |grow: f32| {
        let (from, to) =
            ((s.at.0 - w / 2. - grow, s.at.1 - d / 2. - grow), (s.at.0 + w / 2. + grow, s.at.1 + d / 2. + grow));
        rounded(&camera, from, to, 8. + grow, s.at.2)
    };
    let (color, ink) = colors(c, s.tone);
    if s.picked {
        line(window, &closed(foot(2.)), 3.5 * camera.k.min(1.), c.ink, None);
    } else {
        shape(window, &foot(0.), c.deep);
        if s.ring {
            line(window, &closed(foot(1.)), 2.5 * camera.k.min(1.), color, None);
        }
    }
    let body = (s.at.0, s.at.1, s.at.2 + s.up);
    let [top, front, side] = camera.faces(body, s.size);
    shape(window, &side, mix(gpui::black(), color, 0.24));
    shape(window, &front, color);
    shape(window, &top, mix(gpui::white(), color, 0.15));
    let face = (body.0, body.1 + d / 2., body.2 + h / 2.);
    if s.epic {
        let glyph = |v: Point| (v.0 * 20. / 24., v.1 * 20. / 24.);
        let (x, y) = (glyph(camera.along((1., 0., 0.))), glyph(camera.along((0., 0., -1.))));
        paint_icon(window, Icon::Epic, camera.project(face), x, y, ink, cx);
    }
    // Номер лежит в плоскости передней грани; длинный — мельче.
    let Some(number) = s.number else { return };
    let (lines, wide) = digits::number(number);
    let unit = 17_f32.min((w - 4.) / (number.chars().count().max(1) as f32 * 0.62)) * 0.072;
    let on = |(x, y): Point| camera.project((face.0 + (x - wide / 2.) * unit, face.1, face.2 - (y - 5.) * unit));
    for stroke in lines {
        let stroke: Vec<Point> = stroke.into_iter().map(on).collect();
        line(window, &stroke, (unit * camera.k * 1.7).max(1.), ink, None);
    }
}
