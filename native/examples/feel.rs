//! Плавность без окна на экране: на данных макета нажимает задачи, меняет виды и размеры, проходит новые экраны и
//! печатает самое долгое рисование кадра, исчезал ли инспектор, прыгала ли середина и мигали ли новые окна.
//! Зовёт scripts/native-feel.sh.

#[path = "../tests/common/mod.rs"]
mod common;
#[path = "feel/windows.rs"]
mod windows;

use std::time::Duration;

use anyhow::{Result, ensure};
use bdvr_native::state::{Pane, Room};
use common::{Desk, Frame, Screen};

/// Норма кадра в сборке `--release`.
const LIMIT: Duration = Duration::from_millis(8);
const SIZES: [(u32, u32); 4] = [(720, 520), (1000, 700), (1440, 900), (2560, 1440)];

#[derive(Default)]
struct Seen {
    longest: Duration,
    place: String,
    frames: usize,
    clicks: usize,
    vanished: Vec<String>,
    jumped: Vec<String>,
    flickered: Vec<String>,
}

impl Seen {
    fn frame(&mut self, took: Duration, place: &str) {
        self.frames += 1;
        if took > self.longest {
            (self.longest, self.place) = (took, place.to_owned());
        }
    }

    /// `first` — кадр, с которым сравнивать: размер окна с тех пор не менялся.
    fn take(&mut self, frames: &[Frame], first: Frame, place: &str) {
        for frame in frames {
            self.frames += 1;
            if frame.took > self.longest {
                (self.longest, self.place) = (frame.took, place.to_owned());
            }
            let (was, is) = (first.layout, frame.layout);
            if (was.inspector > 0. || was.bar) && (is.inspector != was.inspector || is.bar != was.bar) {
                self.vanished.push(place.to_owned());
            }
            if frame.middle != first.middle {
                self.jumped.push(format!("{place}: {:?} вместо {:?}", frame.middle, first.middle));
            }
        }
    }
}

