//! Надписи на «Схеме»: названия этажей, знаки клеток и подписи кубиков.
use bdvr::view::StepName;
use gpui::{App, FontWeight, Hsla, ShapedLine, SharedString, TextRun, Window, font, px};

use super::labels::{Rect, Tag, Wall, keep, place_labels};
use super::notes::Notes;
use super::paint::Shown;
use super::place::{Camera, DEEP, Key, Point, Tone};
use super::stage::Stage;
use crate::parts::draw::{line, plate, put, text};
use crate::parts::{Icon, paint_icon};
use crate::theme::Theme;
use crate::words;

/// Что где нарисовано, в точках окна: по нему мышь находит подпись, а тесты — кубики.
#[derive(Default, Clone)]
pub struct Painted {
    pub cubes: Vec<(String, Rect)>,
    /// Подписи кубиков; у коробки всей очереди — `box`.
    pub labels: Vec<(String, Rect)>,
    pub floors: Vec<(Key, Point)>,
}

/// Высота подписи кубика.
const PILL: f32 = 23.;
const WIDEST: f32 = 236.;

/// Имя ветки git — моноширинным, название словами — обычным.
fn named(window: &Window, words: &str, code: bool, color: Hsla) -> ShapedLine {
    let words: SharedString = words.to_owned().into();
    let mut face = font(if code { "Menlo" } else { ".SystemUIFont" });
    face.weight = FontWeight::SEMIBOLD;
    let run =
        TextRun { len: words.len(), font: face, color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(words, px(11.5), &[run], None)
}

fn icon_at(window: &mut Window, icon: Icon, center: Point, size: f32, color: Hsla, cx: &App) {
    paint_icon(window, icon, center, (size / 24., 0.), (0., size / 24.), color, cx);
}

struct Sign {
    rect: Rect,
    rank: u8,
    draw: Draw,
}

enum Draw {
    Name { at: Point, title: Box<ShapedLine>, note: Option<Box<ShapedLine>>, icon: Icon },
    Step { at: Point, word: Box<ShapedLine>, back: Option<Hsla> },
}

fn signs(stage: &Stage, camera: &Camera, c: &Theme, notes: &Notes, shown: &Shown, window: &Window) -> Vec<Sign> {
    let mut out = Vec::new();
    for floor in &stage.scene.floors {
        let camera = stage.over(camera, floor.z);
        let at = camera.project((floor.x, DEEP / 2., floor.z));
        if let Some(words) = notes.floors.iter().find(|f| f.key == floor.key) {
            // Ветка задачи называется по выбранной.
            // Очередь одной коробкой ветками задач уже не занята: этаж зовётся словами.
            let own = shown
                .picked
                .filter(|id| floor.key == Key::Task && !stage.scene.cubes.is_empty() && notes.tasks.contains_key(*id));
            let title = named(window, own.unwrap_or(&words.title), own.is_some() || words.code, c.ink);
            let note = (camera.k >= 0.56).then(|| text(window, words.note.clone(), 11.5, false, c.dim));
            let note_width = note.as_ref().map_or(0., |n| f32::from(n.width()));
            let w = (f32::from(title.width()) + 17.).max(note_width) + 12.;
            let h = if note.is_some() { 34. } else { 19. };
            let rect = Rect::new(at.0 - 18. - w, at.1 - 9., w, h);
            out.push(Sign {
                rect,
                rank: 0,
                draw: Draw::Name { at, title: Box::new(title), note: note.map(Box::new), icon: words.icon },
            });
        }
        if floor.pads.len() == 1 {
            continue;
        }
        for pad in &floor.pads {
            if matches!(pad.step, Some(StepName::Base | StepName::Release | StepName::Live)) {
                continue;
            }
            let now = pad.step.is_some() && pad.step == shown.here;
            if camera.k < 0.65 && !now {
                continue;
            }
            let mut said = words::step(pad.step).to_owned();
            match pad.step {
                None if notes.waits > 0 => said = format!("{said} {}", notes.waits),
                Some(StepName::Merge) if notes.merged.0 > 0 => {
                    said = format!("{said} {} из {}", notes.merged.0, notes.merged.1);
                }
                _ => {}
            }
            let tone = stage.scene.cubes.iter().find(|x| Some(x.id.as_str()) == shown.picked).map(|x| x.tone);
            let (back, ink) = match tone {
                _ if !now => (None, c.dim),
                Some(Tone::You) => (Some(c.you), c.yout),
                Some(Tone::Agent) => (Some(c.blue), c.bluet),
                _ => (Some(c.btn), c.btnt),
            };
            let word = text(window, said, 11.5, false, ink);
            let at = camera.project((pad.x, DEEP / 2., floor.z));
            let w = f32::from(word.width()) + 12.;
            let (dx, dy) = if now { (0., 0.) } else { (5., 4.) };
            let rect = Rect::new(at.0 - w / 2. + dx, at.1 + 5. + dy, w - 2. * dx, 19. - 2. * dy);
            let rank = match pad.step {
                _ if now => 1,
                None => 2,
                Some(StepName::Merge) => 3,
                _ => 4,
            };
            out.push(Sign { rect, rank, draw: Draw::Step { at, word: Box::new(word), back } });
        }
    }
    out.sort_by_key(|s| s.rank);
    out
}

struct Label {
    id: String,
    number: Option<ShapedLine>,
    words: ShapedLine,
    icon: Option<Icon>,
    back: Hsla,
    ink: Hsla,
    tag: Tag,
}

fn pill(
    window: &Window,
    id: &str,
    number: Option<&str>,
    title: &str,
    icon: Option<Icon>,
    (head, you): (Point, bool),
    (back, ink): (Hsla, Hsla),
) -> Label {
    let number = number.map(|n| text(window, n.to_owned(), 12., true, ink));
    let fixed = 16. + icon.map_or(0., |_| 18.) + number.as_ref().map_or(0., |n| f32::from(n.width()) + 5.);
    let mut words = text(window, title.to_owned(), 12., false, ink);
    let mut short: Vec<char> = title.chars().collect();
    while fixed + f32::from(words.width()) > WIDEST && short.pop().is_some() {
        words = text(window, short.iter().collect::<String>() + "…", 12., false, ink);
    }
    let w = fixed + f32::from(words.width());
    let tag = Tag { id: id.to_owned(), head, w, h: PILL, first: you };
    Label { id: id.to_owned(), number, words, icon, back, ink, tag }
}

pub fn write(
    stage: &Stage,
    // Где схема в окне, её размер и что лежит поверх.
    (origin, size, over): (Point, Point, &[Rect]),
    c: &Theme,
    notes: &Notes,
    shown: &Shown,
    window: &mut Window,
    cx: &mut App,
) -> Painted {
    // Расстановка считается в точках схемы, а рисуется в точках окна.
    let camera = stage.camera(size);
    let mut painted = Painted::default();
    let mut walls: Vec<Wall> = over.iter().map(|&rect| Wall { rect, owner: None, hard: true }).collect();

    let signs = signs(stage, &camera, c, notes, shown, window);
    let kept = keep(&signs.iter().map(|s| s.rect).collect::<Vec<_>>());
    for (sign, _) in signs.into_iter().zip(kept).filter(|(_, kept)| *kept) {
        walls.push(Wall { rect: sign.rect, owner: None, hard: true });
        let on = |p: Point| (origin.0 + p.0, origin.1 + p.1);
        match sign.draw {
            Draw::Name { at, title, note, icon } => {
                let (right, y) = on((at.0 - 24., at.1 - 7.));
                let x = right - f32::from(title.width());
                put(&title, (x, y), 15., window, cx);
                icon_at(window, icon, (x - 10.5, y + 7.5), 13., c.ink, cx);
                if let Some(note) = note {
                    put(&note, (right - f32::from(note.width()), y + 15.), 15., window, cx);
                }
            }
            Draw::Step { at, word, back } => {
                let w = f32::from(word.width()) + 12.;
                let (x, y) = on((at.0 - w / 2., at.1 + 11.));
                if let Some(back) = back {
                    plate(window, (x, y), (w, 19.), 6., back);
                }
                put(&word, (x + 6., y + 2.), 15., window, cx);
            }
        }
    }

    let mut labels = Vec::new();
    for cube in &stage.scene.cubes {
        let (at, up, lift) = stage.standing(cube);
        let camera = stage.over(&camera, at.2).shifted((0., -lift));
        let middle = camera.project((at.0, at.1, at.2 + up + cube.size / 2.));
        let half = cube.size * 1.2 * camera.k / 2.;
        let rect = Rect::new(middle.0 - half, middle.1 - half * 0.7, half * 2., half * 1.7);
        walls.push(Wall { rect, owner: Some(cube.id.clone()), hard: cube.tone == Tone::You });
        painted.cubes.push((cube.id.clone(), rect.shifted(origin)));
        let picked = Some(cube.id.as_str()) == shown.picked;
        if cube.label || picked {
            let you = cube.tone == Tone::You;
            let icon = you.then(|| if notes.asks.contains(&cube.id) { Icon::Ask } else { Icon::Stop });
            let colors = match () {
                () if you => (c.you, c.yout),
                () if picked => (c.btn, c.btnt),
                () => (c.pop, c.ink),
            };
            let head = camera.project((at.0, at.1, at.2 + up + cube.size));
            labels.push(pill(window, &cube.id, Some(&cube.number), &cube.title, icon, (head, you), colors));
        }
    }
    for x in &stage.scene.crates {
        let camera = stage.over(&camera, x.at.2);
        let middle = camera.project((x.at.0, x.at.1, x.at.2 + x.size.2 / 2.));
        let half = x.size.0 * 1.2 * camera.k / 2.;
        let rect = Rect::new(middle.0 - half, middle.1 - half * 0.7, half * 2., half * 1.7);
        walls.push(Wall { rect, owner: Some(x.id.to_owned()), hard: false });
        if x.id == "box" {
            let you = x.tone == Tone::You;
            let colors = if you { (c.you, c.yout) } else { (c.pop, c.ink) };
            let head = camera.project((x.at.0, x.at.1, x.at.2 + x.size.2));
            let icon = Some(if you { Icon::Stop } else { Icon::Epic });
            labels.push(pill(window, x.id, None, &notes.whole, icon, (head, you), colors));
        }
    }
    for floor in &stage.scene.floors {
        let p = stage.over(&camera, floor.z).project((floor.x + floor.w / 2., 0., floor.z));
        painted.floors.push((floor.key, (origin.0 + p.0, origin.1 + p.1)));
    }

    let tags: Vec<Tag> = labels.iter().map(|l| Tag { id: l.id.clone(), ..l.tag }).collect();
    let places = place_labels(&tags, &walls, size.0);
    let mut placed: Vec<(Label, (f32, f32))> =
        labels.into_iter().zip(places).filter_map(|(l, at)| Some((l, at?))).collect();
    // Чужая ножка проходит позади подписи, которая зовёт человека.
    placed.sort_by_key(|(l, _)| l.tag.first);
    for (label, (up, dx)) in placed {
        let head = (origin.0 + label.tag.head.0, origin.1 + label.tag.head.1);
        let (x, y) = (head.0 + dx - label.tag.w / 2., head.1 - up - PILL);
        painted.labels.push((label.id.clone(), Rect::new(x, y, label.tag.w, PILL)));
        let (width, stem) = if label.tag.first { (2., c.you) } else { (1., c.ink.opacity(0.5)) };
        line(window, &[(head.0, head.1 - up), head], width, stem, None);
        plate(window, (x, y + 1.), (label.tag.w, PILL), 7., c.deep);
        plate(window, (x, y), (label.tag.w, PILL), 7., label.back);
        let mut at = x + 7.;
        if let Some(icon) = label.icon {
            icon_at(window, icon, (at + 6.5, y + PILL / 2.), 13., label.ink, cx);
            at += 18.;
        }
        if let Some(number) = &label.number {
            put(number, (at, y + 4.), 15., window, cx);
            at += f32::from(number.width()) + 5.;
        }
        put(&label.words, (at, y + 4.), 15., window, cx);
    }
    painted
}
