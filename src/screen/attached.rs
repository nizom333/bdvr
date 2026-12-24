//! Сессия агента окошком внутри экрана: где она стоит, кому идёт ввод и её рамка. Сам терминал — `pane`,
//! запускает его и рисует в `Attached::area` тот, кто исполняет `Action::Open`.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Style, Stylize};
use ratatui::widgets::{Block, BorderType};

use super::{Action, BESIDE, LEAST, Shot, Tab, Ui, cut_words, frame};
use crate::keys;
use crate::theme::WARN;
use crate::words;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attached {
    /// Задача, чью сессию открыли: выбор другой закрывает окошко.
    pub issue: String,
    pub session: String,
    /// Ввод идёт агенту, а не списку.
    pub typing: bool,
    /// Раскрыто на весь экран человеком; в узком окне оно такое и без этого, пока в него пишут.
    pub full: bool,
    /// Где при последней отрисовке место терминала; пусто — окошка не видно.
    pub area: Rect,
}

/// Клавиша, раскрывающая окошко: клавиша открытия с Shift.
pub(super) fn expands(shot: &Shot) -> char {
    let open = shot.key("open");
    if open.is_ascii_lowercase() { open.to_ascii_uppercase() } else { 'O' }
}

/// `Ctrl+]`. Без расширенной клавиатуры терминал шлёт вместо него Ctrl+5.
fn leaves(key: KeyEvent) -> bool {
    let bracket = matches!(key.code, KeyCode::Char(c) if c == '5' || keys::latin(c) == ']');
    key.modifiers.contains(KeyModifiers::CONTROL) && bracket
}

impl Ui {
    /// Идёт ли ввод агенту.
    pub fn typing(&self) -> bool {
        self.attached.as_ref().is_some_and(|a| a.typing)
    }

    /// Окошко закрылось не по воле человека; `why` — что случилось.
    pub fn closed(&mut self, why: String) {
        self.attached = None;
        self.flash = Some(why);
    }

    /// Занимает ли окошко весь экран. Ввод агенту не отдают, пока окошка не видно: в узком или низком окне
    /// его рисуют на весь экран, а не прячут (низкое окно уходит в `draw_tiny`, где рамки нет).
    pub(super) fn covered(&self, height: u16) -> bool {
        let narrow = self.width < BESIDE;
        let short = height < LEAST.1;
        let shown = self.tab == Tab::Tasks && !self.help;
        shown && self.attached.as_ref().is_some_and(|a| a.full || a.typing && (narrow || short))
    }

    /// Разбирает клавишу. Буквы работают и в русской раскладке; свои клавиши переводит `keys`.
    pub fn press(&mut self, key: KeyEvent, shot: &Shot) -> Option<Action> {
        if let Some(a) = self.attached.as_mut().filter(|a| a.typing) {
            if !leaves(key) {
                return Some(Action::Type { key });
            }
            // Карточка на весь экран закрыла бы окошко, а оно остаётся видимым.
            (a.typing, a.full, self.whole) = (false, false, false);
            return None;
        }
        if self.tab == Tab::Tasks && !self.help && self.attached.as_ref().is_some_and(|a| a.full) {
            return self.over_the_list(key, shot);
        }
        let before = self.current(shot);
        let act = self.on_list(key, shot);
        // Агент от этого не останавливается: закрывается только окошко. Шапка раздела («v» меняет её у той же
        // задачи) выбор не меняет, поэтому сравниваем только ID.
        if self.attached.is_some() && self.current(shot) != before {
            self.attached = None;
        }
        match act {
            Some(Action::Open { session }) if shot.opens_inside() => self.attach(session),
            act => act,
        }
    }

    /// Окошко на весь экран, а ввод у списка: списка не видно, поэтому его клавиши не действуют.
    fn over_the_list(&mut self, key: KeyEvent, shot: &Shot) -> Option<Action> {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return matches!(key.code, KeyCode::Char('c' | 'с')).then_some(Action::Quit);
        }
        let a = self.attached.as_mut()?;
        match keys::pressed(&shot.files, key.code) {
            KeyCode::Char('O') | KeyCode::Esc => a.full = false,
            KeyCode::Char('o') | KeyCode::Enter => a.typing = true,
            KeyCode::Char('?') => {
                a.full = false;
                (self.help, self.help_from) = (true, 0);
            }
            KeyCode::Char('q') => return Some(Action::Quit),
            _ => {}
        }
        None
    }

    /// ID выбранной задачи, как её видно.
    fn current(&self, shot: &Shot) -> Option<String> {
        if self.on_queue() {
            return None;
        }
        let rows = self.rows(shot);
        let (id, _) = rows.get(self.at(&rows)?)?.key();
        Some(id.to_owned())
    }

    /// Открыть сессию выбранной задачи; уже открытой только отдаётся ввод.
    fn attach(&mut self, session: String) -> Option<Action> {
        if let Some(a) = self.attached.as_mut().filter(|a| a.session == session) {
            a.typing = true;
            return None;
        }
        let issue = self.selected.clone()?;
        let area = Rect::default();
        self.attached = Some(Attached { issue, session: session.clone(), typing: true, full: false, area });
        Some(Action::Open { session })
    }

    pub(super) fn expand(&mut self) {
        match self.attached.as_mut() {
            Some(a) => (a.full, self.whole) = (true, false),
            None => self.flash = Some(words::NOTHING_TO_EXPAND.into()),
        }
    }
}

/// Рамка окошка с подписью, кому идёт ввод; место внутри остаётся терминалу.
pub(super) fn draw(f: &mut Frame, area: Rect, shot: &Shot, ui: &mut Ui) {
    let Some(a) = ui.attached.as_mut() else { return };
    let said = if a.typing {
        words::TYPING_AGENT.to_owned()
    } else {
        words::typing_list(shot.key("open"), expands(shot), a.full)
    };
    // Без цвета видно по толщине рамки.
    let block = if a.typing {
        Block::bordered().border_type(BorderType::Thick).border_style(Style::new().fg(WARN))
    } else {
        frame()
    };
    let room = usize::from(area.width).saturating_sub(4);
    let title = cut_words(&words::session_title(&a.session, &a.issue), room);
    let block = block.title(format!(" {title} ")).title_bottom(format!(" {} ", cut_words(&said, room)).bold());
    a.area = block.inner(area);
    f.render_widget(block, area);
}
