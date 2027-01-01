//! Making a compiled story into one to play. What small patterns mean is
//! put where they are used (see `inline`), and what no one playing it could
//! reach is left out. Most of a small story is the library, and most of
//! that is patterns for reading source.
//!
//! What can be reached is the root patterns, whatever their holes can
//! hold, whatever that runs, and any code kept in a thing, a variable or a
//! watch. A story that can read source while it is played, by `@tokenize`
//! or a hole that takes any phrase, keeps everything.

use crate::code::assemble;
use crate::host::HostCall;
use crate::inline::{again, Inliner};
use crate::vm::Vm;
use crate::world::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

struct Reach<'a> {
    vm: &'a mut Vm,
    /// Unless definitions could still be replaced.
    inliner: Option<Inliner>,
    /// Definitions that could be run, and those that could be matched.
    run: Vec<bool>,
    matched: Vec<bool>,
    /// The bodies of those that have changed.
    bodies: HashMap<usize, Body>,
    codes: HashMap<usize, ChunkRef>,
    groups: BTreeSet<Name>,
    scopes: BTreeSet<Name>,
    packets: HashSet<*const Code>,
    /// Whether anything is looked up by what the source calls it.
    names: bool,
    everything: bool,
    /// Whether something could be replaced in play, by another file or by a
    /// `def` in a block.
    replaces: bool,
}

/// The story to play, from one that has compiled. One for release also says
/// nothing of where in the source anything was.
pub fn pack(world: World, release: bool) -> World {
    packed(&world, release, true, false).or_else(|| packed(&world, release, false, false)).unwrap_or(world)
}

/// The story to play for someone finding out how it works: with every
/// pattern, and nothing put in place of the use of one. It goes the same
/// way as the other.
pub fn whole(world: World) -> World {
    packed(&world, false, false, true).unwrap_or(world)
}

fn packed(world: &World, release: bool, inline: bool, whole: bool) -> Option<World> {
    let count = world.defs.len();
    let mut vm = Vm::new(world.clone());
    let mut inliner = inline.then(Inliner::default);
    if let Some(inliner) = &mut inliner {
        each_value(&mut vm, |vm, value| *value = inliner.value(vm, value));
    }
    let mut reach = Reach {
        inliner,
        run: vec![false; count],
        matched: vec![false; count],
        bodies: HashMap::new(),
        codes: HashMap::new(),
        groups: BTreeSet::new(),
        scopes: BTreeSet::new(),
        packets: HashSet::new(),
        names: false,
        everything: whole,
        replaces: false,
        vm: &mut vm,
    };
    reach.group("root".into());
    reach.group("whitespace".into());
    let mut values = Vec::new();
    each_value(reach.vm, |_, value| values.push(value.clone()));
    values.iter().for_each(|value| reach.value(value));
    if reach.everything {
        (0..count).for_each(|index| reach.def(index));
    }
    if inline && reach.replaces {
        return None;
    }
    let Reach { run, matched, mut bodies, mut codes, groups, scopes, names, everything, .. } = reach;
    let mut world = vm.world;

    let gone: Rc<Def> = Rc::default();
    let no_text: Rc<Vec<Sym>> = Rc::default();
    let defs = world.defs.iter().enumerate().map(|(index, def)| {
        if !everything && !run[index] && !matched[index] {
            return gone.clone();
        }
        let mut def = (**def).clone();
        if let Some(body) = bodies.remove(&index) {
            def.body = body;
        }
        if let Body::Source { text, line, .. } = &mut def.body {
            *text = no_text.clone();
            *line = 0;
        }
        if !everything {
            if !matched[index] {
                def.elems.clear();
                def.guard = None;
            }
            if release {
                def.head.clear();
                def.file = Name::default();
                def.line = 0;
            }
        }
        def.code = codes.remove(&index).map(Some).unwrap_or_default().into();
        def.compiled = Default::default();
        Rc::new(def)
    });
    world.defs = Rc::new(defs.collect());
    world.library = None;
    if !everything {
        Rc::make_mut(&mut world.groups).retain(|name, _| groups.contains(name));
        Rc::make_mut(&mut world.scopes).retain(|name, _| scopes.contains(name));
        world.seen = Rc::default();
        if release && !names {
            world.names = Rc::default();
            world.plurals = Rc::default();
            world.aliases = Rc::default();
        }
    }
    if release {
        world.fixed_dice = false;
    }
    Some(world)
}

/// Do something with every value in the world that isn't in a definition.
fn each_value(vm: &mut Vm, mut work: impl FnMut(&mut Vm, &mut Value)) {
    let mut objects = std::mem::take(&mut vm.world.objects);
    // What it is done with can look at the world, though not at these
    vm.world.objects = objects.clone();
    for object in &mut objects {
        Rc::make_mut(object).props.values_mut().for_each(|v| work(vm, v));
    }
    vm.world.objects = objects;
    let mut variables = vm.world.variables.clone();
    variables.iter_mut().for_each(|v| work(vm, v));
    vm.world.variables = variables;
    let mut cells = vm.world.cells.clone();
    Rc::make_mut(&mut cells).values_mut().for_each(|v| work(vm, v));
    vm.world.cells = cells;
    let mut it = vm.world.it.take();
    it.iter_mut().for_each(|v| work(vm, v));
    vm.world.it = it;
    let mut metas = vm.world.metas.clone();
    for meta in Rc::make_mut(&mut metas) {
        if let Meta::Value(value) = meta {
            work(vm, value);
        }
    }
    vm.world.metas = metas;
    let mut watches = vm.world.watches.clone();
    for watch in Rc::make_mut(&mut watches) {
        work(vm, &mut watch.test);
        work(vm, &mut watch.body);
    }
    vm.world.watches = watches;
    let mut memories = vm.world.memories.clone();
    Rc::make_mut(&mut memories).iter_mut().for_each(|m| work(vm, &mut m.test));
    vm.world.memories = memories;
    let mut deeds = vm.world.deeds.clone();
    Rc::make_mut(&mut deeds).iter_mut().flat_map(|d| &mut d.what).for_each(|v| work(vm, v));
    vm.world.deeds = deeds;
}

