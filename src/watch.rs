//! `@watch`: running something as a condition becomes true. While a watched
//! condition is being asked, everything it looks at is noted, and it is
//! asked again when one of those changes. If the answer has gone from no to
//! yes, the body runs there and then, in the middle of whatever made the
//! change. Nothing here guards against what the body may do.
//!
//! The answers are not part of the world. They follow from it, so after
//! undo or restore they are worked out afresh before the next change.

use crate::vm::{Signal, Vm};
use crate::world::*;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// Something about the world that can be looked at, and change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Read {
    Variable(u32),
    Property(u32, u32),
    Location(u32),
    Contents(u32),
    Kind(u32),
    Name(u32),
    /// Which things there are.
    Things,
}

/// A watch, and the thing it is being asked of if it is asked of each.
type Key = (usize, Option<u32>);

#[derive(Default)]
pub struct Watching {
    asking: BTreeMap<Read, BTreeSet<Key>>,
    answers: BTreeMap<Key, (bool, BTreeSet<Read>)>,
}

impl Vm {
    /// Note that something was looked at, if anyone is noting.
    pub fn looked_at(&mut self, read: Read) {
        if let Some(reads) = &mut self.reads {
            reads.insert(read);
        }
    }

    /// Note all that a property depends on, or a kind if it has none.
    pub fn looked_up(&mut self, object: u32, property: Option<u32>) {
        if self.reads.is_none() {
            return;
        }
        let mut at = Some(object);
        while let Some(id) = at {
            if let Some(property) = property {
                self.looked_at(Read::Property(id, property));
                if self.world.objects[id as usize].props.contains_key(&property) {
                    return;
                }
            }
            self.looked_at(Read::Kind(id));
            at = self.world.objects[id as usize].parent;
        }
    }

    /// Ask a watched condition, noting what it looks at.
    fn ask(&mut self, key: Key) -> Result<bool, Signal> {
        let test = self.world.watches[key.0].test.clone();
        let outer_reads = self.reads.replace(BTreeSet::new());
        let outer_it = self.world.it.clone();
        if let Some(object) = key.1 {
            self.world.it = Some(Value::Object(object));
        }
        let result = self.look_at(test);
        self.world.it = outer_it;
        let reads = std::mem::replace(&mut self.reads, outer_reads).unwrap_or_default();
        let truth = match result {
            Ok(value) => self.truth(&value),
            Err(signal) => {
                self.watching = None;
                return Err(signal);
            }
        };
        let Some(watching) = &mut self.watching else { return Ok(truth) };
        let before = watching.answers.insert(key, (truth, reads.clone())).map(|(_, reads)| reads).unwrap_or_default();
        for read in before.difference(&reads) {
            if let Some(keys) = watching.asking.get_mut(read) {
                keys.remove(&key);
            }
        }
        for read in reads.difference(&before) {
            watching.asking.entry(*read).or_default().insert(key);
        }
        Ok(truth)
    }

    fn ask_all(&mut self, watch: usize) -> Result<(), Signal> {
        if self.world.watches[watch].each {
            for object in 0..self.world.objects.len() as u32 {
                self.ask((watch, Some(object)))?;
            }
        } else {
            self.ask((watch, None))?;
        }
        Ok(())
    }

    /// Know every answer as it stands. Called before each change, so that
    /// there is something to compare with after it.
    pub fn before_change(&mut self) -> Result<(), Signal> {
        if !self.world.watching || self.world.watches.is_empty() || self.watching.is_some() {
            return Ok(());
        }
        self.watching = Some(Watching::default());
        for watch in 0..self.world.watches.len() {
            self.ask_all(watch)?;
        }
        Ok(())
    }

    /// Ask again whatever looked at this, and run what has become true.
    pub fn changed(&mut self, read: Read) -> Result<(), Signal> {
        let Some(watching) = &self.watching else { return Ok(()) };
        let Some(keys) = watching.asking.get(&read) else { return Ok(()) };
        // Every answer is brought up to date before anything runs, so that
        // if the first body undoes the change, the rest know it was made
        let mut risen = Vec::new();
        for key in keys.iter().copied().collect::<Vec<_>>() {
            let was = self.watching.as_ref().and_then(|w| w.answers.get(&key)).is_some_and(|(truth, _)| *truth);
            if self.ask(key)? && !was {
                risen.push((key, self.take_named()));
            }
        }
        for (key, named) in risen {
            let body = self.world.watches[key.0].body.clone();
            let outer = self.world.it.clone();
            if let Some(object) = key.1 {
                self.world.it = Some(Value::Object(object));
            }
            self.put_named(named);
            let result = self.run(body);
            self.world.it = outer;
            result?;
        }
        Ok(())
    }

    pub fn watch(&mut self, test: Value, body: Value, each: bool) -> Result<(), Signal> {
        self.before_change()?;
        Rc::make_mut(&mut self.world.watches).push(Watch { test, body, each });
        if self.watching.is_some() {
            self.ask_all(self.world.watches.len() - 1)?;
        }
        Ok(())
    }

    /// A thing new in play hasn't become anything yet.
    pub fn created(&mut self, object: u32) -> Result<(), Signal> {
        if self.watching.is_none() {
            return Ok(());
        }
        for watch in 0..self.world.watches.len() {
            if self.world.watches[watch].each {
                self.ask((watch, Some(object)))?;
            }
        }
        self.changed(Read::Things)
    }
}
