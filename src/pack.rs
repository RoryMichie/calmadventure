//! Leaving out of a compiled story what no one playing it could reach.
//! Most of a small story is the library, and most of that is patterns for
//! reading source.
//!
//! What can be reached is the root patterns, whatever their holes can
//! hold, whatever that runs, and any code kept in a thing, a variable or a
//! watch. A story that can read source while it is played, by `@compile`
//! or a hole that takes any phrase, keeps everything.

use crate::host::HostCall;
use crate::vm::Vm;
use crate::world::*;
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

struct Reach<'a> {
    vm: &'a mut Vm,
    /// Definitions that could be run, and those that could be matched.
    run: Vec<bool>,
    matched: Vec<bool>,
    groups: BTreeSet<Name>,
    scopes: BTreeSet<Name>,
    packets: HashSet<*const Code>,
    /// Whether anything is looked up by what the source calls it.
    names: bool,
    everything: bool,
}

/// The story to play, from one that has compiled. One for release also says
/// nothing of where in the source anything was.
pub fn pack(world: World, release: bool) -> World {
    let count = world.defs.len();
    let mut vm = Vm::new(world);
    let mut reach = Reach {
        run: vec![false; count],
        matched: vec![false; count],
        groups: BTreeSet::new(),
        scopes: BTreeSet::new(),
        packets: HashSet::new(),
        names: false,
        everything: false,
        vm: &mut vm,
    };
    reach.group("root".into());
    reach.group("blank".into());
    reach.kept();
    if reach.everything {
        (0..count).for_each(|index| reach.def(index));
    }
    let Reach { run, matched, groups, scopes, names, everything, .. } = reach;
    let mut world = vm.world;

    let gone: Rc<Def> = Rc::default();
    let no_text: Rc<Vec<Sym>> = Rc::default();
    let defs = world.defs.iter().enumerate().map(|(index, def)| {
        if !everything && !run[index] && !matched[index] {
            return gone.clone();
        }
        let mut def = (**def).clone();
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
        def.compiled = Default::default();
        Rc::new(def)
    });
    world.defs = Rc::new(defs.collect());
    if !everything {
        Rc::make_mut(&mut world.groups).retain(|name, _| groups.contains(name));
        Rc::make_mut(&mut world.scopes).retain(|name, _| scopes.contains(name));
        world.seen = Rc::default();
        if release && !names {
            world.names = Rc::default();
        }
    }
    if release {
        world.fixed_dice = false;
    }
    world
}

impl Reach<'_> {
    /// Everything in the world that isn't a definition.
    fn kept(&mut self) {
        let world = self.vm.world.clone();
        world.objects.iter().flat_map(|o| o.props.values()).for_each(|v| self.value(v));
        world.variables.iter().chain(world.cells.values()).chain(&world.it).for_each(|v| self.value(v));
        for meta in world.metas.iter() {
            if let Meta::Value(value) = meta {
                self.value(value);
            }
        }
        for watch in world.watches.iter() {
            self.value(&watch.test);
            self.value(&watch.body);
        }
        world.memories.iter().for_each(|m| self.value(&m.test));
        world.deeds.iter().flat_map(|d| &d.what).for_each(|v| self.value(v));
    }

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
            Kind::Group { group, many, .. } => {
                self.group(*group);
                if *many {
                    self.group(format!("{group}-end").into());
                }
            }
            // These look through all the phrases there are
            Kind::Quality | Kind::Fresh | Kind::Block | Kind::Declarations => self.everything = true,
            Kind::Variable | Kind::Property => self.names = true,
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
            Body::Packet(value) => self.value(value),
            Body::Versions(versions) => versions.iter().for_each(|version| self.def(*version)),
            // Its mistakes, if it has any, have been reported
            Body::Source { .. } => {
                if let (Ok(node), Ok(_)) = (self.vm.compiled(index), self.vm.code(index)) {
                    self.node(&node);
                }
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
                    HostCall::Compile | HostCall::Use | HostCall::Command => self.everything = true,
                    HostCall::Variable | HostCall::Property | HostCall::Object | HostCall::Verb => self.names = true,
                    _ => {}
                }
                args.iter().for_each(|n| self.node(n));
            }
            Node::Block(nodes) | Node::List(nodes) => nodes.iter().for_each(|n| self.node(n)),
            Node::Named(_, inner) | Node::Deferred(_, inner) | Node::Let(_, inner) | Node::Line(_, inner) => self.node(inner),
            Node::Local(_) | Node::Packet(_) | Node::Place(_) | Node::Object(_) | Node::Variable(_) | Node::Choice { .. } => {}
        }
    }
}