impl Reach<'_> {
    fn group(&mut self, name: Name) {
        // Anything can be a phrase
        self.everything |= &*name == "phrase";
        if let Some(def) = self.vm.world.scopes.get(&name).copied() {
            if self.scopes.insert(name) {
                self.def(def);
                self.group("pronoun".into());
            }
        }
        if !self.groups.insert(name) {
            return;
        }
        for index in self.vm.world.groups.get(&name).cloned().unwrap_or_default() {
            self.matched[index] = true;
            let def = self.vm.world.defs[index].clone();
            for elem in &def.elems {
                if let Elem::Hole { kind, .. } = elem {
                    self.kind(kind);
                }
            }
            def.guard.into_iter().for_each(|guard| self.def(guard));
            self.def(index);
        }
    }

    fn kind(&mut self, kind: &Kind) {
        match kind {
            Kind::Group { group, many, each, .. } => {
                self.group(*group);
                if *each {
                    self.group(format!("all-{group}").into());
                    for words in ["everything", "except", "and-more"] {
                        self.group(words.into());
                    }
                }
                if *many {
                    self.group(format!("{group}-end").into());
                }
            }
            // These look through all the phrases there are
            Kind::Quality | Kind::Prefixed | Kind::Fresh | Kind::Block | Kind::Declarations => self.everything = true,
            Kind::Variable | Kind::Property | Kind::Class => self.names = true,
            _ => {}
        }
    }

    fn def(&mut self, index: usize) {
        if std::mem::replace(&mut self.run[index], true) {
            return;
        }
        let def = self.vm.world.defs[index].clone();
        def.when.into_iter().for_each(|when| self.def(when));
        match &def.body {
            Body::Packet(value) => {
                let value = match &mut self.inliner {
                    Some(inliner) => inliner.value(self.vm, value),
                    None => value.clone(),
                };
                self.value(&value);
                self.bodies.insert(index, Body::Packet(value));
            }
            Body::Versions(versions) => versions.iter().for_each(|version| self.def(*version)),
            Body::Source { text, line, group } => {
                let node = match &mut self.inliner {
                    Some(inliner) => inliner.body(self.vm, index),
                    None => self.vm.compiled(index).ok(),
                };
                // Its mistakes, if it has any, have been reported
                let Some(mut node) = node else { return };
                // One in braces is a packet, which is always run
                if &**group == "tail" && self.inliner.is_some() {
                    node = again(&node);
                    self.bodies.insert(index, Body::Source { text: text.clone(), line: *line, group: "phrase".into() });
                }
                self.node(&node);
                self.codes.insert(index, assemble(&node));
            }
        }
    }

    fn value(&mut self, value: &Value) {
        match value {
            Value::Code(code) => {
                if self.packets.insert(Rc::as_ptr(code)) {
                    let node = code.read(None);
                    self.node(&node);
                    let mut env = &code.env;
                    while let Some(frame) = env {
                        frame.values.iter().for_each(|v| self.value(v));
                        env = &frame.parent;
                    }
                }
            }
            Value::Quote { parts: items, .. } | Value::List(items) => items.iter().for_each(|v| self.value(v)),
            _ => {}
        }
    }

    fn node(&mut self, node: &Node) {
        match node {
            Node::Literal(value) => self.value(value),
            Node::Call { def, args } => {
                self.def(*def);
                args.iter().for_each(|(_, Arg::Run(node) | Arg::Unrun(node))| self.node(node));
            }
            Node::Host { name, args } => {
                match name {
                    HostCall::Tokenize => self.everything = true,
                    // One for ordinary code could take the place of what has
                    // been put where it is used
                    HostCall::Define => {
                        self.everything = true;
                        let group = match args.first().map(|group| &**group) {
                            Some(Node::Literal(Value::Text(group))) => Some(group.clone()),
                            // What is in quotes is a template
                            Some(Node::Literal(Value::Quote { parts, .. })) => match parts.iter().collect::<Vec<_>>()[..] {
                                [Value::Text(group)] => Some(group.clone()),
                                _ => None,
                            },
                            _ => None,
                        };
                        self.replaces |= group.is_none_or(|group| group.eq_ignore_ascii_case("phrase"));
                    }
                    HostCall::Use | HostCall::ExecuteSource => (self.everything, self.replaces) = (true, true),
                    HostCall::DeclareVariable | HostCall::DeclareProperty | HostCall::DeclareObject | HostCall::DeclareVerb => self.names = true,
                    _ => {}
                }
                args.iter().for_each(|n| self.node(n));
            }
            Node::Block(nodes) | Node::List(nodes) => nodes.iter().for_each(|n| self.node(n)),
            Node::Named(_, inner) | Node::Deferred(_, inner) | Node::Let(_, inner) | Node::Line(_, inner) => self.node(inner),
            Node::Packed(inner) | Node::Again(inner) | Node::Later(inner) | Node::Once(inner) => self.node(inner),
            Node::Local(_) | Node::Packet(_) | Node::Passed(_) | Node::Place(_) | Node::Object(_) | Node::Variable(_) | Node::Choice { .. } => {}
        }
    }
}
