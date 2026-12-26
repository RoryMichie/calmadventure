//! Looking into a game between its turns, and changing what is found there,
//! for whatever is showing it (Intfic, by way of `glk`). Everything is a
//! tree, whose branches are only made as they are opened. Something can be
//! in many places in it: a thing is inside whatever says where it is, and a
//! pattern is inside every hole that takes it, so there is no bottom.
//!
//! What can be asked is a JSON object with one of these in it:
//!
//! * `open`, a node's key, or `"root"` or `"turn"`. Gives `nodes`, each with
//!   its `key`, its `text`, how many are inside it (`count`), and whether it
//!   can be changed (`edits`), and also whether the story still has every
//!   pattern (`whole`).
//! * `edit`, a node's key. Gives its `text` to edit, what type it `is` and
//!   the `types` it could be, `things`, if it could be one, and which
//!   `thing` it is, if it is one.
//! * `set`, a node's key, with a type (`as`) and `value`, or the number of a
//!   `thing`. Gives the node's new `text`. It is a turn to undo.
//! * `find`, the start of a node's text, to look for outward from a place in
//!   a tree: `among` is the keys at its root, and `way` those from there to
//!   the place. `nth` is how many to pass over. Gives the `way` to the one it
//!   found, or an empty one, and the `levels` there: the nodes inside each
//!   but the last.
//! * `read`, a line. Gives `nodes`, for how it would be read and what came
//!   close, without doing any of it.
//! * `groups`, true. Gives the `groups` that a line can be run in, and
//!   `whole`, as `open` does. If the story can still read ordinary code,
//!   the first is `phrase + declaration`, for anything that could be in
//!   source, and the second is `phrase`.
//! * `execute`, a line, to run as a statement, with the `group` to read it
//!   in, or `phrase` without one. Gives the `text` of what it returned,
//!   empty if that was nothing, and whether anything was `said`. If it
//!   changed anything, it is a turn to undo.
//!
//! If it can't be done, all it gives is `error`.
//!
//! The last turn is a tree as well. Nothing is written down as a game is
//! played: when someone wants to know, the turn is played again on the side,
//! from the same world and with the same dice.

use crate::code::*;
use crate::describe::{cut, Describer};
use crate::file::is_same;
use crate::matcher::{best, find_choice, plain_name, settled, Matcher, Reading};
use crate::pattern::char_of;
use crate::play::Game;
use crate::trace::{Did, Event};
use crate::vm::{fault, Mode, Outcome, Request, Signal, Vm};
use crate::world::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

/// Where a node is. This is all there is to one: the rest is worked out
/// whenever it is asked for.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
enum Key {
    Root,
    Variables,
    Variable(u32),
    Thing(u32),
    /// A thing's property, its own or its class's.
    Held(u32, u32),
    /// The properties a thing could have and hasn't.
    Unset(u32),
    Called(u32),
    Class(u32),
    Link(u32, u32, u32),
    Item(Box<Key>, usize),
    /// What some code or a template comes to at the moment.
    Now(Box<Key>),
    Pile,
    Group(String),
    Pattern(usize),
    Hole(usize, usize),
    Provided(usize),
    /// The patterns that one deploys.
    Deploys(usize),
    /// The last turn, and what was run in it.
    Turn,
    Event(usize),
    /// For the deployment of a pattern: what filled its holes, and one of
    /// them, the patterns it deployed itself, and all it did.
    Holes(usize),
    Filled(usize, usize),
    Deployed(usize),
    Opcodes(usize),
    /// Something `read` found, by its place in `Debugger::lines`.
    Line(usize),
}

#[derive(Default)]
pub(crate) struct Debugger {
    /// The last turn, if anyone has asked about it.
    events: Option<Vec<Event>>,
    /// Whether that was too much to keep all of.
    full: bool,
    lines: Vec<Line>,
}

impl Debugger {
    pub fn new_turn(&mut self) {
        self.events = None;
    }
}

struct Line {
    text: String,
    inside: Vec<Key>,
}

/// The longest a line of the tree gets.
const LONGEST: usize = 300;
/// How many nodes `find` goes through before it gives up.
const MOST_LOOKED_AT: usize = 50_000;
/// How many patterns that nearly fitted a line to tell of.
const NEAREST: usize = 10;

const AUTOMATIC: &str = "automatic";
/// The group of ordinary code.
const PHRASE: &str = "phrase";
/// Not a group, but offered as one: whatever can be a line of source, so
/// that a `def` or a new thing can be tried out as well as ordinary code.
const SOURCE: &str = "phrase + declaration";

/// Whether every pattern of a story is still in it.
fn is_whole(world: &World) -> bool {
    !world.defs.iter().any(|def| def.is_gone())
}

/// Do something that can run code, and leave no sign of it.
fn aside<T>(vm: &mut Vm, work: impl FnOnce(&mut Vm) -> T) -> T {
    let (world, out, named) = (vm.world.clone(), vm.take_output(), vm.take_named());
    let result = work(vm);
    vm.put_named(named);
    (vm.world, vm.out) = (world, out);
    result
}

fn sentence(message: &str) -> String {
    let line = crate::english::capital(message.trim());
    if line.ends_with(['.', '!', '?']) { line } else { format!("{line}.") }
}

/// What is wrong with a line, which has no file to say the line of. Nearly
/// anything can come next in ordinary code, so that isn't said.
fn unread(why: &str, is_phrase: bool) -> String {
    let why = why.trim_start_matches(|c: char| c == ':' || c == ' ' || c.is_ascii_digit());
    let why = why.lines().next().unwrap_or(why);
    sentence(if is_phrase { why.split(" Expected ").next().unwrap_or(why) } else { why })
}

fn told(signal: Signal) -> String {
    if let Signal::Fault(message) = signal { sentence(&message) } else { "That stopped before it was done.".into() }
}

