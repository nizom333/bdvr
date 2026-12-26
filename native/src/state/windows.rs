//! Отдельные окна: о чём они спрашивают состояние и чем их состояние отличается.
use std::sync::Arc;

use bdvr::view::Card;
use gpui::{ClickEvent, Context, EventEmitter};
use jiff::Timestamp;

use super::State;
use crate::popped::{Kind, Popout};
use crate::session::Source;

impl EventEmitter<Popout> for State {}

impl State {
    /// Задачу не из очереди отдельным окном не показать: о ней нет карточки.
    pub fn queued(&self, id: &str) -> bool {
        self.real().is_some_and(|v| v.queue.iter().any(|r| r.id == id))
    }

    /// Просит отдельное окно задачи или её сессии.
    pub fn popout(&mut self, id: &str, kind: Kind, cx: &mut Context<Self>) {
        if self.queued(id) {
            cx.emit(Popout(id.to_owned(), kind));
        }
    }

    /// Щелчок по задаче: второй подряд открывает её окно.
    pub(crate) fn clicked(&mut self, id: &str, click: &ClickEvent, cx: &mut Context<Self>) {
        if click.click_count() == 2 {
            self.popout(id, Kind::Task, cx);
        }
    }

    /// Состояние отдельного окна: выбрана эта задача, что бы ни стало с очередью.
    pub(crate) fn pin(&mut self, id: String) {
        self.pinned = true;
        self.look(id);
    }

    /// Терминалы вместо `claude attach` проекта — у тестов и снимков.
    pub fn terminals_by(&mut self, source: Arc<dyn Source>) {
        self.terminals = Some(source);
    }

    pub(crate) fn terminals_given(&self) -> Option<Arc<dyn Source>> {
        self.terminals.clone()
    }

    /// Откуда брать терминал сессии.
    pub(crate) fn terminals(&self) -> Option<Arc<dyn Source>> {
        self.terminals_given().or_else(|| self.place.clone().map(|p| Arc::new(p) as Arc<dyn Source>))
    }

    pub(crate) fn known(&self, id: &str) -> Option<&Card> {
        self.cards.get(id)
    }

    pub(crate) fn clock(&self) -> Option<Timestamp> {
        self.clock
    }
}
