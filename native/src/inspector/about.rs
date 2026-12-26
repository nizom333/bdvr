//! Неначатую задачу читают до работы: что должно получиться и с чем она связана.
use gpui::prelude::*;
use gpui::{Div, FontWeight, canvas, div, px};

use super::{Inspector, Seen, words};

impl Inspector {
    pub(super) fn about(&self, seen: &Seen) -> Option<Div> {
        let card = seen.card.as_ref().filter(|k| !k.started && !seen.asking)?;
        let c = seen.c;
        let flow = self.shared.flow.clone();
        let spot = canvas(move |bounds, _, _| flow.mark("about", bounds), |_, _, _, _| {});
        let block = div().relative().flex().flex_col().gap(px(4.)).px(px(5.));
        let block = block.child(div().font_weight(FontWeight::SEMIBOLD).child(words::CRITERIA));
        let block = match card.criteria.is_empty() {
            true => block.child(div().text_color(c.dim).child(words::NO_CRITERIA)),
            false => block.children(card.criteria.iter().map(|said| {
                let dot = div().flex_none().text_color(c.dim).child("•");
                div().flex().gap(px(8.)).child(dot).child(div().flex_1().min_w_0().child(said.clone()))
            })),
        };
        let links = [(words::AFTER, &card.after), (words::BEFORE, &card.before)];
        let links = links.into_iter().filter(|(_, numbers)| !numbers.is_empty()).map(|(name, numbers)| {
            let name = div().flex_none().text_color(c.dim).child(format!("{name}:"));
            div().flex().gap(px(4.)).child(name).child(div().flex_1().min_w_0().child(numbers.join(", ")))
        });
        Some(block.children(links).child(spot.absolute().top_0().left_0().size_full()))
    }
}