impl Game {
    /// Answer a question. If something changed, this also gives what was
    /// said as it did.
    pub fn debug(&mut self, asked: &Json) -> (Json, Option<String>) {
        let key = |name: &str| asked[name].as_str().map(|text| match text {
            "root" => Ok(Key::Root),
            "turn" => Ok(Key::Turn),
            text => serde_json::from_str::<Key>(text).map_err(|_| "There is no such place.".to_string()),
        });
        let failed = |why: String| (json!({ "error": why }), None);
        if let Some(key) = key("open") {
            return match key {
                Ok(key) => (json!({ "nodes": self.open(&key), "whole": is_whole(&self.vm.world), "full": self.debugger.full }), None),
                Err(why) => failed(why),
            };
        }
        if let Some(key) = key("edit") {
            return key.and_then(|key| self.editing(&key)).map_or_else(failed, |reply| (reply, None));
        }
        if let Some(key) = key("set") {
            return match key.and_then(|key| self.change(&key, asked).map(|said| (key, said))) {
                Ok((key, said)) => (json!({ "text": self.label(&key) }), said),
                Err(why) => failed(why),
            };
        }
        if let Some(line) = asked["read"].as_str() {
            let line = line.to_string();
            self.debugger.lines.clear();
            let (vm, debugger) = (&mut self.vm, &mut self.debugger);
            let keys = aside(vm, |vm| debugger.read(vm, &line));
            return (json!({ "nodes": self.nodes(keys) }), None);
        }
        if asked["groups"] == true {
            return (json!({ "groups": self.groups(), "whole": is_whole(&self.vm.world) }), None);
        }
        if let Some(line) = asked["execute"].as_str() {
            return match self.execute(line, asked["group"].as_str().unwrap_or(PHRASE)) {
                Ok((returned, said)) => (json!({ "text": returned, "said": !said.is_empty() }), Some(said)),
                Err(why) => failed(why),
            };
        }
        if let Some(text) = asked["find"].as_str() {
            let keys = |name: &str| -> Option<Vec<Key>> {
                asked[name].as_array()?.iter().map(|key| serde_json::from_str(key.as_str()?).ok()).collect()
            };
            let (Some(among), Some(way)) = (keys("among"), keys("way")) else { return failed("There is no such place.".into()) };
            let way = self.closest(text, among, &way, asked["nth"].as_u64().unwrap_or(0) as usize);
            let levels: Vec<Vec<Json>> = way.iter().rev().skip(1).rev().map(|key| self.open(key)).collect();
            let way: Vec<String> = way.iter().map(|key| serde_json::to_string(key).unwrap_or_default()).collect();
            return (json!({ "way": way, "levels": levels }), None);
        }
        failed("I don't know how to do that.".into())
    }

    /// The way to a node whose text begins with something, or no way. The
    /// closest is first: those beside where the search is from, going on
    /// from there and round; then what is inside it, and inside each of
    /// those, a level at a time; then the same for each node that it is inside, out to the root.
    /// The tree has no end, but everything has a place of its own in it, so
    /// only what the search is from is followed to somewhere else. A single letter is to go
    /// somewhere else, so where the search is from isn't an answer to one.
    fn closest(&mut self, text: &str, root: Vec<Key>, from: &[Key], nth: usize) -> Vec<Key> {
        let is_letter = text.chars().count() == 1;
        let mut levels = vec![root];
        for key in &from[..from.len().max(1) - 1] {
            levels.push(self.inside(key));
        }
        let mut met: HashSet<Key> = from.iter().cloned().collect();
        let mut found: Vec<Vec<Key>> = Vec::new();
        for (depth, level) in levels.into_iter().enumerate().rev() {
            let start = from.get(depth).and_then(|key| level.iter().position(|other| other == key));
            let is_first = depth + 1 >= from.len();
            // Each with its place in this list of what it is inside
            let mut looked: Vec<(Key, Option<usize>)> = Vec::new();
            let mut left: VecDeque<usize> = VecDeque::new();
            let mut next: Vec<(Key, Option<usize>)> = Vec::new();
            let count = level.len();
            for index in 0..count {
                let key = &level[(start.map_or(0, |start| start + 1) + index) % count];
                // Going round, what is beside it can be what it is inside too
                if met.insert(key.clone()) || is_first {
                    next.push((key.clone(), None));
                }
            }
            loop {
                for (key, inside) in std::mem::take(&mut next) {
                    let is_start = is_first && inside.is_none() && from.last() == Some(&key);
                    let fits = !(is_start && is_letter) && self.label(&key).get(..text.len()).is_some_and(|start| start.eq_ignore_ascii_case(text));
                    looked.push((key, inside));
                    let at = looked.len() - 1;
                    // What it is on is the first to go into
                    if is_start { left.push_front(at) } else { left.push_back(at) }
                    if fits {
                        let mut way = Vec::new();
                        let mut inside = Some(at);
                        while let Some(index) = inside {
                            way.push(looked[index].0.clone());
                            inside = looked[index].1;
                        }
                        way.extend(from[..depth.min(from.len())].iter().rev().cloned());
                        way.reverse();
                        found.push(way);
                        if found.len() > nth {
                            return found.swap_remove(nth);
                        }
                    }
                }
                let Some(at) = left.pop_front().filter(|_| met.len() < MOST_LOOKED_AT) else { break };
                let key = looked[at].0.clone();
                let is_start = is_first && looked[at].1.is_none() && from.last() == Some(&key);
                if !is_start && self.refers(&key) {
                    continue;
                }
                for key in self.inside(&key) {
                    if (is_start || !matches!(key, Key::Item(..)) || !self.refers(&key)) && met.insert(key.clone()) {
                        next.push((key, Some(at)));
                    }
                }
            }
        }
        // After the last is the first again
        if found.is_empty() { Vec::new() } else { found.swap_remove(nth % found.len()) }
    }

    fn open(&mut self, key: &Key) -> Vec<Json> {
        if *key == Key::Turn && self.debugger.events.is_none() {
            self.play_again();
        }
        let inside = self.inside(key);
        self.nodes(inside)
    }

    fn nodes(&mut self, keys: Vec<Key>) -> Vec<Json> {
        keys.iter().map(|key| {
            let count = self.inside(key).len();
            let text = serde_json::to_string(key).unwrap_or_default();
            json!({ "key": text, "text": self.label(key), "count": count, "edits": self.edits(key) })
        }).collect()
    }

    /// Play the last turn over again, on the side, and note all of it.
    fn play_again(&mut self) {
        let mut vm = Vm::new(self.last.before.clone());
        let mut heard = self.last.heard.borrow().clone().into_iter();
        vm.reader = Some(Box::new(move |_| heard.next().flatten()));
        vm.trace = Some(Default::default());
        let _ = match &self.last.line {
            Some(line) => vm.turn(line),
            None => vm.start(self.seed),
        };
        let trace = vm.trace.take().unwrap_or_default();
        (self.debugger.events, self.debugger.full) = (Some(trace.events), trace.full);
    }

    // What is in what