/// Новые экраны: на каждом — то, что на нём делают, а в «Сессии» ещё и поток вывода.
fn rooms(extent: (u32, u32), seen: &mut Seen) -> Result<()> {
    let listed = ["Digest", "Clean", "AutoWhen", "AutoFix", "AutoTime", "AutoLog", "Night", "Calm"];
    for name in ["Tasks", "NewTask", "Start", "Read", "SessionAsk"].into_iter().chain(listed) {
        let screen = Screen::read(name)?;
        let picked = screen.cards.keys().next().cloned().filter(|_| screen.starts.is_none());
        let room = match name {
            "Tasks" => Some(Room::Tasks),
            "NewTask" => Some(Room::Create),
            "Start" => Some(Room::Start),
            _ => None,
        };
        let mut desk = Desk::open(screen, false, extent)?;
        desk.activate()?;
        let state = desk.shared()?.state;
        desk.update(|cx| {
            state.update(cx, |state, cx| {
                if let Some(id) = picked {
                    state.pick(id);
                }
                if let Some(room) = room {
                    state.go_to(room);
                }
                cx.notify();
            })
        });
        desk.settle()?;
        // Экраны из данных открывают себя сами: туда и возвращаться после ухода на очередь.
        let room = room.or_else(|| Some(desk.update(|cx| state.read(cx).room())));
        match name {
            "Read" => desk.read()?,
            "SessionAsk" => {
                let stream = "i=0; while :; do i=$((i+1)); printf 'строка %s: тесты идут, всё по плану\\n' $i; sleep 0.004; done";
                desk.sit(common::tty::Script::new(stream), false)?;
                desk.until("поток в терминале", |desk| Ok(desk.screen()?.contains("по плану")))?;
            }
            _ => {}
        }
        // Первая стрелка в «Задачах» открывает инспектор рядом: середина уже у́же от этого и должна.
        if name == "Tasks" {
            desk.key("down")?;
        }
        // Дальше переход на экран кончен: место середины меняться не должно.
        desk.wait(600)?;
        desk.frames.clear();
        desk.wait(16)?;
        let first = *desk.frames.last().ok_or_else(|| anyhow::anyhow!("кадров нет"))?;
        for step in 0..60 {
            match name {
                "Tasks" | "Start" => {
                    desk.scroll((extent.0 as f32 / 2., extent.1 as f32 * 0.7), (0., -24.), false)?;
                    desk.key("down")?;
                }
                "NewTask" => desk.type_text("а")?,
                "Read" => desk.scroll((extent.0 as f32 * 0.6, extent.1 as f32 / 2.), (0., -24.), false)?,
                // Терминал пишет сам: ждём настоящие часы, чтобы вывод успел прийти.
                "SessionAsk" => std::thread::sleep(Duration::from_millis(8)),
                // «Итоги», «Уборка», «Автоматика», ночь и пустая очередь: листают и ходят по Tab.
                _ => {
                    desk.scroll((extent.0 as f32 / 2., extent.1 as f32 * 0.7), (0., -24.), false)?;
                    if step % 6 == 0 {
                        desk.key("tab")?;
                    }
                }
            }
            // «Задачи» досками и обратно.
            if name == "Tasks" && step == 30 {
                desk.boards()?;
            }
            desk.wait(16)?;
        }
        seen.take(&std::mem::take(&mut desk.frames), first, &format!("{extent:?}, {name}"));
        // Уход на очередь и обратно — кадры перехода тоже считаются.
        for room in [Room::Queue, room.unwrap_or(Room::Queue)] {
            desk.update(|cx| {
                state.update(cx, |state, cx| {
                    state.go_to(room);
                    cx.notify();
                })
            });
            for _ in 0..24 {
                desk.wait(16)?;
            }
        }
        for frame in std::mem::take(&mut desk.frames) {
            seen.frames += 1;
            if frame.took > seen.longest {
                (seen.longest, seen.place) = (frame.took, format!("{extent:?}, переход с {name}"));
            }
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let screen = Screen::read("Main")?;
    let ids: Vec<String> = screen.view.queue.iter().map(|r| r.id.clone()).collect();
    let mut desk = Desk::open(screen, false, (1440, 900))?;
    desk.activate()?;
    let mut seen = Seen::default();
    for extent in SIZES {
        desk.frames.clear();
        desk.resize(extent)?;
        // Само изменение размера: считается только время, место ещё новое.
        let resized = std::mem::take(&mut desk.frames);
        let first = *resized.last().ok_or_else(|| anyhow::anyhow!("кадров нет"))?;
        for frame in &resized {
            if frame.took > seen.longest {
                (seen.longest, seen.place) = (frame.took, format!("{extent:?}, новый размер"));
            }
        }
        for pane in [Pane::Scheme, Pane::Kanban, Pane::List, Pane::Scheme] {
            let place = format!("{extent:?}, {pane:?}");
            desk.open_pane(pane)?;
            for _ in 0..30 {
                desk.wait(16)?;
            }
            for id in &ids {
                let Some((x, y)) = desk.spot(id)? else { continue };
                if x < extent.0 as f32 && y < extent.1 as f32 {
                    desk.click(x, y)?;
                    desk.wait(16)?;
                    seen.clicks += 1;
                }
            }
            seen.take(&std::mem::take(&mut desk.frames), first, &place);
        }
    }
    for extent in SIZES {
        rooms(extent, &mut seen)?;
    }
    windows::pass(&mut seen)?;
    for extent in SIZES {
        windows::search(extent, &mut seen)?;
    }
    ensure!(seen.clicks > 0, "ни одна задача не нажалась");
    let yes = |found: &[String]| found.first().map_or_else(|| "нет".to_owned(), |f| format!("да, {f}"));
    println!("кадров {}, нажатий по задачам {}", seen.frames, seen.clicks);
    println!("самое долгое рисование кадра: {:.1} мс ({})", seen.longest.as_secs_f32() * 1000., seen.place);
    println!("инспектор или полоса исчезали: {}", yes(&seen.vanished));
    println!("середина прыгала: {}", yes(&seen.jumped));
    println!("новые окна мигали: {}", yes(&seen.flickered));
    let slow = !cfg!(debug_assertions) && seen.longest > LIMIT;
    ensure!(
        !slow && seen.vanished.is_empty() && seen.jumped.is_empty() && seen.flickered.is_empty(),
        "норма не выполнена"
    );
    Ok(())
}
