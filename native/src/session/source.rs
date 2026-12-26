//! Откуда берётся терминал сессии: у проекта — `claude attach`, у тестов и снимков — своя программа.
use bdvr::proc::Cmd;
use bdvr_desk::{act, session};

use crate::state::Place;
use crate::words;

/// Программа терминала и спрос, ведёт ли очередь её сессию до сих пор.
pub struct Opened {
    /// Последний аргумент — сессия.
    pub command: Cmd,
    pub led: Box<dyn Fn() -> act::Result<bool> + Send>,
}

pub trait Source: Send + Sync {
    /// Читает доску проекта: зовут не из отрисовки. Ошибка — словами, почему писать в сессию нельзя.
    fn open(&self, session: &str) -> Result<Opened, String>;
}

impl Source for Place {
    fn open(&self, id: &str) -> Result<Opened, String> {
        let command = session::command(&self.home, &self.project, id).map_err(|e| words::refusal(&e))?;
        let (home, project, id) = (self.home.clone(), self.project.clone(), id.to_owned());
        Ok(Opened { command, led: Box::new(move || session::led(&home, &project, &id)) })
    }
}
