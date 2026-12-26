//! Пущенное по шкале время: окно показывает не настоящий снимок, а тот, каким он был или станет.
use bdvr::view::View;
use jiff::Timestamp;

use super::State;

/// Снимок в момент `at`, посчитанный из настоящего снимка в `from`.
pub(super) struct Seen {
    pub(super) at: Timestamp,
    pub(super) from: Timestamp,
    pub(super) view: View,
    pub(super) how: Foresee,
}

/// Каким был или станет снимок: настоящий, настоящий момент и показанный.
pub type Foresee = fn(&View, Timestamp, Timestamp) -> View;

impl State {
    /// Свежий снимок не останавливает пущенное время: показанный момент считается заново.
    pub(super) fn resee(&mut self, view: &View) {
        if let Some(seen) = &mut self.seen {
            seen.view = (seen.how)(view, seen.from, seen.at);
        }
    }

    pub fn real(&self) -> Option<&View> {
        self.view.as_ref()
    }

    /// Показанный момент, если это не настоящее.
    pub fn seeing(&self) -> Option<Timestamp> {
        self.seen.as_ref().map(|s| s.at)
    }

    /// Пускает окно в другой момент; `None` — вернуться к настоящему. Прогноз считается от одного
    /// настоящего момента, пока не вернулись.
    pub fn see(&mut self, at: Option<(Timestamp, Foresee)>) {
        let from = self.real_now();
        self.seen = at.and_then(|(at, how)| Some(Seen { at, from, view: how(self.view.as_ref()?, from, at), how }));
        self.shot += 1;
    }

    /// Момент, который показывает окно.
    pub fn now(&self) -> Timestamp {
        self.seeing().unwrap_or_else(|| self.real_now())
    }

    pub fn real_now(&self) -> Timestamp {
        self.seen.as_ref().map(|s| s.from).or(self.clock).unwrap_or_else(Timestamp::now)
    }
}
