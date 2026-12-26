//! Коробки: что ждёт выпуска, что у покупателей и вся очередь разом.
use bdvr::view::{StepName, View};

use super::{CUBE, Crate, Floor, Key, Point, Tone};

fn on(floors: &[Floor], key: Key, y: f32) -> Option<(Key, (f32, f32, f32))> {
    let floor = floors.iter().find(|f| f.key == key)?;
    Some((key, (floor.pads.first()?.x, y, floor.z)))
}

/// «+N» ждущих, которым не хватило мест.
pub(super) fn rest(floor: &Floor, (x, y): Point, number: Option<String>) -> Crate {
    let side = CUBE * 0.84;
    let size = (side, side, side);
    Crate { id: "waits:rest", floor: floor.key, at: (x, y, floor.z), size, tone: Tone::Far, number, epic: false }
}

/// `whole` — шаг всей очереди и ждёт ли она на нём человека.
pub(super) fn crates(floors: &[Floor], view: &View, whole: Option<(StepName, bool)>) -> Vec<Crate> {
    let mut out = Vec::new();
    let mut boxed = None;
    if let Some((step, you)) = whole {
        let found =
            floors.iter().enumerate().find_map(|(i, f)| Some((i, f.pads.iter().position(|p| p.step == Some(step))?)));
        if let Some((i, p)) = found {
            let (floor, pad) = (&floors[i], &floors[i].pads[p]);
            let size = if floor.key == Key::Release { (74., 74., 46.) } else { (54., 54., 40.) };
            // Ждёт человека перед шагом — стоит перед его чертой, как и кубик задачи.
            let (key, at) = match i.checked_sub(1).filter(|_| you && p == 0) {
                Some(before) => {
                    let f = &floors[before];
                    (f.key, (f.x + f.w - 4. - size.0 / 2. - 6., 0., f.z))
                }
                None if you => (floor.key, (pad.x - pad.w / 2., 0., floor.z)),
                None => (floor.key, (pad.x, 0., floor.z)),
            };
            let tone = if you { Tone::You } else { Tone::Program };
            boxed = Some(key);
            out.push(Crate { id: "box", floor: key, at, size, tone, number: None, epic: true });
        }
    }
    let epics = view.unreleased.iter().filter(|w| w.epic.is_some()).count();
    // Коробка — один эпик; остальные эпики и баги — числом.
    let more = epics.saturating_sub(1) + view.unreleased.iter().map(|w| w.bugs).sum::<usize>();
    let mut push = |id, spot: Option<(Key, _)>, size, tone, number, epic| {
        if let Some((floor, at)) = spot {
            out.push(Crate { id, floor, at, size, tone, number, epic });
        }
    };
    if epics > 0 {
        push("waits:epic", on(floors, Key::Base, -62.), (44., 44., 33.), Tone::Far, None, true);
    }
    if more > 0 {
        push("waits:more", on(floors, Key::Base, 62.), (32., 32., 32.), Tone::Far, Some(format!("+{more}")), false);
    }
    if let Some(version) = view.version.as_ref().filter(|_| boxed != Some(Key::Live)) {
        let number = Some(version.current.clone());
        push("version", on(floors, Key::Live, 0.), (74., 74., 46.), Tone::Live, number, false);
    }
    out
}
