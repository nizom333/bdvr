//! Те же блоки колонкой окна задачи.
use gpui::prelude::*;
use gpui::{Context, Div, div, px};

use super::{Inspector, note};
use crate::parts::Shared;
use crate::theme::{Theme, radius};

impl Inspector {
    pub(crate) fn aside(shared: Shared, cx: &mut Context<Self>) -> Self {
        Self { aside: true, ..Self::new(shared, None, cx) }
    }

    pub(super) fn column(&mut self, c: Theme, cx: &mut Context<Self>) -> Div {
        let Some(mut seen) = self.seen(c, cx) else { return div() };
        // Вопрос задаётся слева, здесь он ничего не прячет.
        seen.asking = false;
        let id = seen.row.id.clone();
        let trouble = self.trouble.as_ref().filter(|t| t.0 == id).map(|t| note(t.1.clone(), c.youtx));
        let mine = seen.row.mine.as_ref().map(|m| self.mine(&seen, m, cx));
        let body = div()
            .flex()
            .flex_col()
            .min_h_full()
            .gap(px(11.))
            .px(px(9.))
            .pt(px(13.))
            .pb(px(9.))
            .children(self.status(&seen))
            .children(mine)
            .children(trouble)
            .children(self.session(&seen, cx))
            .children(seen.row.mine.is_none().then(|| self.run(&seen, cx)))
            .children(self.changed(&seen, cx))
            .children(self.feed(&seen));
        let scroll = self.scrolls.entry(id).or_default();
        let area = scroll.area("aside", &c, body);
        div().size_full().overflow_hidden().rounded(px(radius::PANEL)).bg(c.side).child(area)
    }
}