    fn inside(&mut self, key: &Key) -> Vec<Key> {
        let world = &self.vm.world;
        match key {
            Key::Root => {
                let mut keys = vec![Key::Variables];
                keys.extend(members(world, None));
                keys.push(Key::Pile);
                keys
            }
            Key::Variables => {
                let describer = Describer::new(world);
                let mut ids: Vec<u32> = (0..world.variables.len() as u32).collect();
                ids.sort_by_key(|id| (describer.variable(*id).is_none(), describer.variable(*id)));
                ids.into_iter().map(Key::Variable).collect()
            }
            Key::Thing(id) => in_thing(world, *id),
            Key::Class(id) => world.objects.get(*id as usize).and_then(|o| o.parent).map_or(Vec::new(), |class| in_thing(world, class)),
            Key::Unset(id) => unset(world, *id).into_iter().map(|property| Key::Held(*id, property)).collect(),
            Key::Variable(_) | Key::Held(..) | Key::Link(..) | Key::Item(..) | Key::Now(_) => {
                let Some(value) = self.value(key) else { return Vec::new() };
                match value {
                    Value::Object(id) => {
                        let link = link(&self.vm, key).filter(|(from, property, to)| self.vm.world.links.contains_key(&(*from, *property, *to)));
                        link.map(|(from, property, to)| Key::Link(from, property, to)).into_iter().chain(in_thing(&self.vm.world, id)).collect()
                    }
                    Value::List(items) => (0..items.len()).map(|index| Key::Item(Box::new(key.clone()), index)).collect(),
                    value if is_plain(&value) => Vec::new(),
                    Value::Quote { .. } | Value::Code(_) if place(key).is_some() => vec![Key::Now(Box::new(key.clone()))],
                    _ => Vec::new(),
                }
            }
            Key::Called(_) | Key::Provided(_) => Vec::new(),
            Key::Pile => {
                let mut groups: Vec<&str> = world.groups.iter().filter(|(_, defs)| !defs.is_empty()).map(|(name, _)| &**name).collect();
                groups.extend(world.scopes.keys().map(|name| &**name));
                groups.sort_unstable();
                groups.dedup();
                groups.into_iter().map(|name| Key::Group(name.into())).collect()
            }
            Key::Group(name) => self.in_group(name),
            Key::Pattern(index) => {
                let Some(def) = world.defs.get(*index).cloned() else { return Vec::new() };
                let holes = def.elems.iter().filter(|e| matches!(e, Elem::Hole { .. })).count();
                let mut keys: Vec<Key> = (0..holes).map(|hole| Key::Hole(*index, hole)).collect();
                keys.extend(def.guard.map(|_| Key::Provided(*index)));
                keys.extend((!self.deploys(*index).is_empty()).then_some(Key::Deploys(*index)));
                keys
            }
            Key::Hole(index, hole) => match kind(world, *index, *hole) {
                Some(Kind::Group { group, .. }) => {
                    let group = group.to_string();
                    self.in_group(&group)
                }
                _ => Vec::new(),
            },
            Key::Deploys(index) => self.deploys(*index).into_iter().map(Key::Pattern).collect(),
            Key::Turn => self.events().shown(self.events().run(0, usize::MAX)),
            Key::Event(index) => self.events().inside(*index),
            Key::Holes(index) => (0..self.events().deployment(*index).map_or(0, |(_, values)| values.len())).map(|hole| Key::Filled(*index, hole)).collect(),
            Key::Filled(index, hole) => self.events().filled(*index, *hole),
            Key::Deployed(index) => self.events().deployed(*index),
            Key::Opcodes(index) => self.events().opcodes(*index),
            Key::Line(index) => self.debugger.lines.get(*index).map_or(Vec::new(), |line| line.inside.clone()),
        }
    }

    /// Whether what is inside a node has a place of its own elsewhere, or
    /// is only what a thing hasn't got.
    fn refers(&mut self, key: &Key) -> bool {
        match key {
            Key::Class(_) | Key::Unset(_) | Key::Hole(..) | Key::Deploys(_) => true,
            Key::Group(name) => self.vm.world.scopes.contains_key(name.as_str()),
            Key::Variable(_) | Key::Held(..) | Key::Item(..) | Key::Link(..) => matches!(self.value(key), Some(Value::Object(_))),
            _ => false,
        }
    }

