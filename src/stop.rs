//! Ending a thread's work from outside, whatever it is in the middle of. A
//! story can go round for ever, and in a program that has this as a library
//! there is no process to kill.
//!
//! Nothing in a story can catch it: it is a panic, though one that says
//! nothing, and the thread is over when it gets to the top.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

/// What the panic has in it.
pub struct Stopped;

thread_local! {
    static FLAG: Cell<Option<&'static AtomicBool>> = const { Cell::new(None) };
}

/// Have this thread stop once the flag is set.
pub fn stop_by(flag: &'static AtomicBool) {
    FLAG.set(Some(flag));
}

/// Stop here, if that has been asked for. Anything that could go on for
/// ever comes by here each time round.
#[inline]
pub(crate) fn check() {
    if FLAG.get().is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        std::panic::resume_unwind(Box::new(Stopped));
    }
}
