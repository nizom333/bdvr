//! Значок в строке меню. Меню собирается в миг, когда его открывают: до этого AppKit ничего не рисует.
use std::cell::RefCell;

use block2::RcBlock;
use gpui::{App, AsyncApp, Hsla, Rgba};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, available, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility as _, NSBezierPath, NSCellImagePosition, NSColor, NSFont, NSImage, NSMenu, NSMenuDelegate,
    NSMenuItem, NSMenuItemBadge, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};

use super::menu::{Deed, Dot, Item, Line, Tray};
use super::words;
use crate::theme::Theme;

/// Квадрат в строке меню и его скругление, как на образце.
const SIDE: f64 = 10.;
const ROUND: f64 = 3.;
/// Место под квадрат в строке меню программы: сам он чуть меньше.
const SLOT: f64 = 14.;
/// Полужирный по шкале NSFontWeight.
const SEMIBOLD: f64 = 0.3;

struct Lines {
    lines: RefCell<Vec<Line>>,
    cx: AsyncApp,
}

struct Press {
    deed: Deed,
    cx: AsyncApp,
}

define_class!(
    // SAFETY: у NSObject нет требований к наследникам, своего Drop у класса нет.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Lines]
    struct Keeper;

    // SAFETY: у NSObjectProtocol нет условий сверх наследования от NSObject.
    unsafe impl NSObjectProtocol for Keeper {}

    // SAFETY: подпись метода — как в NSMenuDelegate; класс живёт только на главном потоке.
    unsafe impl NSMenuDelegate for Keeper {
        #[unsafe(method(menuNeedsUpdate:))]
        fn needs_update(&self, menu: &NSMenu) {
            menu.removeAllItems();
            for line in self.ivars().lines.borrow().iter() {
                menu.addItem(&built(line, &self.ivars().cx, self.mtm()));
            }
        }
    }
);

define_class!(
    // SAFETY: у NSObject нет требований к наследникам, своего Drop у класса нет.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Press]
    struct Target;

    // SAFETY: у NSObjectProtocol нет условий сверх наследования от NSObject.
    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        // SAFETY: подпись действия AppKit — один объект-отправитель и ничего в ответ.
        #[unsafe(method(press:))]
        fn press(&self, _sender: Option<&AnyObject>) {
            let deed = self.ivars().deed.clone();
            // Не сразу: AppKit зовёт из своего цикла, и программа в этот миг может быть занята.
            self.ivars().cx.spawn(async move |cx| cx.update(|cx| super::act(deed, cx))).detach();
        }
    }
);

pub(super) struct Status {
    item: Retained<NSStatusItem>,
    /// Меню держит его слабой ссылкой.
    keeper: Retained<Keeper>,
    /// `None` — ещё не рисовали.
    waiting: Option<usize>,
}

impl Status {
    /// `None` — не главный поток, значку там не место.
    pub(super) fn new(cx: &App) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let keeper = Keeper::alloc(main).set_ivars(Lines { lines: RefCell::default(), cx: cx.to_async() });
        // SAFETY: поля заполнены строкой выше, `init` у NSObject аргументов не берёт.
        let keeper: Retained<Keeper> = unsafe { msg_send![super(keeper), init] };
        let menu = NSMenu::new(main);
        // Серые строки называет сама программа, а не поиск того, кому отдать действие.
        menu.setAutoenablesItems(false);
        menu.setDelegate(Some(ProtocolObject::from_ref(&*keeper)));
        item.setMenu(Some(&menu));
        Some(Self { item, keeper, waiting: None })
    }

    pub(super) fn paint(&mut self, tray: &Tray) {
        self.keeper.ivars().lines.replace(tray.menu());
        let waiting = tray.waiting();
        if self.waiting.replace(waiting) == Some(waiting) {
            return;
        }
        let Some(button) = self.item.button(self.keeper.mtm()) else { return };
        let calm = waiting == 0;
        let image = square((!calm).then(|| Theme::new(false).you), SIDE, SLOT);
        // Спокойный система красит сама: под светлую и тёмную строку меню.
        image.setTemplate(calm);
        button.setImage(Some(&image));
        button.setImagePosition(NSCellImagePosition::ImageLeft);
        button.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(13., SEMIBOLD)));
        button.setTitle(&NSString::from_str(&if calm { String::new() } else { waiting.to_string() }));
        let said = NSString::from_str(&words::waiting(waiting));
        button.setToolTip(Some(&said));
        button.setAccessibilityLabel(Some(&said));
    }
}