    fn events(&self) -> Events<'_> {
        Events(self.debugger.events.as_deref().unwrap_or_default())
    }

    /// The things now in a scope, or the patterns of a group.
    fn in_group(&mut self, name: &str) -> Vec<Key> {
        if self.vm.world.scopes.contains_key(name) {
            let things = aside(&mut self.vm, |vm| vm.scope_things(name)).unwrap_or_default();
            return things.into_iter().map(Key::Thing).collect();
        }
        self.vm.world.groups.get(name).into_iter().flatten().map(|index| Key::Pattern(*index)).collect()
    }

    /// The patterns that one's body deploys.
    fn deploys(&mut self, index: usize) -> Vec<usize> {
        let mut used = Vec::new();
        let Some(def) = self.vm.world.defs.get(index).cloned() else { return used };
        match &def.body {
            Body::Source { .. } => {
                if let Ok(node) = self.vm.compiled(index) {
                    calls(&node, &mut used);
                }
            }
            Body::Packet(Value::Code(code)) => calls(&code.read(None), &mut used),
            Body::Packet(_) => {}
            Body::Versions(versions) => used.extend(versions),
        }
        used
    }

    /// What a node holds, as it is kept, and not run.
    fn value(&mut self, key: &Key) -> Option<Value> {
        let world = &self.vm.world;
        match key {
            Key::Variable(id) => world.variables.get(*id as usize).cloned(),
            Key::Held(id, property) => {
                world.objects.get(*id as usize)?;
                Some(world.property(*id, *property).unwrap_or(Value::Nothing))
            }
            Key::Link(from, property, to) => world.links.get(&(*from, *property, *to)).cloned(),
            Key::Item(list, index) => match self.value(list)? {
                Value::List(items) => items.get(*index).cloned(),
                _ => None,
            },
            Key::Now(key) => self.now(key).ok(),
            _ => None,
        }
    }

    fn now(&mut self, key: &Key) -> Outcome {
        let Some(place) = place(key) else { return fault("this isn't anywhere") };
        aside(&mut self.vm, |vm| {
            vm.matching += 1;
            let result = vm.get(place).and_then(|value| match value {
                Value::Quote { .. } => vm.render(&value).map(|text| Value::Text(text.into())),
                value => Ok(value),
            });
            vm.matching -= 1;
            result
        })
    }

    fn label(&mut self, key: &Key) -> String {
        if let Key::Now(inner) = key {
            let now = self.now(inner);
            return match now {
                Ok(value) => cut(&format!("now, {}", typed(&Describer::new(&self.vm.world), &value)), LONGEST),
                Err(signal) => format!("can't be worked out now: {}", cut(&told(signal), LONGEST)),
            };
        }
        let value = self.value(key);
        let world = &self.vm.world;
        let describer = Describer::new(world);
        let held = |name: &str| match &value {
            Some(value) => format!("{name}, {}", typed(&describer, value)),
            None => format!("{name}, gone"),
        };
        let text = match key {
            Key::Root => "Everything".into(),
            Key::Variables => "variable pile".into(),
            Key::Variable(id) => held(describer.variable(*id).unwrap_or("unnamed")),
            Key::Thing(id) => describer.thing(*id),
            Key::Held(id, property) => {
                let from = whose(world, *id, *property).filter(|owner| owner != id);
                held(&describer.property(*property)) + &from.map_or(String::new(), |owner| format!(", from {}", describer.thing(owner)))
            }
            Key::Unset(_) => "not set".into(),
            Key::Called(id) => format!("also called, {}", world.objects.get(*id as usize).map_or(String::new(), |o| o.aliases.join(", "))),
            Key::Class(id) => {
                let class = world.objects.get(*id as usize).and_then(|o| o.parent);
                format!("class, {}", class.map_or("none".into(), |class| describer.thing(class)))
            }
            Key::Link(..) => held("carrying"),
            Key::Item(_, index) => match &value {
                Some(Value::Object(id)) => describer.thing(*id),
                Some(value) => typed(&describer, value),
                None => format!("{}, gone", index + 1),
            },
            Key::Now(_) => String::new(),
            Key::Pile => "pattern pile".into(),
            Key::Group(name) if world.scopes.contains_key(name.as_str()) => format!("{name}, scope"),
            Key::Group(name) => name.clone(),
            Key::Pattern(index) => describer.pattern(*index) + &describer.whence(*index),
            Key::Hole(index, hole) => {
                let name = holes(world, *index).nth(*hole).map_or("", |(name, _)| name);
                format!("{name}, hole, {}", kind(world, *index, *hole).map_or(String::new(), |kind| describer.kind(kind)))
            }
            Key::Provided(index) => {
                let guard = world.defs.get(*index).and_then(|def| def.guard);
                let node = guard.and_then(|guard| self.vm.compiled(guard).ok());
                format!("provided, {}", node.map_or(String::new(), |node| Describer::new(&self.vm.world).node(&node, &None, 0)))
            }
            Key::Deploys(_) => "deploys".into(),
            Key::Turn => "last turn".into(),
            Key::Event(index) => self.events().label(*index, &describer),
            Key::Holes(_) => "holes".into(),
            Key::Filled(index, hole) => match self.events().deployment(*index) {
                Some((def, values)) => {
                    let name = world.defs.get(def).and_then(|def| def.params.get(*hole)).map_or("", |name| name);
                    format!("{name}: {}", values.get(*hole).map_or("gone".into(), |value| shortly(&describer, value)))
                }
                None => "gone".into(),
            },
            Key::Deployed(_) => "deployed".into(),
            Key::Opcodes(_) => "opcodes".into(),
            Key::Line(index) => self.debugger.lines.get(*index).map_or(String::new(), |line| line.text.clone()),
        };
        cut(&text, LONGEST)
    }

    // Changing things

    fn edits(&mut self, key: &Key) -> bool {
        match key {
            Key::Item(list, _) => self.edits(list),
            key => place(key).is_some(),
        }
    }

    fn types(&self, key: &Key) -> Vec<&'static str> {
        match relation(&self.vm.world, key) {
            Some(true) => vec![AUTOMATIC, "list"],
            Some(false) => vec![AUTOMATIC, "object", "nothing"],
            None => {
                let mut types = vec![AUTOMATIC, "number", "text", "bool", "object", "list", "nothing"];
                if is_whole(&self.vm.world) {
                    types.extend(["template", "closure", "expression"]);
                }
                types
            }
        }
    }

    fn editing(&mut self, key: &Key) -> Result<Json, String> {
        let value = self.value(key).filter(|_| self.edits(key)).ok_or("That can't be changed.")?;
        let text = self.written(&value)?;
        let types = self.types(key);
        let world = &self.vm.world;
        let mut objects: Vec<(u32, &str)> = Vec::new();
        if types.contains(&"object") {
            objects = world.objects.iter().enumerate().map(|(id, object)| (id as u32, object.name.as_str())).collect();
            objects.sort_by_key(|(_, name)| name.to_lowercase());
        }
        let object = if let Value::Object(id) = value { Some(id) } else { None };
        let objects: Vec<Json> = objects.into_iter().map(|(id, name)| json!({ "id": id, "name": name })).collect();
        Ok(json!({ "text": text, "is": value.type_name(), "types": types, "objects": objects, "object": object }))
    }

    /// A value as it would be typed.
    fn written(&self, value: &Value) -> Result<String, String> {
        let describer = Describer::new(&self.vm.world);
        Ok(match value {
            Value::Nothing => String::new(),
            Value::Text(text) => text.to_string(),
            Value::Quote { parts, .. } => describer.quote(parts, 0),
            Value::List(items) => {
                if items.iter().any(|item| matches!(item, Value::List(_) | Value::Code(_) | Value::Quote { .. }) && !is_plain(item)) {
                    return Err("There is code or another list in this one. Open it, and change what is in it instead.".into());
                }
                let lines = items.iter().map(|item| self.written(item)).collect::<Result<Vec<_>, _>>()?;
                if lines.iter().any(|line| line.contains('\n')) {
                    return Err("There is text of more than one line in this list. Open it, and change what is in it instead.".into());
                }
                let text = lines.join("\n");
                // On one line it would be taken for several
                if lines.len() == 1 && text.contains(',') { text + "\n" } else { text }
            }
            value => describer.value(value),
        })
    }

    /// Put something else in a place. Gives what was said because of it, or
    /// nothing if that is what was there.
    fn change(&mut self, key: &Key, asked: &Json) -> Result<Option<String>, String> {
        if self.asking.is_some() {
            return Err("The game is waiting for a file. Choose one first.".into());
        }
        let old = self.value(key).filter(|_| self.edits(key)).ok_or("That can't be changed.")?;
        let before = self.vm.world.clone();
        let result = self.meant(key, &old, asked).and_then(|new| {
            if new == old {
                return Ok(None);
            }
            match self.put(key, new) {
                Err(signal @ Signal::Fault(_)) => Err(told(signal)),
                result => Ok(Some(result)),
            }
        });
        match result {
            Err(why) => {
                self.vm.replace_world(before);
                self.vm.take_output();
                Err(why)
            }
            Ok(None) => Ok(None),
            Ok(Some(result)) => {
                self.keep(before);
                Ok(Some(self.finish(result.map(|_| Value::Nothing))))
            }
        }
    }

    fn put(&mut self, key: &Key, value: Value) -> Result<(), Signal> {
        if let Some(place) = place(key) {
            return self.vm.set(place, value);
        }
        let Key::Item(list, index) = key else { return fault("that can't be changed") };
        let Some(Value::List(mut items)) = self.value(list) else { return fault("that isn't in a list any more") };
        let within = Rc::make_mut(&mut items);
        if value == Value::Nothing {
            within.remove(*index);
        } else if let Some(item) = within.get_mut(*index) {
            *item = value;
        }
        self.put(list, Value::List(items))
    }

    /// What was typed for a place, as a value.
    fn meant(&mut self, key: &Key, old: &Value, asked: &Json) -> Result<Value, String> {
        let text = asked["value"].as_str().unwrap_or("");
        let wanted = asked["as"].as_str().unwrap_or(AUTOMATIC);
        if !self.types(key).contains(&wanted) {
            return Err(match wanted {
                "template" | "closure" | "expression" if !is_whole(&self.vm.world) => "This story was compiled without debug tools, so it can't read anything new. It can be text instead.".into(),
                _ => format!("This can't be a {wanted} here."),
            });
        }
        if let (Some(id), "object" | AUTOMATIC) = (asked["object"].as_u64(), wanted) {
            return if (id as usize) < self.vm.world.objects.len() { Ok(Value::Object(id as u32)) } else { Err("There is no such object.".into()) };
        }
        let same = |was: &Value| self.written(was).is_ok_and(|written| written == text);
        if wanted == AUTOMATIC && same(old) {
            return Ok(old.clone());
        }
        let wanted = match (wanted, relation(&self.vm.world, key), old) {
            (AUTOMATIC, Some(true), _) | (AUTOMATIC, None, Value::List(_)) => "list",
            (AUTOMATIC, Some(false), _) => if text.trim().is_empty() { "nothing" } else { "object" },
            (AUTOMATIC, None, Value::Text(_)) => "text",
            (AUTOMATIC, None, Value::Quote { .. }) => if is_whole(&self.vm.world) { "template" } else { "text" },
            (AUTOMATIC, None, Value::Code(_)) if is_whole(&self.vm.world) => "closure",
            _ => wanted,
        };
        Ok(match wanted {
            AUTOMATIC => self.guess(text),
            "number" => Value::Number(text.trim().parse().map_err(|_| format!("{} isn't a whole number.", if text.trim().is_empty() { "Nothing" } else { text.trim() }))?),
            "bool" => match text.trim().to_lowercase().as_str() {
                "true" | "yes" => Value::Bool(true),
                "false" | "no" => Value::Bool(false),
                _ => return Err("A bool has to be true or false.".into()),
            },
            "text" => Value::Text(text.into()),
            "nothing" => Value::Nothing,
            "object" if text.trim().is_empty() => return Err("It needs the name of an object.".into()),
            "object" => self.find(text)?.ok_or_else(|| format!("There is nothing called {}.", text.trim()))?,
            "list" => {
                // Those that weren't touched stay as they are, whatever they
                // look like
                let known: Vec<(String, Value)> = match old {
                    Value::List(items) => items.iter().filter_map(|item| Some((self.written(item).ok()?, item.clone()))).collect(),
                    _ => Vec::new(),
                };
                let only_things = relation(&self.vm.world, key) == Some(true);
                let lines = text.split(if text.contains('\n') { '\n' } else { ',' }).map(str::trim).filter(|line| !line.is_empty());
                let mut items = Vec::new();
                for line in lines {
                    items.push(match known.iter().find(|(written, _)| written == line) {
                        Some((_, item)) => item.clone(),
                        None if only_things => self.find(line)?.ok_or_else(|| format!("There is nothing called {line}."))?,
                        None => self.guess(line),
                    });
                }
                Value::list(items)
            }
            "template" => self.source(&format!("\"{text}\""), true)?,
            "closure" => self.source(text, false)?,
            _ => self.source(text, true)?,
        })
    }

    /// A thing by its name. Two with the same one can only be chosen from
    /// the list.
    fn find(&self, name: &str) -> Result<Option<Value>, String> {
        let name = plain_name(name);
        let world = &self.vm.world;
        if let Some(Entity::Object(id)) = world.names.get(&name) {
            return Ok(Some(Value::Object(*id)));
        }
        let mut found = (0..world.objects.len()).filter(|id| {
            let object = &world.objects[*id];
            plain_name(&object.name) == name || object.aliases.iter().any(|alias| plain_name(alias) == name)
        });
        match (found.next(), found.next()) {
            (Some(_), Some(_)) => Err(format!("More than one object is called {name}. Choose which from the list of objects.")),
            (Some(id), None) => Ok(Some(Value::Object(id as u32))),
            _ => Ok(None),
        }
    }

    fn guess(&self, text: &str) -> Value {
        let word = text.trim();
        if let Ok(number) = word.parse() {
            return Value::Number(number);
        }
        match word {
            "" | "nothing" => Value::Nothing,
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            word => self.find(word).ok().flatten().unwrap_or_else(|| Value::Text(text.into())),
        }
    }

    /// Something typed as it would be in source: what it comes to, or a
    /// closure of it.
    fn source(&mut self, text: &str, run: bool) -> Result<Value, String> {
        let stream = self.vm.read_source(text.trim());
        let node = self.reading(stream, PHRASE, false)?;
        if run { self.vm.eval(&node, Mode::Evaluate).map_err(told) } else { Ok(Value::Code(Rc::new(Code::of(&node)))) }
    }

    /// The one reading of a stream in a group. If it is to run at once, it
    /// is read as a command is, and guards can look at the world.
    fn reading(&mut self, mut stream: Vec<Sym>, group: &str, runs_now: bool) -> Result<Rc<Node>, String> {
        let vm = &mut self.vm;
        stream.push('\n' as Sym);
        let mut matcher = Matcher::new(Rc::new(stream), Vec::new());
        matcher.runs_now = runs_now;
        matcher.only(vm, 0);
        vm.whole(&mut matcher, 0, &group.into(), 0, "", 1).map_err(|why| unread(&why, group == PHRASE))
    }

    // Running a line

    /// The groups that a line can be run in, after the choice of all that
    /// source can have in it, and then ordinary code.
    fn groups(&self) -> Vec<&str> {
        let mut groups: Vec<&str> = self.vm.world.groups.iter().filter(|(_, defs)| !defs.is_empty()).map(|(name, _)| &**name).collect();
        groups.sort_unstable_by_key(|name| (*name != PHRASE, *name));
        if groups.first() == Some(&PHRASE) {
            groups.insert(0, SOURCE);
        }
        groups
    }

    /// Run a line as a statement, read with the patterns of a group. Gives
    /// what it returned, if anything, and what was said.
    fn execute(&mut self, line: &str, group: &str) -> Result<(String, String), String> {
        if self.asking.is_some() {
            return Err("The game is waiting for a file. Choose one first.".into());
        }
        if !self.groups().contains(&group) {
            return Err(if [SOURCE, PHRASE].contains(&group) { "This story was compiled without debug tools, so it can't read any code.".into() } else { format!("There is no group called {group}.") });
        }
        let before = self.vm.world.clone();
        let result = if group == SOURCE {
            self.vm.run_in_play(line.trim()).map_err(|why| unread(&why, true))
        } else {
            let stream = self.vm.read_source(line.trim());
            self.reading(stream.clone(), group, true).and_then(|node| {
                // What asks for the line it is in gets this one
                let outer = std::mem::replace(&mut self.vm.stream, Rc::new(stream));
                let result = self.vm.eval(&node, Mode::Assert);
                self.vm.stream = outer;
                match result {
                    Err(signal @ Signal::Fault(_)) => Err(told(signal)),
                    result => Ok(result),
                }
            })
        };
        let result = match result {
            Ok(result) => result,
            Err(why) => {
                self.vm.replace_world(before);
                self.vm.take_output();
                return Err(why);
            }
        };
        let returned = match &result {
            Ok(Value::Nothing) | Err(_) => String::new(),
            Ok(value) => typed(&Describer::new(&self.vm.world), value),
        };
        // Undo should have something to take back, and an undo that was run
        // here is not to take back itself
        if !matches!(result, Err(Signal::Host(_))) && !is_same(&before, &self.vm.world) {
            self.keep(before);
        }
        Ok((returned, self.finish(result)))
    }
}

