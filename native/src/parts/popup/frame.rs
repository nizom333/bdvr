use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, ContentMask, Corners, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
    LayoutId, Pixels, Position, Style, Window, fill, point, px, size,
};

use super::{MENU_RADIUS, Place, TOP_RADIUS};
use crate::theme::{Theme, radius};

/// Ставит содержимое на место по его размеру и растит подложку из точки, откуда открыли.
pub(super) struct Frame {
    pub child: AnyElement,
    pub place: Place,
    pub scale: f32,
    pub shown: f32,
    pub theme: Theme,
    pub plate: Rc<Cell<Bounds<Pixels>>>,
}

impl Element for Frame {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let child = self.child.request_layout(window, cx);
        let style = Style { position: Position::Absolute, ..Style::default() };
        (window.request_layout(style, [child], cx), child)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        child: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) {
        let laid = window.layout_bounds(*child);
        let to = Bounds::new(self.place.origin(laid.size, window.viewport_size()), laid.size);
        let from = self.place.source(to);
        let scale = self.scale;
        let toward = |a: Pixels, b: Pixels| a + (b - a) * scale;
        self.plate.set(Bounds::new(
            point(toward(from.x, to.origin.x), toward(from.y, to.origin.y)),
            size(to.size.width * scale, to.size.height * scale),
        ));
        window.with_element_offset(to.origin - laid.origin, |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut LayoutId,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let plate = self.plate.get();
        let c = &self.theme;
        let (color, corner): (Hsla, f32) = match self.place {
            Place::Top => (c.menu, TOP_RADIUS),
            _ if self.place.small() => (c.menu, MENU_RADIUS),
            Place::Sheet(_) => (c.win, radius::PANEL),
            _ => (c.pop, radius::PANEL),
        };
        let corners = Corners::all(px(corner));
        let mut shadows = if matches!(self.place, Place::Sheet(_)) { c.shw() } else { c.sh() };
        shadows.iter_mut().for_each(|s| s.color = s.color.opacity(self.shown));
        window.paint_drop_shadows(plate, corners, &shadows);
        window.paint_quad(fill(plate, color.opacity(self.shown)).corner_radii(corners));
        window.with_content_mask(Some(ContentMask { bounds: plate }), |window| self.child.paint(window, cx));
    }
}
