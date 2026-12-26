//! `@watch`: running something as a condition becomes true. While a watched
//! condition is being asked, everything it looks at is noted, and it is
//! asked again when one of those changes. If the answer has gone from no to
//! yes, the body runs there and then, in the middle of whatever made the
//! change. Nothing here guards against what the body may do.
//!
//! The answers are not part of the world. They follow from it, so after
//! undo or restore they are worked out afresh before the next change.
//!
//! Memories are conditions followed in the same way, for "the lamp was
//! lit". When one stops being true, the turn is written down, and that is
//! part of the world, since nothing else in it would say so.

use crate::matcher::{free_hole, rebuilt};
use crate::vm::{fault, Mode, Signal, Vm};
use crate::world::*;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// Something about the world that can be looked at, and change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Read {
    Variable(u32),
    Property(u32, u32),
    Class(u32),
    Name(u32),
    /// What the links from a thing carry.
    Links(u32),
    /// Which things there are.
    Things,
    /// What has been done, or was so.
    Past,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    // First, so that a rule run by the same change can ask about it
    Memory(usize),
    Watch(usize),
}

/// What is being asked, and the thing it is being asked of if it is asked
/// of each.
type Key = (Source, Option<u32>);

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

    /// Note all that a property depends on, or a class if it has none.
    pub fn looked_up(&mut self, object: u32, property: Option<u32>) {
        if self.reads.is_none() {
            return;
        }
        if let Some(property) = property.filter(|p| self.world.relation(*p).is_some()) {
            return self.looked_at(Read::Property(object, property));
        }
        // Whether a class's article counts depends on whether it was renamed
        if property.is_some_and(|p| self.world.name == Some(p) || self.world.article == Some(p)) {
            self.looked_at(Read::Name(object));
        }
        let mut at = Some(object);
        while let Some(id) = at {
            if let Some(property) = property {
                self.looked_at(Read::Property(id, property));
                if self.world.objects[id as usize].props.contains_key(&property) {
                    return;
                }
            }
            self.looked_at(Read::Class(id));
            at = self.world.objects[id as usize].parent;
        }
    }

    /// Ask a watched condition, noting what it looks at.
    fn ask(&mut self, key: Key) -> Result<bool, Signal> {
        let test = match key.0 {
            Source::Watch(index) => self.world.watches[index].test.clone(),
            Source::Memory(index) => self.world.memories[index].test.clone(),
        };
        let outer_reads = self.reads.replace(BTreeSet::new());
        let outer = (self.world.it.clone(), self.item.take());
        if let Some(object) = key.1 {
            self.world.it = Some(Value::Object(object));
        }
        let result = self.look_at(test);
        (self.world.it, self.item) = outer;
        let reads = std::mem::replace(&mut self.reads, outer_reads).unwrap_or_default();
        let truth = match result.and_then(|value| self.tested(&value)) {
            Ok(truth) => truth,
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

    fn ask_all(&mut self, source: Source) -> Result<(), Signal> {
        let one = match source {
            Source::Watch(index) if self.world.watches[index].each => None,
            Source::Watch(_) => Some(None),
            Source::Memory(index) => self.world.memories[index].only.map(Some),
        };
        if let Some(one) = one {
            self.ask((source, one))?;
        } else {
            for object in 0..self.world.objects.len() as u32 {
                self.ask((source, Some(object)))?;
            }
        }
        Ok(())
    }

    fn sources(&self) -> Vec<Source> {
        (0..self.world.memories.len()).map(Source::Memory).chain((0..self.world.watches.len()).map(Source::Watch)).collect()
    }

    /// Know every answer as it stands. Called before each change, so that
    /// there is something to compare with after it.
    pub fn before_change(&mut self) -> Result<(), Signal> {
        if !self.world.watching || self.watching.is_some() || (self.world.watches.is_empty() && self.world.memories.is_empty()) {
            return Ok(());
        }
        self.watching = Some(Watching::default());
        for source in self.sources() {
            self.ask_all(source)?;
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
            let is = self.ask(key)?;
            match key {
                (Source::Watch(index), object) if is && !was => risen.push((index, object, self.take_named())),
                (Source::Memory(index), Some(object)) if was && !is => {
                    let turn = self.world.turn;
                    Rc::make_mut(&mut self.world.remembered).insert((index, object), turn);
                    self.changed(Read::Past)?;
                }
                _ => {}
            }
        }
        for (index, object, named) in risen {
            let body = self.world.watches[index].body.clone();
            let outer = (self.world.it.clone(), self.item.take());
            if let Some(object) = object {
                self.world.it = Some(Value::Object(object));
            }
            self.put_named(named);
            let result = self.run_in(body, Mode::Assert);
            (self.world.it, self.item) = outer;
            result?;
        }
        Ok(())
    }

    pub fn watch(&mut self, test: Value, body: Value, each: bool) -> Result<(), Signal> {
        self.before_change()?;
        Rc::make_mut(&mut self.world.watches).push(Watch { test, body, each });
        if self.watching.is_some() {
            self.ask_all(Source::Watch(self.world.watches.len() - 1))?;
        }
        Ok(())
    }

    /// Give each condition that asks the past of something a memory, and
    /// put its number where the condition was.
    pub fn remember(&mut self, node: &Rc<Node>) -> Result<Rc<Node>, String> {
        let node = rebuilt(node, &mut |inner| self.remember(inner))?;
        let Node::Call { def, args } = &*node else { return Ok(node) };
        let index = *def;
        let def = self.world.defs[index].clone();
        let own = def.elems.iter().find_map(|e| match e {
            Elem::Hole { name, kind: Kind::Memory } => Some(name),
            _ => None,
        });
        if let Some(own) = own {
            let mut args = args.clone();
            for (_, arg) in args.iter_mut().filter(|(name, _)| name == own) {
                self.world.variables.push(Value::Nothing);
                *arg = Arg::Run(Rc::new(Node::Literal(Value::Variable(self.world.variables.len() as u32 - 1))));
            }
            return Ok(Rc::new(Node::Call { def: index, args }));
        }
        let kept = def.elems.iter().find_map(|e| match e {
            Elem::Hole { name, kind: Kind::Group { kept: true, .. } } => Some(name),
            _ => None,
        });
        let Some(kept) = kept else { return Ok(node) };
        let mut args = args.clone();
        // What it is about comes first
        let only = match args.first() {
            Some((_, Arg::Run(about))) => if let Node::Object(id) = **about { Some(id) } else { None },
            _ => None,
        };
        for (name, arg) in &mut args {
            let (true, Arg::Run(test) | Arg::Unrun(test)) = (name == kept, &*arg) else { continue };
            if let Some(hole) = free_hole(test) {
                return Err(format!("what was so can only be remembered if it is known beforehand, and here it depends on \"{hole}\""));
            }
            let memory = Memory { test: Value::Code(Rc::new(Code::of(test))), only };
            let index = self.world.memories.iter().position(|m| *m == memory).unwrap_or_else(|| {
                Rc::make_mut(&mut self.world.memories).push(memory);
                self.world.memories.len() - 1
            });
            *arg = Arg::Run(Rc::new(Node::Literal(Value::Number(index as i64))));
        }
        let Node::Call { def, .. } = &*node else { return Ok(node) };
        Ok(Rc::new(Node::Call { def: *def, args }))
    }

    /// Whether a memory was true of something on or after a turn.
    pub fn was_so(&mut self, index: usize, object: u32, since: i64) -> Result<bool, Signal> {
        let Some(memory) = self.world.memories.get(index) else { return fault("that isn't something remembered") };
        let test = memory.test.clone();
        self.looked_at(Read::Past);
        self.matching_with(object, test).map(|now| {
            now || self.world.remembered.get(&(index, object)).is_some_and(|turn| *turn >= since)
        })
    }

    /// A thing new in play hasn't become anything yet.
    pub fn created(&mut self, object: u32) -> Result<(), Signal> {
        if self.watching.is_none() {
            return Ok(());
        }
        for source in self.sources() {
            let each = match source {
                Source::Watch(index) => self.world.watches[index].each,
                Source::Memory(index) => self.world.memories[index].only.is_none(),
            };
            if each {
                self.ask((source, Some(object)))?;
            }
        }
        self.changed(Read::Things)
    }
}