// Things

/// The things whose class is this one, or that have none.
fn members(world: &World, class: Option<u32>) -> Vec<Key> {
    let mut ids: Vec<usize> = (0..world.objects.len()).filter(|id| world.objects[*id].parent == class).collect();
    ids.sort_by_key(|id| world.objects[*id].name.to_lowercase());
    ids.into_iter().map(|id| Key::Thing(id as u32)).collect()
}

/// The thing or class that a property of a thing is read from.
fn whose(world: &World, id: u32, property: u32) -> Option<u32> {
    if world.name == Some(property) {
        return Some(id);
    }
    // Its class's may not be about it
    if world.article == Some(property) {
        world.property(id, property)?;
    }
    let only_own = world.relation(property).is_some();
    let mut at = Some(id);
    while let Some(id) = at {
        let object = world.objects.get(id as usize)?;
        if object.props.contains_key(&property) {
            return Some(id);
        }
        at = object.parent.filter(|_| !only_own);
    }
    None
}

fn in_thing(world: &World, id: u32) -> Vec<Key> {
    let Some(object) = world.objects.get(id as usize) else { return Vec::new() };
    let mut properties: Vec<u32> = object.props.keys().copied().collect();
    let mut class = object.parent;
    while let Some(object) = class.and_then(|id| world.objects.get(id as usize)) {
        let more: Vec<u32> = object.props.keys().copied().filter(|p| !properties.contains(p) && world.relation(*p).is_none()).collect();
        properties.extend(more);
        class = object.parent;
    }
    properties.retain(|property| whose(world, id, *property).is_some());
    let mut keys: Vec<Key> = world.name.into_iter().chain(properties).map(|property| Key::Held(id, property)).collect();
    if !object.aliases.is_empty() {
        keys.push(Key::Called(id));
    }
    if object.parent.is_some() {
        keys.push(Key::Class(id));
    }
    if !unset(world, id).is_empty() {
        keys.push(Key::Unset(id));
    }
    keys.extend(members(world, Some(id)));
    keys
}

