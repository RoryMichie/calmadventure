//! CalmAdventure: a language for interactive fiction in which everything,
//! punctuation included, is a pattern. docs/design.md says how it works.

mod article;
pub mod english;
pub mod glk;
pub mod logic;
pub mod matcher;
mod modes;
pub mod pattern;
pub mod play;
pub mod source;
pub mod vm;
pub mod watch;
pub mod world;

/// Run something with room for deep recursion, which matching and running
/// both use.
pub fn with_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let thread = std::thread::Builder::new().stack_size(1 << 30).spawn(work).expect("a thread");
    match thread.join() {
        Ok(result) => result,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}
