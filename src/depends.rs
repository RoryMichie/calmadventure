//! What the answer of some code depends on: `it`, the item being tested, and
//! chance. This looks through the routines it uses, as `the player has the
//! key` could be about `it` without saying so.
//!
//! It says which conditions go on after an `and`. In `there is a lamp whose
//! worth > 3 and Bob is asleep`, the second half isn't about the lamp, and
//! so isn't part of its condition.

use crate::host::HostCall;
use crate::vm::Vm;
use crate::world::*;
use std::rc::Rc;

/// Any of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Depends(u8);

impl Depends {
    const NOTHING: Depends = Depends(0);
    const IT: Depends = Depends(1);
    const ITEM: Depends = Depends(2);
    const CHANCE: Depends = Depends(4);
    /// It couldn't be told.
    const UNKNOWN: Depends = Depends(8);

    fn or(self, other: Depends) -> Depends {
        Depends(self.0 | other.0)
    }

    fn without(self, other: Depends) -> Depends {
        Depends(self.0 & !other.0)
    }

    fn has(self, other: Depends) -> bool {
        self.0 & other.0 != 0
    }
}

const DEEPEST: usize = 24;

type Holes<'a> = &'a [(Name, Depends)];

impl Vm {
    /// Whether a condition is about `it`, or about something that has just
    /// been given one of these names. If it can't be told, it could be.
    pub fn is_about_it(&mut self, node: &Node, named: &[Name]) -> bool {
        // A name counts as what it is about, and any other isn't known here
        let names: Vec<(Name, Depends)> = named.iter().map(|name| (*name, Depends::IT)).collect();
        self.node_depends(node, &names, 0).has(Depends::IT.or(Depends::ITEM).or(Depends::UNKNOWN))
    }

    fn node_depends(&mut self, node: &Node, holes: Holes, depth: usize) -> Depends {
        let all = |vm: &mut Vm, nodes: &[Rc<Node>]| nodes.iter().fold(Depends::NOTHING, |all, node| all.or(vm.node_depends(node, holes, depth)));
        match node {
            Node::Local(name) | Node::Packet(name) | Node::Passed(name) | Node::Place(name) => {
                holes.iter().find(|(hole, _)| hole == name).map_or(Depends::NOTHING, |(_, depends)| *depends)
            }
            Node::Block(nodes) | Node::List(nodes) => all(self, nodes),
            Node::Choice { options, .. } => all(self, options),
            Node::Line(_, inner) | Node::Let(_, inner) | Node::Named(_, inner) | Node::Deferred(_, inner) | Node::Packed(inner) | Node::Again(inner) | Node::Later(inner)
                | Node::Once(inner) => self.node_depends(inner, holes, depth),
            Node::Call { def, args } => {
                let args: Vec<Depends> = args.iter().map(|(_, Arg::Run(arg) | Arg::Unrun(arg))| self.node_depends(arg, holes, depth)).collect();
                self.def_depends(*def, args, depth + 1)
            }
            Node::Host { name, args } => {
                use HostCall::*;
                match (name, &args[..]) {
                    (It, _) => Depends::IT,
                    (Item, _) => Depends::ITEM,
                    (Random | Shuffle, _) => all(self, args).or(Depends::CHANCE),
                    // Only what it asks, and not what it does if it's told
                    (Fact | Deed | BeginFrom, [ask, ..]) => self.node_depends(ask, holes, depth),
                    // These make it something else in what they are given
                    (WithIt, [it, code]) => self.node_depends(code, holes, depth).without(Depends::IT.or(Depends::ITEM)).or(self.node_depends(it, holes, depth)),
                    (WithItem, [item, code]) => self.node_depends(code, holes, depth).without(Depends::ITEM).or(self.node_depends(item, holes, depth)),
                    (FilterItems | FindItem, [items, code]) => self.node_depends(code, holes, depth).without(Depends::ITEM).or(self.node_depends(items, holes, depth)),
                    (Map | Filter | Find, [items, code]) => self.node_depends(code, holes, depth).without(Depends::IT.or(Depends::ITEM)).or(self.node_depends(items, holes, depth)),
                    _ => all(self, args),
                }
            }
            Node::Literal(_) | Node::Object(_) | Node::Variable(_) => Depends::NOTHING,
        }
    }

    fn def_depends(&mut self, index: usize, args: Vec<Depends>, depth: usize) -> Depends {
        // One that comes back to itself adds nothing by doing so
        if self.weighing.contains(&index) {
            return args.into_iter().fold(Depends::NOTHING, Depends::or);
        }
        if depth > DEEPEST {
            return Depends::UNKNOWN;
        }
        let key = (index, args);
        if let Some(known) = self.depends.get(&key) {
            return *known;
        }
        let outer = std::mem::replace(&mut self.unsure, false);
        self.weighing.push(index);
        let def = self.world.defs[index].clone();
        let depends = match &def.body {
            Body::Versions(versions) => versions.iter().fold(Depends::NOTHING, |all, version| {
                let test = self.world.defs[*version].when;
                let tested = test.map_or(Depends::NOTHING, |test| self.def_depends(test, key.1.clone(), depth));
                all.or(tested).or(self.def_depends(*version, key.1.clone(), depth))
            }),
            Body::Packet(_) => key.1.iter().fold(Depends::NOTHING, |all, arg| all.or(*arg)),
            Body::Source { .. } => match self.meaning(index) {
                Some(node) => {
                    let holes: Vec<(Name, Depends)> = def.params.iter().copied().zip(key.1.iter().copied()).collect();
                    self.node_depends(&node, &holes, depth)
                }
                None => Depends::UNKNOWN,
            },
        };
        self.weighing.pop();
        if !self.unsure {
            self.depends.insert(key, depends);
        }
        self.unsure |= outer;
        depends
    }
}