fn unset(world: &World, id: u32) -> Vec<u32> {
    // An exit is a property once some room has one
    let things = world.relations.iter().flat_map(|relation| relation.ends).filter(|end| *end >= OBJECT_KEYS);
    let mut all: Vec<u32> = (0..world.properties.len() as u32).chain(things).collect();
    // Nobody named these: they are the other end of one that is here too
    all.retain(|property| *property >= OBJECT_KEYS || !world.properties[*property as usize].starts_with("inverse of "));
    all.retain(|property| whose(world, id, *property).is_none() && world.misfit(id, *property).is_none());
    all
}

/// Where a node's value is kept, unless it is only part of one.
fn place(key: &Key) -> Option<Place> {
    match key {
        Key::Variable(id) => Some(Place::Variable(*id)),
        Key::Held(id, property) => Some(Place::Property(*id, *property)),
        Key::Link(from, property, to) => Some(Place::Link(*from, *property, *to)),
        _ => None,
    }
}

/// Whether a node is an end of a relation, which can only have things, and
/// if so whether it can have many.
fn relation(world: &World, key: &Key) -> Option<bool> {
    match key {
        Key::Held(_, property) => world.relation(*property).map(|(relation, end)| relation.many[end]),
        Key::Item(list, _) => relation(world, list).map(|_| false),
        _ => None,
    }
}

