//! Writing down everything that is run, for finding out why something
//! happened. It is only for the debug tools: a game being played has none,
//! and `debug` plays its last turn over again to get one.

use crate::code::ChunkRef;
use crate::vm::{Outcome, Vm};
use crate::world::Value;

/// More than this and the rest is let go. A turn is usually a few thousand.
const MOST: usize = 500_000;

#[derive(Debug, Clone)]
pub enum Did {
    /// An instruction, by where it is.
    Op(ChunkRef, u32),
    /// A definition, by its number, and what was put in its holes.
    Call(usize, Vec<Value>),
    /// Working out what a line means, or doing it.
    Stage(&'static str),
}

/// One thing that was run. All that was run to do it comes straight after,
/// up to `end`.
#[derive(Debug, Clone)]
pub struct Event {
    pub did: Did,
    pub end: usize,
    /// What a host call was given.
    pub given: Vec<Value>,
    /// How it went, unless it never finished.
    pub came: Option<Outcome>,
}

#[derive(Debug, Default)]
pub struct Trace {
    pub events: Vec<Event>,
    /// Whether there was more than there is room for.
    pub full: bool,
}

impl Vm {
    /// Say that something is being done, if anyone is noting it.
    pub(crate) fn doing(&mut self, did: impl FnOnce() -> Did) -> Option<usize> {
        let trace = self.trace.as_mut()?;
        if trace.events.len() >= MOST {
            trace.full = true;
            return None;
        }
        trace.events.push(Event { did: did(), end: 0, given: Vec::new(), came: None });
        Some(trace.events.len() - 1)
    }

    /// Say how it went.
    pub(crate) fn done(&mut self, event: Option<usize>, came: &Outcome) {
        if let (Some(index), Some(trace)) = (event, &mut self.trace) {
            let end = trace.events.len();
            let event = &mut trace.events[index];
            (event.end, event.came) = (end, Some(came.clone()));
        }
    }

    pub(crate) fn given(&mut self, event: Option<usize>, values: &[Value]) {
        if let (Some(index), Some(trace)) = (event, &mut self.trace) {
            trace.events[index].given = values.to_vec();
        }
    }
}
