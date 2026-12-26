//! Выбор нескольких: щелчок, ⌘, ⇧ и стрелки. Порядок — в каком выбирали: в первую объединяют.

#[derive(Default, Clone, PartialEq, Debug)]
pub struct Picked {
    pub chosen: Vec<String>,
    /// Откуда тянется ⇧.
    anchor: Option<String>,
    /// Где стоят стрелки.
    pub cursor: Option<String>,
}

impl Picked {
    pub fn only(id: &str) -> Self {
        Self { chosen: vec![id.into()], anchor: Some(id.into()), cursor: Some(id.into()) }
    }

    pub fn holds(&self, id: &str) -> bool {
        self.chosen.iter().any(|c| c == id)
    }

    /// Щелчок с ⌘.
    pub fn toggle(&mut self, id: &str) {
        if self.holds(id) {
            self.chosen.retain(|c| c != id);
        } else {
            self.chosen.push(id.into());
        }
        (self.anchor, self.cursor) = (Some(id.into()), Some(id.into()));
    }

    /// Щелчок и стрелка с ⇧: всё между якорем и `id` из видимых `ids`.
    pub fn range(&mut self, id: &str, ids: &[String]) {
        let at = |id: &str| ids.iter().position(|i| i == id);
        let ends = self.anchor.as_deref().and_then(at).zip(at(id));
        let Some((from, to)) = ends else {
            *self = Self::only(id);
            return;
        };
        self.chosen = ids[from.min(to)..=from.max(to)].to_vec();
        if from > to {
            self.chosen.reverse();
        }
        self.cursor = Some(id.into());
    }

    /// Соседняя с курсором видимая задача; за края не выходит.
    pub fn near<'a>(&self, step: isize, ids: &'a [String]) -> Option<&'a str> {
        let at = self.cursor.as_ref().and_then(|c| ids.iter().position(|i| i == c));
        let to = at.map_or(0, |at| at.saturating_add_signed(step).min(ids.len().saturating_sub(1)));
        ids.get(to).map(String::as_str)
    }

    pub fn all(&mut self, ids: &[String]) {
        self.chosen = ids.to_vec();
        (self.anchor, self.cursor) = (ids.first().cloned(), ids.first().cloned());
    }

    /// `Esc`: из нескольких остаётся одна под курсором.
    pub fn collapse(&mut self) {
        if self.chosen.len() > 1 {
            *self = self.cursor.as_deref().map(Self::only).unwrap_or_default();
        }
    }

    /// Задач, которых больше нет, в выборе не держат.
    pub fn keep(&mut self, there: impl Fn(&str) -> bool) {
        self.chosen.retain(|id| there(id));
        self.anchor = self.anchor.take().filter(|id| there(id));
        self.cursor = self.cursor.take().filter(|id| there(id));
    }
}