/// The link that a node is one end of.
fn link(vm: &Vm, key: &Key) -> Option<(u32, u32, u32)> {
    let to = |id: u32, property: u32, value: Option<Value>| match value {
        Some(Value::Object(other)) => match vm.link_place(id, property, other) {
            Ok(Place::Link(from, property, to)) => Some((from, property, to)),
            _ => None,
        },
        _ => None,
    };
    match key {
        Key::Held(id, property) => to(*id, *property, vm.world.property(*id, *property)),
        Key::Item(list, index) => match (&**list, vm) {
            (Key::Held(id, property), vm) => match vm.world.property(*id, *property) {
                Some(Value::List(items)) => to(*id, *property, items.get(*index).cloned()),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// Whether a value is a template with nothing in it but text.
fn is_plain(value: &Value) -> bool {
    matches!(value, Value::Quote { parts, .. } if parts.iter().all(|part| matches!(part, Value::Text(_))))
}

/// A value and its type.
fn typed(describer: &Describer, value: &Value) -> String {
    match value {
        Value::Nothing => "nothing".into(),
        value => format!("{}, {}", value.type_name(), describer.value(value)),
    }
}

/// A value within a line of the log.
fn shortly(describer: &Describer, value: &Value) -> String {
    match value {
        Value::Text(text) => format!("\"{}\"", cut(text, 60)),
        value => cut(&describer.value(value), 60),
    }
}

// Patterns

fn holes(world: &World, index: usize) -> impl Iterator<Item = (&str, &Kind)> {
    let elems = world.defs.get(index).map_or(&[][..], |def| &def.elems);
    elems.iter().filter_map(|elem| if let Elem::Hole { name, kind } = elem { Some((&**name, kind)) } else { None })
}

fn kind(world: &World, index: usize, hole: usize) -> Option<&Kind> {
    holes(world, index).nth(hole).map(|(_, kind)| kind)
}

/// Each definition some code calls, once.
fn calls(node: &Node, found: &mut Vec<usize>) {
    match node {
        Node::Literal(value) => value_calls(value, found),
        Node::Call { def, args } => {
            if !found.contains(def) {
                found.push(*def);
            }
            args.iter().for_each(|(_, Arg::Run(node) | Arg::Unrun(node))| calls(node, found));
        }
        Node::Host { args: nodes, .. } | Node::Block(nodes) | Node::List(nodes) => nodes.iter().for_each(|n| calls(n, found)),
        Node::Named(_, inner) | Node::Deferred(_, inner) | Node::Let(_, inner) | Node::Line(_, inner) => calls(inner, found),
        Node::Packed(inner) | Node::Again(inner) | Node::Later(inner) | Node::Once(inner) => calls(inner, found),
        _ => {}
    }
}

fn value_calls(value: &Value, found: &mut Vec<usize>) {
    match value {
        Value::Code(code) => calls(&code.read(None), found),
        Value::Quote { parts: items, .. } | Value::List(items) => items.iter().for_each(|v| value_calls(v, found)),
        _ => {}
    }
}

// The last turn

struct Events<'a>(&'a [Event]);

impl Events<'_> {
    /// Each thing run between two places, without what was run for it.
    fn run(&self, from: usize, to: usize) -> Vec<usize> {
        let mut found = Vec::new();
        let mut at = from;
        while at < to.min(self.0.len()) {
            found.push(at);
            at = self.0[at].end.max(at + 1);
        }
        found
    }

    fn within(&self, index: usize) -> Vec<usize> {
        self.0.get(index).map_or(Vec::new(), |event| self.run(index + 1, event.end))
    }

    fn op(&self, index: usize) -> Option<u8> {
        match &self.0.get(index)?.did {
            Did::Op(chunk, at) => chunk.bytes.get(*at as usize).copied(),
            _ => None,
        }
    }

    /// What there is to see of some things that were run. An instruction
    /// that only holds others is no use to anyone, so what it holds is in
    /// its place.
    fn shown(&self, events: Vec<usize>) -> Vec<Key> {
        let mut keys = Vec::new();
        for index in events {
            match self.op(index) {
                Some(BLOCK | LETS | KNOWING | DEFERRED | AGAIN | ONCE | LATER) if !matches!(self.0[index].came, Some(Err(Signal::Fault(_))) if self.within(index).is_empty()) => {
                    keys.extend(self.shown(self.within(index)));
                }
                _ => keys.push(Key::Event(index)),
            }
        }
        keys
    }

    /// The call that an instruction to make one came to.
    fn called(&self, index: usize) -> Option<usize> {
        if self.op(index) != Some(CALL) {
            return None;
        }
        self.within(index).pop().filter(|last| matches!(self.0[*last].did, Did::Call(..)))
    }

    /// What was run to fill the holes of something, and then the rest.
    fn parted(&self, index: usize) -> (Vec<usize>, Vec<usize>) {
        let mut within = self.within(index);
        if self.op(index) == Some(CALL) {
            let call = self.called(index);
            within.retain(|other| Some(*other) != call);
            return (within, call.map_or(Vec::new(), |call| self.within(call)));
        }
        let Some(Did::Op(chunk, at)) = self.0.get(index).map(|event| &event.did) else { return (Vec::new(), within) };
        let mut at = *at as usize;
        let op = chunk.byte(&mut at);
        if op < HOST || crate::host::HostCall::ALL[(op - HOST) as usize].is_form() {
            return (Vec::new(), within);
        }
        let rest = within.split_off(chunk.count(&mut at).min(within.len()));
        (within, rest)
    }

    /// The pattern that was deployed, if that is what this was, and what
    /// was in its holes.
    fn deployment(&self, index: usize) -> Option<(usize, &[Value])> {
        match &self.0.get(self.called(index).unwrap_or(index))?.did {
            Did::Call(def, values) => Some((*def, values)),
            _ => None,
        }
    }

    /// The deployments in some of what was run, with no opcodes between,
    /// and without those inside them.
    fn deployments(&self, events: Vec<usize>, found: &mut Vec<Key>) {
        for index in events {
            if self.op(index) == Some(CALL) || self.deployment(index).is_some() {
                // One that only made a closure, as braces do, has done
                // nothing yet. What it holds is here if it is run
                let is_closure = matches!(self.0[index].came, Some(Ok(Value::Code(_))));
                if !is_closure || !self.deployed(index).is_empty() {
                    found.push(Key::Event(index));
                }
            } else {
                self.deployments(self.within(index), found);
            }
        }
    }

    fn deployed(&self, index: usize) -> Vec<Key> {
        let mut found = Vec::new();
        self.deployments(self.parted(index).1, &mut found);
        found
    }

    fn opcodes(&self, index: usize) -> Vec<Key> {
        self.shown(self.parted(index).1)
    }

    /// Whether what this came to is all there is to say about it.
    fn is_plain(&self, index: usize) -> bool {
        match self.op(index) {
            Some(HOLE) => self.within(index).is_empty(),
            Some(op) => op <= OBJECT || matches!(op, HELD | PASSED | PLACE | PACKET),
            None => false,
        }
    }

    /// What was run to work out what goes in a hole.
    fn filled(&self, index: usize, hole: usize) -> Vec<Key> {
        let holes = self.parted(index).0;
        // There is nothing to go by if the log was cut short
        let count = self.deployment(index).map_or(0, |(_, values)| values.len());
        let Some(from) = holes.get(hole).copied().filter(|from| holes.len() == count && !self.is_plain(*from)) else { return Vec::new() };
        let mut found = Vec::new();
        self.deployments(vec![from], &mut found);
        if found.is_empty() { self.shown(vec![from]) } else { found }
    }

    fn inside(&self, index: usize) -> Vec<Key> {
        let Some(event) = self.0.get(index) else { return Vec::new() };
        let deployment = self.deployment(index);
        let is_stage = matches!(event.did, Did::Stage(_));
        if deployment.is_none() && !is_stage {
            let (mut run, rest) = self.parted(index);
            run.retain(|i| !self.is_plain(*i));
            return self.shown(run).into_iter().chain(self.shown(rest)).collect();
        }
        let (deployed, opcodes) = (self.deployed(index), self.opcodes(index));
        let mut keys = Vec::new();
        if deployment.is_some_and(|(_, values)| !values.is_empty()) {
            keys.push(Key::Holes(index));
        }
        let is_same = deployed == opcodes;
        if is_stage {
            keys.extend(deployed);
        } else if !deployed.is_empty() {
            keys.push(Key::Deployed(index));
        }
        if !is_same {
            keys.push(Key::Opcodes(index));
        }
        keys
    }

    fn label(&self, index: usize, describer: &Describer) -> String {
        let Some(event) = self.0.get(index) else { return "gone".into() };
        let short = |value: &Value| shortly(describer, value);
        let mut place = String::new();
        let mut answers = true;
        let call = |def: usize, values: &[Value], place: &mut String| {
            *place = describer.whence(def);
            describer.called(def, &values.iter().map(short).collect::<Vec<_>>())
        };
        let what = match &event.did {
            Did::Stage(name) => {
                answers = false;
                name.to_string()
            }
            Did::Call(def, values) => call(*def, values, &mut place),
            Did::Op(chunk, at) => {
                let mut at = *at as usize;
                let op = chunk.byte(&mut at);
                match (op, self.called(index).map(|call| &self.0[call].did)) {
                    (_, Some(Did::Call(def, values))) => call(*def, values, &mut place),
                    (CALL, _) => call(chunk.count(&mut at), &[], &mut place),
                    (NOTHING | FALSE | TRUE | NUMBER | VALUE | OBJECT, _) => {
                        answers = false;
                        event.came.as_ref().and_then(|came| came.as_ref().ok()).map_or(String::new(), |value| match value {
                            Value::Nothing => "nothing".into(),
                            value => format!("{} {}", value.type_name(), short(value)),
                        })
                    }
                    (VARIABLE, _) => format!("variable {}", describer.value(&Value::Variable(chunk.number(&mut at) as u32))),
                    (HOLE | PLACE, _) => format!("{} {}", if op == HOLE { "hole" } else { "place of" }, chunk.name(&mut at)),
                    (HELD | PASSED, _) => {
                        at += 1;
                        format!("closure of hole {}", chunk.name(&mut at))
                    }
                    (LET, _) => format!("let {}", chunk.name(&mut at)),
                    (LIST, _) => "list".into(),
                    (PACKET, _) => "closure".into(),
                    (BLOCK..HOST, _) => "block".into(),
                    _ => {
                        let name = crate::host::HostCall::ALL[(op - HOST) as usize].name();
                        let given: Vec<String> = event.given.iter().map(short).collect();
                        if given.is_empty() { format!("@{name}") } else { format!("@{name} {}", given.join(", ")) }
                    }
                }
            }
        };
        let came = match &event.came {
            Some(Ok(Value::Nothing)) => String::new(),
            // It is usually what the line has said already
            Some(Ok(Value::Code(_))) if answers => ", returned a closure".into(),
            Some(Ok(value)) if answers => format!(", returned {}", short(value)),
            Some(Err(Signal::Fault(why))) => format!(", goes wrong: {}", why.lines().next().unwrap_or("")),
            Some(Err(Signal::Stop)) => ", stops".into(),
            Some(Err(Signal::Return(_, Value::Nothing))) => ", leaves".into(),
            Some(Err(Signal::Return(_, value))) => format!(", leaves with {}", short(value)),
            Some(Err(Signal::Host(request))) => format!(", asks to {}", match request {
                Request::Undo => "undo",
                Request::Restart => "restart",
                Request::Quit => "quit",
                Request::Save => "save",
                Request::Restore => "restore",
            }),
            _ => String::new(),
        };
        what + &came + &place
    }
}

// Reading a line without doing it

impl Debugger {
    fn line(&mut self, text: String, inside: Vec<Key>) -> Key {
        self.lines.push(Line { text: cut(&text, LONGEST), inside });
        Key::Line(self.lines.len() - 1)
    }

    fn read(&mut self, vm: &mut Vm, line: &str) -> Vec<Key> {
        let start = vm.world.meta("command-start");
        let mut stream = vec![start];
        stream.extend(chars(line.trim()));
        stream.push(vm.world.meta("command-end"));
        let stream = Rc::new(stream);
        let mut matcher = Matcher::new(stream.clone(), Vec::new());
        matcher.runs_now = true;
        matcher.within(0, stream.len());
        let found = matcher.group(vm, 0, &"root".into(), 0);
        let whole: Vec<Reading> = found.iter().filter(|r| r.end == stream.len()).cloned().collect();
        let mut keys = Vec::new();
        if let Some(Signal::Fault(why)) = matcher.fault.take() {
            keys.push(self.line(format!("goes wrong: {why}"), Vec::new()));
        }
        let chosen = best(0, &whole).map(|reading| command(&vm.world, &settled(&vm.world, &reading.node)));
        match &chosen {
            None => keys.push(self.line("Nothing reads this".into(), Vec::new())),
            Some(node) => match find_choice(node) {
                Some(Node::Choice { options, .. }) => {
                    let inside = options.iter().map(|option| self.tree(&vm.world, "", option)).collect();
                    keys.push(self.line("Could mean more than one thing".into(), inside));
                }
                _ => keys.push(self.tree(&vm.world, "Read as ", node)),
            },
        }
        let (fit, near) = self.others(vm, &stream, start);
        let winner = fit.iter().map(|(_, reading)| reading.score).max_by_key(|score| score.rank());
        let mut lost = Vec::new();
        let used = match chosen.as_deref() {
            Some(Node::Call { def, .. }) if fit.iter().any(|(index, _)| index == def) => Some(*def),
            _ => None,
        };
        for (index, reading) in &fit {
            let why = winner.and_then(|winner| reading.score.beaten_by(winner));
            let why = why.or_else(|| used.filter(|used| used != index).map(|_| "the other is newer".into()));
            let is_chosen = why.is_none();
            if !is_chosen || fit.len() > 1 && chosen.is_none() {
                let describer = Describer::new(&vm.world);
                let text = format!("{}{}", describer.pattern(*index), describer.whence(*index));
                lost.push(self.line(format!("{text}: {}", why.unwrap_or_else(|| "nothing is better".into())), Vec::new()));
            }
        }
        if !lost.is_empty() {
            keys.push(self.line("Fits too, but loses".into(), lost));
        }
        let near: Vec<Key> = near.into_iter().map(|text| self.line(text, Vec::new())).collect();
        if !near.is_empty() {
            keys.push(self.line("Nearly fits".into(), near));
        }
        keys
    }

    /// Every pattern a command could be, tried by itself: those that fit,
    /// and what stopped the ones that came closest.
    fn others(&mut self, vm: &mut Vm, stream: &Rc<Vec<Sym>>, start: Sym) -> (Vec<(usize, Reading)>, Vec<String>) {
        // What a command is, is up to the story: root patterns that begin
        // one, and whatever is in their holes
        let mut tried: Vec<(usize, usize, usize)> = Vec::new();
        for index in vm.world.groups.get("root").cloned().unwrap_or_default() {
            let def = vm.world.defs[index].clone();
            let elems: Vec<&Elem> = def.elems.iter().filter(|e| **e != Elem::Space).collect();
            match elems[..] {
                [Elem::Meta(first), Elem::Hole { kind: Kind::Group { group, .. }, .. }, Elem::Meta(_)] if *first == start => {
                    let within = vm.world.groups.get(group).cloned().unwrap_or_default();
                    // One that begins with its own group is only found by
                    // growing it
                    let grows = |i: &usize| matches!(vm.world.defs[*i].elems.first(), Some(Elem::Hole { kind: Kind::Group { group: first, .. }, .. }) if first == group);
                    tried.extend(within.into_iter().filter(|i| !grows(i)).map(|i| (i, 1, stream.len() - 1)));
                }
                [Elem::Meta(first), ..] if *first == start => tried.push((index, 0, stream.len())),
                _ => {}
            }
        }
        let (mut fit, mut near) = (Vec::new(), Vec::new());
        for (index, from, to) in tried {
            let mut matcher = Matcher::new(stream.clone(), Vec::new());
            matcher.runs_now = true;
            let mut matcher = matcher.thorough();
            let found = matcher.alone(vm, index, from);
            let whole = found.into_iter().filter(|r| matcher.skip_blank(vm, r.end) == to).max_by_key(|r| r.score.rank());
            let reached = matcher.far.at;
            if let Some(reading) = whole {
                fit.push((index, reading));
            } else if reached > 1 {
                near.push((reached, index, matcher.far.wanted));
            }
        }
        near.sort_by_key(|(reached, ..)| std::cmp::Reverse(*reached));
        near.truncate(NEAREST);
        let describer = Describer::new(&vm.world);
        let near = near.into_iter().map(|(reached, index, mut wanted)| {
            // A kind of thing says more than each of the words for one
            wanted.sort_by_key(|wanted| !wanted.starts_with("something"));
            wanted.truncate(5);
            wanted.iter_mut().filter(|wanted| *wanted == ",").for_each(|wanted| *wanted = "a comma".into());
            let rest: String = stream[reached..].iter().filter_map(|c| char_of(*c)).collect();
            let stopped = if rest.trim().is_empty() { "ran out".into() } else { format!("stopped at \"{}\"", rest.trim()) };
            let wanted = if wanted.is_empty() { "the end".into() } else { wanted.join(", or ") };
            format!("{}{}: {stopped}, and wanted {wanted}", describer.pattern(index), describer.whence(index))
        });
        (fit, near.collect())
    }

    /// What some code was read as, with what is in each hole inside it.
    fn tree(&mut self, world: &World, before: &str, node: &Rc<Node>) -> Key {
        let mut node = node;
        while let Node::Line(_, inner) | Node::Once(inner) = &**node {
            node = inner;
        }
        let describer = Describer::new(world);
        let mut text = format!("{before}{}", describer.node(node, &None, 0));
        let mut inside = Vec::new();
        if let Node::Call { def, args } = &**node {
            text += &describer.whence(*def);
            inside.push(self.line(format!("pattern, {}", describer.pattern(*def)), Vec::new()));
            for (name, Arg::Run(arg) | Arg::Unrun(arg)) in args {
                inside.push(self.tree(world, &format!("{name}: "), arg));
            }
        }
        self.line(text, inside)
    }
}

/// The command in a line that has been read, without what says it is one.
fn command(world: &World, node: &Rc<Node>) -> Rc<Node> {
    if let Node::Call { def, args } = &**node {
        if let (Some(Elem::Meta(_)), [(_, Arg::Run(inner) | Arg::Unrun(inner))]) = (world.defs[*def].elems.first(), &args[..]) {
            return inner.clone();
        }
    }
    node.clone()
}
