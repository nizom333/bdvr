//! Общие части, из которых собраны экраны. Часть окна берёт их через `Shared`.
mod badge;
mod button;
pub(crate) mod drag;
pub mod draw;
mod flow;
mod icon;
pub mod input;
pub mod menu;
pub mod motion;
mod own;
mod places;
pub mod popup;
mod progress;
mod raise;
mod reach;
pub mod scroll;
pub(crate) mod slot;
mod step;
mod switch;
pub mod tip;

use bdvr::list::Mark;
use bdvr::view::Row;
use gpui::{App, Context, Entity, FocusHandle, Keystroke, Render, Window};

pub use badge::badge;
pub use button::Button;
pub use flow::{Card, Flow};
pub use icon::{Icon, icon, paint_icon};
pub use input::{Input, Typed};
pub use menu::{Choice, Item, Menu, menu};
pub use motion::Motion;
#[cfg(target_os = "macos")]
pub(crate) use own::Worn;
pub use own::{Own, own, wear};
pub use places::{Places, Spot};
pub use popup::{Place, Popups};
pub use progress::{progress, segments, shares};
pub use raise::{front_by, raise};
pub use reach::{FIELD, PRESSABLE, named, reach};
pub use scroll::Scroll;
pub use step::{StepTile, step_icon};
pub use switch::{Segmented, Switch};
pub use tip::Tip;

use crate::scheme::Tone;
use crate::state::State;
use crate::theme::Theme;

/// Общее у всех частей окна: состояние, одна подсказка, стопка всплывающего, движение и тема.
#[derive(Clone)]
pub struct Shared {
    pub state: Entity<State>,
    pub tip: Entity<Tip>,
    pub popups: Entity<Popups>,
    pub motion: Motion,
    /// Где нарисованы задачи и переезд между видами.
    pub flow: Flow,
    pub places: Places,
    /// Тема вместо системной — для снимков.
    pub dark: Option<bool>,
}

impl Shared {
    pub fn new(state: State, dark: Option<bool>, cx: &mut App) -> Self {
        let motion = Motion::default();
        let state = gpui::AppContext::new(cx, |_| state);
        let tip = gpui::AppContext::new(cx, |_| Tip::new(dark));
        let popups = gpui::AppContext::new(cx, |_| Popups::new(dark, motion.clone()));
        Self { state, tip, popups, motion, flow: Flow::default(), places: Places::default(), dark }
    }

    pub fn theme(&self, window: &Window) -> Theme {
        theme(self.dark, window)
    }

    /// Кому клавиши, когда то, где был курсор, пропало: верхнему открытому поверх окна, а без него —
    /// самому окну `window`. Иначе они действовали бы на закрытое листом.
    pub fn keys_to(&self, window: &FocusHandle, cx: &App) -> FocusHandle {
        self.popups.read(cx).keys().unwrap_or_else(|| window.clone())
    }
}

pub fn theme(dark: Option<bool>, window: &Window) -> Theme {
    dark.or(own().dark).map_or_else(|| Theme::of(window.appearance()), Theme::new)
}

/// Часть окна. Клавиши окна получают все части, каждая берёт свои.
pub trait Part: Render + Sized {
    fn key(&mut self, _key: &Keystroke, _cx: &mut Context<Self>) {}
    /// Клавишу отпустили.
    fn released(&mut self, _key: &Keystroke, _cx: &mut Context<Self>) {}
}

/// Цвет задачи по тому, что с ней.
pub fn tone_of(row: &Row) -> Tone {
    match row.mark {
        Mark::Done => Tone::Done,
        Mark::Yours | Mark::Own => Tone::You,
        Mark::Works if row.program => Tone::Program,
        Mark::Works => Tone::Agent,
        _ => Tone::Wait,
    }
}
