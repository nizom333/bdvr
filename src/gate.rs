//! Разрешение вливать. Проверку проекта очередь начинает сразу после READY, а вливает, только
//! когда кончится проверка безопасности коммита: до тех пор агент может проснуться и всё изменить.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Word {
    #[default]
    Open,
    /// Открыто, но сессия писала в журнал, пока её ждали: могла и менять файлы.
    Stirred,
    Shut,
    Dropped,
}

/// Новая (`default`) открыта: ждать нечего.
#[derive(Debug, Default)]
pub struct Gate {
    word: Mutex<Word>,
    heard: Condvar,
    stop: AtomicBool,
    /// Какой коммит задачи проверяют.
    seen: Mutex<Option<String>>,
}

impl Gate {
    pub fn shut() -> Self {
        Self { word: Mutex::new(Word::Shut), ..Self::default() }
    }

    /// Можно вливать; отброшенную проверку это не возвращает.
    pub fn open(&self, stirred: bool) {
        self.say(if stirred { Word::Stirred } else { Word::Open });
    }

    /// Проверенное устарело: остановить проверку и ничего не вливать. После разрешения — поздно.
    pub fn drop_check(&self) {
        self.say(Word::Dropped);
    }

    fn say(&self, new: Word) {
        let mut word = lock(&self.word);
        if *word == Word::Shut {
            *word = new;
            self.stop.store(new == Word::Dropped, Ordering::SeqCst);
            self.heard.notify_all();
        }
    }

    pub fn is_shut(&self) -> bool {
        *lock(&self.word) == Word::Shut
    }

    /// Ждёт решения: писала ли сессия за это время. `None` — проверка отброшена.
    pub fn wait(&self) -> Option<bool> {
        let word = self.heard.wait_while(lock(&self.word), |w| *w == Word::Shut);
        match *word.unwrap_or_else(PoisonError::into_inner) {
            Word::Dropped => None,
            word => Some(word == Word::Stirred),
        }
    }

    /// Останавливает команду проверки, когда проверку отбросили.
    pub fn stop(&self) -> &AtomicBool {
        &self.stop
    }

    pub fn saw(&self, commit: &str) {
        *lock(&self.seen) = Some(commit.to_owned());
    }

    /// `None` — до кода проверка ещё не дошла.
    pub fn seen(&self) -> Option<String> {
        lock(&self.seen).clone()
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}
