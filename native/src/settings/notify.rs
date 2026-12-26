//! Раздел «Уведомления»: тихий режим, своя команда, образец и проверочное.
use bdvr_desk::settings as files;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, div, px};

use super::{Control, Group, Row, Section, Settings, Side, View, When};
use crate::parts::{Button, Icon, named};
use crate::theme::{Theme, radius, size};

pub const SECTION: Section = Section {
    name: "Уведомления",
    about: "Очередь зовёт, когда без вас дальше нельзя: вопрос, разрешение, потолок, упавшая проверка.",
    glyph: Icon::Bell,
    side: Side::Around,
    groups: &[Group {
        title: "",
        view: View::Notify,
        rows: &[
            Row {
                key: "queue.quiet",
                title: "Не присылать уведомлений",
                hint: "Экран всё равно покажет, что вас ждут",
                why: "О лимите подписки, сбое сети и вашей собственной паузе очередь не пишет и так.",
                when: When::Run,
                glyph: Icon::Bell,
                control: Control::Switch,
            },
            Row {
                key: "queue.call_command",
                title: "Своя команда",
                hint: "Программа получит заголовок и текст уведомления",
                why: "Зовётся вместе с системным уведомлением. Что она напечатает, никуда не попадает.",
                when: When::Resume,
                glyph: Icon::Send,
                control: Control::Text("программа"),
            },
        ],
    }],
};

const LOOKS: &str = "Так это выглядит";
const TITLE: &str = "bdvr";
const SAMPLE: &str = "shop, shop-pay.3: спрашивает: возвращать деньги сразу или после проверки менеджером?";
const SHORT: &str = "shop, shop-pay.3: спрашивает: …";
const SEND: &str = "Прислать проверочное";
const SENDING: &str = "Отправляется…";
const SENT: &str = "Отправлено.";
const WHY: &str = "проверочное уведомление";
const WHEN: &str = "Когда зовёт";
const REASONS: [&str; 5] = [
    "агент спрашивает или просит разрешения",
    "работа не прошла проверку после всех попыток",
    "потрачен потолок задачи, запуска или суток",
    "у задачи нет критериев приёмки",
    "очередь остановилась или всё сделала",
];
const ONCE: &str = "Об одной причине одной задачи зовёт один раз.";

fn failed(why: &str) -> String {
    format!("Не отправлено: {why}")
}

/// Проверочное уведомление.
pub(super) struct Call {
    /// Кто показывает системное.
    program: String,
    sending: bool,
    said: Option<Result<(), String>>,
}

impl Default for Call {
    fn default() -> Self {
        Self { program: bdvr::notify::SYSTEM.into(), sending: false, said: None }
    }
}

impl Call {
    /// Для другого проекта: прежний ответ не о нём.
    pub(super) fn fresh(&self) -> Self {
        Self { program: self.program.clone(), ..Self::default() }
    }
}

impl Settings {
    /// Своя программа вместо системных уведомлений: тесты не зовут человека.
    pub fn notify_with(&mut self, program: String, cx: &mut Context<Self>) {
        self.call.program = program;
        cx.notify();
    }

    fn command_of(&self, row: &Row) -> Option<String> {
        self.seen(row)?.value.text().filter(|t| !t.is_empty()).map(str::to_owned)
    }

    fn send_test(&mut self, row: &'static Row, cx: &mut Context<Self>) {
        // Набранное в поле команды ещё могли не отправить.
        self.commit(row, cx);
        let (own, place, program) = (self.command_of(row), self.place.clone(), self.call.program.clone());
        (self.call.sending, self.call.said) = (true, None);
        cx.notify();
        let at = place.clone();
        let sent = cx.background_spawn(async move { files::notify_test(&program, &at.home, &at.project, own, WHY) });
        cx.spawn(async move |this, cx| {
            let sent = sent.await;
            let _ = this.update(cx, |this, cx| {
                if this.place == place {
                    (this.call.sending, this.call.said) = (false, Some(sent));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Под строками: образец уведомления и когда оно приходит.
    pub(super) fn calls(&self, row: &'static Row, c: &Theme, cx: &mut Context<Self>) -> Div {
        let heading = |words: &'static str| {
            let title = named(div().id(words), Role::Heading, words).child(words);
            title.font_weight(FontWeight::SEMIBOLD)
        };
        let column = || div().flex().flex_col().flex_1().min_w_0().items_start().gap(px(10.));
        let bubble = named(div().id("bubble"), Role::Label, format!("{TITLE}: {SAMPLE}"))
            .w_full()
            .px(px(15.))
            .py(px(12.))
            .rounded(px(16.))
            .bg(c.tile)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(TITLE))
            .child(SAMPLE);
        let line = self.command_of(row).map(|program| {
            let line = format!("{program} \"{TITLE}\" \"{SHORT}\"");
            named(div().id("called"), Role::Label, line.clone())
                .w_full()
                .font_family("Menlo")
                .text_size(px(size::SMALL))
                .line_height(px(size::SMALL_LINE))
                .text_color(c.dim)
                .child(line)
        });
        let words = if self.call.sending { SENDING } else { SEND };
        let button = Button::new("notify-test", &self.shared, words)
            .small()
            .disabled(self.call.sending)
            .on_click(cx.listener(move |this, _, _, cx| this.send_test(row, cx)));
        let said = self.call.said.as_ref().map(|said| {
            let (words, role, ink) = match said {
                Ok(()) => (SENT.to_owned(), Role::Status, c.dim),
                Err(why) => (failed(why), Role::Alert, c.youtx),
            };
            let shown = named(div().id("sent"), role, words.clone()).child(words);
            shown.w_full().text_size(px(12.)).text_color(ink)
        });
        let looks = column().child(heading(LOOKS)).child(bubble).children(line).child(button).children(said);
        let reasons = REASONS.iter().map(|reason| div().child(*reason));
        let when = column()
            .child(heading(WHEN))
            .children(reasons)
            .child(div().text_size(px(12.)).text_color(c.dim).child(ONCE));
        div().flex().flex_none().gap(px(32.)).px(px(10.)).pt(px(20.)).child(looks).child(when).rounded(px(radius::END))
    }
}
