//! Слова очереди: человеку — что случилось и что сделать, сессии — почему её продолжают.
//! По частям: у каждой своя тема, а зовут всё по-прежнему `words::…`.

mod checks;
mod clean;
mod git;
mod queue;
mod review;
mod session;
mod settings;
mod spend;
mod tasks;
#[cfg(test)]
mod tests;

pub use checks::*;
pub use clean::*;
pub use git::*;
pub use queue::*;
pub use review::*;
pub use session::*;
pub use settings::*;
pub use spend::*;
pub use tasks::*;
