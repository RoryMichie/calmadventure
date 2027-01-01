//! CalmAdventure: a language for interactive fiction in which everything,
//! punctuation included, is a pattern. docs/design.md says how it works.

mod article;
pub mod code;
pub mod command;
pub mod complete;
mod debug;
mod depends;
mod leaving;
mod describe;
pub mod dll;
pub mod english;
pub mod file;
mod gives;
pub mod glk;
mod heads;
pub mod hints;
pub mod host;
mod inline;
pub mod library;
pub mod list;
pub mod logic;
pub mod matcher;
mod modes;
pub mod name;
pub mod pack;
mod path;
pub mod pattern;
pub mod play;
mod relation;
mod run;
pub mod source;
pub mod stop;
mod trace;
pub mod vm;
pub mod watch;
pub mod world;

/// Room for deep recursion, most of which is never used.
pub(crate) const STACK: usize = 1 << 30;

/// Run something with room for deep recursion, which matching and running
/// both use.
pub fn with_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let thread = std::thread::Builder::new().stack_size(STACK).spawn(work).expect("a thread");
    match thread.join() {
        Ok(result) => result,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}