impl Drop for Status {
    fn drop(&mut self) {
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}

/// Закрашенный квадрат, а без цвета — один контур.
fn square(color: Option<Hsla>, side: f64, slot: f64) -> Retained<NSImage> {
    let color = color.map(Rgba::from);
    let draw = RcBlock::new(move |area: NSRect| {
        // Линия в полтора пункта рисуется по обе стороны контура: он сдвинут внутрь на половину.
        let inset = if color.is_some() { 0. } else { 0.75 };
        let at = (area.size.width - side) / 2. + inset;
        let bounds = NSRect::new(NSPoint::new(at, at), NSSize::new(side - 2. * inset, side - 2. * inset));
        let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, ROUND, ROUND);
        match color {
            Some(c) => {
                let [r, g, b, a] = [c.r, c.g, c.b, c.a].map(f64::from);
                NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, a).setFill();
                path.fill();
            }
            None => {
                NSColor::secondaryLabelColor().setStroke();
                path.setLineWidth(1.5);
                path.stroke();
            }
        }
        Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(slot, slot), false, &draw)
}

fn built(line: &Line, cx: &AsyncApp, main: MainThreadMarker) -> Retained<NSMenuItem> {
    match line {
        Line::Gap => NSMenuItem::separatorItem(main),
        Line::Item(item) => row(item, cx, main),
    }
}

fn row(item: &Item, cx: &AsyncApp, main: MainThreadMarker) -> Retained<NSMenuItem> {
    let row = NSMenuItem::new(main);
    // Счёт справа система умеет с macOS 14, раньше он стоит в самом названии.
    let badges = available!(macos = 14.0);
    let name = match &item.tail {
        Some(tail) if !badges => format!("{} — {tail}", item.name),
        _ => item.name.clone(),
    };
    row.setTitle(&NSString::from_str(&name));
    if let Some(tail) = item.tail.as_ref().filter(|_| badges) {
        let badge = NSMenuItemBadge::initWithString(NSMenuItemBadge::alloc(), &NSString::from_str(tail));
        row.setBadge(Some(&badge));
    }
    if let Some(hint) = &item.hint {
        row.setToolTip(Some(&NSString::from_str(hint)));
    }
    if let Some(dot) = item.dot {
        let theme = Theme::new(false);
        let color = match dot {
            Dot::You => Some(theme.you),
            Dot::Agent => Some(theme.blue),
            Dot::Idle => None,
        };
        row.setImage(Some(&square(color, SIDE - 2., SLOT)));
    }
    row.setIndentationLevel(isize::from(item.inner));
    row.setEnabled(item.deed.is_some());
    if let Some(deed) = item.deed.clone() {
        let target = Target::alloc(main).set_ivars(Press { deed, cx: cx.clone() });
        // SAFETY: поля заполнены строкой выше, `init` у NSObject аргументов не берёт.
        let target: Retained<Target> = unsafe { msg_send![super(target), init] };
        // SAFETY: у Target есть метод `press:` с подписью действия; строка держит цель слабо, а живой её
        // оставляет representedObject — он может быть любым объектом.
        unsafe {
            row.setTarget(Some(&target));
            row.setAction(Some(sel!(press:)));
            row.setRepresentedObject(Some(&target));
        }
    }
    row
}
