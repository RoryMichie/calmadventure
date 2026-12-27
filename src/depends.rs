//! What the answer of some code depends on: `it`, the item being tested, and
//! chance. This looks through the routines it uses, as `the player has the
//! key` could be about `it` without saying so.
//!
//! It says which conditions go on after an `and`. In `there is a lamp whose
//! worth > 3 and Bob is asleep`, the second half isn't about the lamp, and
//! so isn't part of its condition.

use crate::host::HostCall;
use crate::inline::names_in;
use crate::matcher::rebuilt;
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
    /// Something to do with the item, or it might have.
    const ABOUT: Depends = Depends(1 | 2 | 8);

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

/// What has been picked first, and the names to know them by.
struct Picks<'a> {
    /// The names that code there can use.
    locals: &'a [Name],
    taken: Vec<Name>,
    start: usize,
    first: Vec<Rc<Node>>,
}

impl Picks<'_> {
    /// One that nobody could write, and the same whenever this is read, so
    /// that two readings that are the same still are.
    fn name(&mut self) -> Name {
        let name = (0..).map(|n| Name::from(format!("pick {}.{n}", self.start))).find(|name| !self.taken.contains(name)).expect("a name");
        self.taken.push(name);
        name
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
        self.node_depends(node, &names, 0).has(Depends::ABOUT) || self.picks_for_each(node)
    }

    /// Whether it has something random in braces, which is done again for
    /// each item, and so is about it: lit and {a random number from 1 to 6}
    /// is 6.
    fn picks_for_each(&mut self, node: &Node) -> bool {
        match node {
            Node::Call { def, .. } if self.is_braces(*def) => self.node_depends(node, &[], 0).has(Depends::CHANCE),
            Node::Call { args, .. } => args.iter().any(|(_, Arg::Run(arg) | Arg::Unrun(arg))| self.picks_for_each(arg)),
            Node::Host { args: nodes, .. } | Node::Block(nodes) | Node::List(nodes) => nodes.iter().any(|node| self.picks_for_each(node)),
            _ => false,
        }
    }

    /// Whether it begins with a brace, or gives what is in it as code, as
    /// they do.
    pub(crate) fn is_braces(&mut self, def: usize) -> bool {
        let is_brace = matches!(self.world.defs[def].elems.first(), Some(Elem::Literal(text)) if text.first() == Some(&('{' as Sym)));
        is_brace || self.meaning(def).is_some_and(|node| matches!(&*node, Node::Packet(_)))
    }

    /// The use of a pattern, with what is random in some of its holes picked
    /// first: `lamps whose worth > a random lamp's worth` picks one lamp and
    /// compares them all with that. Only part of what is in a hole is, and
    /// not the whole, so `a random lamp's worth += 1` picks the lamp and
    /// still has its worth to change.
    ///
    /// What is about the item can't be, and nor can what uses a name that
    /// something in the hole gives. What is in braces isn't, as that is how
    /// to ask for another for each item.
    pub fn picked_first(&mut self, call: Rc<Node>, holes: &[Name], locals: &[Name], start: usize) -> Rc<Node> {
        let Node::Call { def, args } = &*call else { return call };
        let mut picks = Picks { locals, taken: Vec::new(), start, first: Vec::new() };
        let mut new = args.clone();
        for (_, arg) in new.iter_mut().filter(|(name, _)| holes.contains(name)) {
            let (Arg::Run(node) | Arg::Unrun(node)) = arg;
            if self.node_depends(node, &[], 0).has(Depends::CHANCE) {
                names_in(node, &mut picks.taken);
                *node = self.without_picks(node, true, &mut picks);
            }
        }
        if picks.first.is_empty() {
            return call;
        }
        let mut lines = picks.first;
        lines.push(Rc::new(Node::Call { def: *def, args: new }));
        Rc::new(Node::Block(lines))
    }

    fn without_picks(&mut self, node: &Rc<Node>, is_whole: bool, picks: &mut Picks) -> Rc<Node> {
        let depends = self.node_depends(node, &[], 0);
        if !depends.has(Depends::CHANCE) {
            return node.clone();
        }
        let is_code = match &**node {
            Node::Call { def, .. } if self.is_braces(*def) => return node.clone(),
            Node::Call { def, .. } => &*self.world.defs[*def].group == "phrase",
            Node::Host { .. } => true,
            _ => false,
        };
        if is_code && !is_whole && !depends.has(Depends::ABOUT) && !self.picks_for_each(node) {
            let mut names = Vec::new();
            names_in(node, &mut names);
            if names.iter().all(|name| picks.locals.contains(name)) {
                let name = picks.name();
                picks.first.push(Rc::new(Node::Let(name, node.clone())));
                return Rc::new(Node::Local(name));
            }
        }
        let done: Result<_, std::convert::Infallible> = rebuilt(node, &mut |inner| Ok(self.without_picks(inner, false, picks)));
        done.unwrap_or_else(|never| match never {})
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
                    // Taking the first of a pack gives another each time too
                    (Random | Shuffle | PopFirst | Input | ExecuteSource, _) => all(self, args).or(Depends::CHANCE),
                    // Only what it asks, and not what it does if it's told
                    (Fact | Deed | BeginFrom, [ask, ..]) => self.node_depends(ask, holes, depth),
                    // This finds a list for the items to come from, before
                    // there is an item
                    (Beginning, [code, ..]) => self.node_depends(code, holes, depth).without(Depends::ITEM),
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
        // One that comes back to itself adds nothing by doing so. Until that
        // one is done, what is found of those on the way isn't all of it
        if let Some(at) = self.weighing.iter().position(|w| *w == index) {
            self.back_to = self.back_to.min(at);
            return Depends::NOTHING;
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
        if self.back_to >= self.weighing.len() {
            self.back_to = usize::MAX;
            if !self.unsure {
                self.depends.insert(key, depends);
            }
        }
        self.unsure |= outer;
        depends
    }
}
