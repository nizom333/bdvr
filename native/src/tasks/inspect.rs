//! Одна выбранная задача открывается в инспекторе: окну говорят, какая.
use gpui::Context;

use super::Tasks;

impl Tasks {
    /// Выбрана ровно одна — она.
    pub fn single(&self) -> Option<&str> {
        match self.picked.chosen.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }

    /// Выбор сменился: прежний отказ и имя группы — не о нём.
    pub(super) fn picked_anew(&mut self, cx: &mut Context<Self>) {
        (self.trouble, self.naming) = (None, None);
        let one = self.single().map(str::to_owned);
        self.shared.state.update(cx, |state, cx| {
            if let Some(id) = one {
                state.pick(id);
            }
            cx.notify();
        });
        cx.notify();
    }
}
