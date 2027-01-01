//! What code gives, as far as can be told without running it: one thing, a
//! list, or only true or false. And what the holes of a pattern can take. A
//! reading that puts one where only another can go is no reading, which is
//! how `a random lamp whose worth > 3` has the lamps narrowed and not the one
//! that is picked, and how `each lamp is lit` isn't about a list.
//!
//! All of it is worked out from what patterns mean, so nobody has to say.
//! What can't be told could be anything, and is never refused.

use crate::host::HostCall;
use crate::leaving::returned;
use crate::vm::Vm;
use crate::world::*;
use std::rc::Rc;

/// Any of these that something could be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Gives(u8);

impl Gives {
    /// What never gives anything, as `@panic` doesn't.
    const NEVER: Gives = Gives(0);
    pub const TRUTH: Gives = Gives(1);
    pub const OBJECT: Gives = Gives(2);
    /// A number or some text.
    const PLAIN: Gives = Gives(4);
    const ONE: Gives = Gives(2 | 4);
    /// A list with only objects in it, so that any item of it is one.
    const OBJECTS: Gives = Gives(8);
    /// That, or one with anything else in it.
    pub const LIST: Gives = Gives(8 | 16);
    pub const ANYTHING: Gives = Gives(1 | 2 | 4 | 8 | 16);

    fn or(self, other: Gives) -> Gives {
        Gives(self.0 | other.0)
    }

    fn and(self, other: Gives) -> Gives {
        Gives(self.0 & other.0)
    }

    /// The same, and all of a kind that it could be some of.
    fn with_all(self, kind: Gives) -> Gives {
        if self.and(kind) == Gives::NEVER { self } else { self.or(kind) }
    }

    /// Whether what gives this could go where that is wanted, whatever is
    /// in a list.
    pub fn suits(self, wanted: Gives) -> bool {
        self == Gives::NEVER || self.with_all(Gives::LIST).and(wanted.with_all(Gives::LIST)) != Gives::NEVER
    }

    /// Whether it makes sense to ask if they are equal. An object is never
    /// 5, but it can be asked.
    fn compares(self, other: Gives) -> bool {
        other == Gives::NEVER || self.with_all(Gives::ONE).suits(other)
    }

    /// What to call it in a message.
    fn called(self) -> String {
        let one = match (self.and(Gives::OBJECT), self.and(Gives::PLAIN)) {
            (Gives::NEVER, Gives::NEVER) => None,
            (_, Gives::NEVER) => Some("an object"),
            (Gives::NEVER, _) => Some("a number or text"),
            _ => Some("one thing"),
        };
        let is = |kind: Gives, name: &'static str| if self.and(kind) == Gives::NEVER { None } else { Some(name) };
        let could: Vec<&str> = [one, is(Gives::LIST, "a list"), is(Gives::TRUTH, "something true or false")].into_iter().flatten().collect();
        could.join(" or ")
    }
}

/// What was in a hole that can't go there.
#[derive(Debug, Clone, Copy)]
pub struct Unsuited {
    hole: Name,
    given: Gives,
    wanted: Gives,
}

impl Unsuited {
    pub fn told(&self, def: &Def) -> String {
        format!("{} needs {} for \"{}\", and that is {}", def.head, self.wanted.called(), self.hole, self.given.called())
    }
}

/// What the holes of a pattern can take, and whether it asks if two of them
/// are equal, as `is` does.
#[derive(Debug, Clone)]
pub struct Takes {
    pub holes: Rc<[Gives]>,
    pub equal: Option<(usize, usize)>,
    /// Those that are a side of an "and" or an "or".
    pub sides: Rc<[usize]>,
}

/// How far into what a pattern means to look.
const DEEPEST: usize = 24;

type Holes<'a> = &'a [(Name, Gives)];

impl Vm {
    /// Forget it all, as something means something else now.
    pub(crate) fn forget_gives(&mut self) {
        self.gives.clear();
        self.takes.clear();
        self.depends.clear();
    }

    /// What a pattern means, if that is known or can be without going round
    /// in a circle. Whatever is being guarded can't be used while it is, so
    /// nothing should be read then that doesn't have to be.
    pub(crate) fn meaning(&mut self, def: usize) -> Option<Rc<Node>> {
        let known = self.world.defs[def].compiled.borrow().clone();
        if known.is_some() {
            return known;
        }
        if self.compiling.contains(&def) || !self.guarding.is_empty() || !self.scoping.is_empty() {
            self.unsure = true;
            return None;
        }
        // Any mistake in it is told when it is read for its own sake
        self.compiled(def).ok()
    }

    /// What some code gives, which is in no definition.
    pub fn code_gives(&mut self, node: &Node) -> Gives {
        self.node_gives(node, &[], 0)
    }

    /// Whether what some code gives is sure not to be true or false, so that
    /// it can't be a condition: the 3 in "gold is 5 or 3". What could be
    /// anything could be one.
    pub fn is_never_true(&mut self, node: &Node) -> bool {
        let gives = self.code_gives(node);
        gives != Gives::NEVER && gives.and(Gives::TRUTH) == Gives::NEVER
    }

    fn node_gives(&mut self, node: &Node, holes: Holes, depth: usize) -> Gives {
        match node {
            Node::Literal(value) => self.value_gives(value),
            // A class can stand for all that is of it
            Node::Object(id) => if self.world.plurals.values().any(|class| class == id) { Gives::ANYTHING } else { Gives::OBJECT },
            Node::Local(name) => holes.iter().find(|(hole, _)| hole == name).map_or(Gives::ANYTHING, |(_, gives)| *gives),
            Node::List(_) => Gives::LIST,
            Node::Block(nodes) => nodes.last().map_or(Gives::ANYTHING, |last| self.node_gives(last, holes, depth)),
            Node::Line(_, inner) | Node::Named(_, inner) | Node::Once(inner) => self.node_gives(inner, holes, depth),
            Node::Call { def, args } => {
                let args: Vec<Gives> = args.iter().map(|(_, Arg::Run(arg) | Arg::Unrun(arg))| self.node_gives(arg, holes, depth)).collect();
                self.def_gives(*def, args, depth + 1)
            }
            Node::Host { name, args } => self.host_gives(*name, args, holes, depth),
            _ => Gives::ANYTHING,
        }
    }

    fn value_gives(&self, value: &Value) -> Gives {
        match value {
            Value::Bool(_) => Gives::TRUTH,
            Value::Number(_) | Value::Text(_) | Value::Quote { .. } => Gives::PLAIN,
            Value::List(_) => Gives::LIST,
            Value::Property(id) if self.world.adjectives.contains(id) => Gives::TRUTH,
            _ => Gives::ANYTHING,
        }
    }

    fn def_gives(&mut self, index: usize, args: Vec<Gives>, depth: usize) -> Gives {
        if depth > DEEPEST || self.weighing.contains(&index) {
            self.unsure = true;
            return Gives::ANYTHING;
        }
        let key = (index, args);
        if let Some(known) = self.gives.get(&key) {
            return *known;
        }
        let outer = std::mem::replace(&mut self.unsure, false);
        self.weighing.push(index);
        let def = self.world.defs[index].clone();
        let gives = match &def.body {
            Body::Versions(versions) => versions.iter().fold(Gives::NEVER, |all, version| all.or(self.def_gives(*version, key.1.clone(), depth))),
            Body::Packet(Value::Code(_)) => Gives::ANYTHING,
            Body::Packet(value) => self.value_gives(value),
            Body::Source { .. } => match self.meaning(index) {
                Some(node) => {
                    let holes: Vec<(Name, Gives)> = def.params.iter().copied().zip(key.1.iter().copied()).collect();
                    self.whole_gives(&node, &def.group, &holes, depth)
                }
                None => Gives::ANYTHING,
            },
        };
        self.weighing.pop();
        // What was cut short could be known another time
        if !self.unsure {
            self.gives.insert(key, gives);
        }
        self.unsure |= outer;
        gives
    }

    /// The same for all of a body. A pattern that isn't for ordinary code
    /// can give a closure, as `{...}` does, which is as good as its code.
    fn whole_gives(&mut self, node: &Node, group: &Name, holes: Holes, depth: usize) -> Gives {
        match node {
            Node::Line(_, inner) => self.whole_gives(inner, group, holes, depth),
            Node::Packet(name) if &**group != "phrase" => self.node_gives(&Node::Local(*name), holes, depth),
            Node::Packed(inner) if &**group != "phrase" => self.node_gives(inner, holes, depth),
            node => self.node_gives(node, holes, depth),
        }
    }

    fn host_gives(&mut self, call: HostCall, args: &[Rc<Node>], holes: Holes, depth: usize) -> Gives {
        use HostCall::*;
        match (call, args) {
            (True | False | Less | Equal | Not | And | Or | IsInstance | Contains | StartsWith | EndsWith | IsEmpty | SearchHistory | WasTrueSince | JustHappened, _) => Gives::TRUTH,
            (ParseNumber | Add | Subtract | Multiply | Divide | Remainder | Count | Random | Turn | Template | Render | ConcatText | CharFromCode | Type | Name
                | Join | Uppercase | Lowercase | Replace | Trim | NumberOrNothing | Indefinite | EnglishList | Possessive | TypedLine, _) => Gives::PLAIN,
            (Instantiate, _) => Gives::OBJECT,
            (Instances | FilterItems | Mentioned, _) => Gives::OBJECTS,
            // As many or fewer of the same
            (Filter | Without | Shuffle | Sort | Reverse | SliceFrom, [items, ..]) => {
                if self.node_gives(items, holes, depth) == Gives::OBJECTS { Gives::OBJECTS } else { Gives::LIST }
            }
            (ConcatLists, [_, ..]) => {
                let all = args.iter().fold(Gives::NEVER, |all, list| all.or(self.node_gives(list, holes, depth)));
                if all == Gives::OBJECTS { all } else { Gives::LIST }
            }
            (List | ConcatLists | Map | Range | Flatten | Characters | Split | LinkValues | ExecuteSource, _) => Gives::LIST,
            (Nth, [items, ..]) => if self.node_gives(items, holes, depth) == Gives::OBJECTS { Gives::OBJECT } else { Gives::ANYTHING },
            (Fact | Deed | BeginFrom | Run, [ask, ..]) => self.node_gives(ask, holes, depth),
            (WithIt | WithItem, [_, code]) => self.node_gives(code, holes, depth),
            (If, [_, yes, no]) => self.node_gives(yes, holes, depth).or(self.node_gives(no, holes, depth)),
            (Panic | Stop | Return, _) => Gives::NEVER,
            // What it ends with, or anything it returns on the way
            (CatchReturn, [_, body]) => {
                let mut all = self.node_gives(body, holes, depth);
                for value in returned(self, body) {
                    all = all.or(value.map_or(Gives::ANYTHING, |value| self.node_gives(value, holes, depth)));
                }
                all
            }
            // Something's adjective, though not any other property of it
            (Peek, [place]) => match &**place {
                Node::Host { name: PropertyAddress, args } if args.len() == 2 && self.node_gives(&args[1], holes, depth) == Gives::TRUTH => Gives::TRUTH,
                _ => Gives::ANYTHING,
            },
            _ => Gives::ANYTHING,
        }
    }

    /// What each hole of a pattern can take. A hole can say, and otherwise
    /// it is what the pattern is certain to need of it to be evaluated.
    pub fn def_takes(&mut self, index: usize) -> Takes {
        if let Some(known) = self.takes.get(&index) {
            return known.clone();
        }
        let def = self.world.defs[index].clone();
        let kinds: Vec<&Kind> = def.elems.iter().filter_map(|e| if let Elem::Hole { kind, .. } = e { Some(kind) } else { None }).collect();
        let said = |kind: &&Kind| match kind {
            Kind::Group { wants: Wants::List, .. } => Gives::LIST,
            Kind::Group { wants: Wants::Object, .. } => Gives::OBJECT,
            _ => Gives::ANYTHING,
        };
        let mut takes = Takes { holes: kinds.iter().map(said).collect(), equal: None, sides: Rc::new([]) };
        let outer = std::mem::replace(&mut self.unsure, false);
        if self.weighing.contains(&index) || self.weighing.len() > DEEPEST {
            self.unsure = true;
        } else if let (Body::Source { .. }, Some(node)) = (&def.body, self.meaning(index)) {
            self.weighing.push(index);
            let mut needs = takes.holes.to_vec();
            // All of a body can be in braces
            match &*node {
                Node::Call { def: braces, args } if &*self.world.defs[*braces].group == "tail" => {
                    args.iter().for_each(|(_, Arg::Run(body) | Arg::Unrun(body))| self.needs(body, &def.params, &mut needs));
                }
                node => self.needs(node, &def.params, &mut needs),
            }
            takes = Takes { holes: needs.into(), equal: equal_holes(&node, &def.params), sides: sides(&node, &def.params) };
            self.weighing.pop();
        }
        if !self.unsure {
            self.takes.insert(index, takes.clone());
        }
        self.unsure |= outer;
        takes
    }

    /// Narrow what holes can take by what some code does with them, looking
    /// only at what is always reached.
    fn needs(&mut self, node: &Node, params: &[Name], takes: &mut [Gives]) {
        use HostCall::*;
        let hole = |node: &Node| if let Node::Local(name) = node { params.iter().position(|p| p == name) } else { None };
        let mut need = |node: &Rc<Node>, wanted: Gives| {
            if let Some(taken) = hole(node).and_then(|i| takes.get_mut(i)) {
                *taken = taken.and(wanted);
            }
        };
        match node {
            Node::Line(_, inner) | Node::Named(_, inner) | Node::Let(_, inner) => self.needs(inner, params, takes),
            // As far as the first that isn't a "let", as that could be the last
            // that is reached
            Node::Block(nodes) => {
                let is_let = |node: &Node| matches!(node, Node::Let(..)) || matches!(node, Node::Line(_, inner) if matches!(**inner, Node::Let(..)));
                let lets = nodes.iter().take_while(|node| is_let(node)).count();
                nodes.iter().take(lets + 1).for_each(|node| self.needs(node, params, takes));
            }
            Node::Host { name: CatchReturn, args } => args.get(1).into_iter().for_each(|body| self.needs(body, params, takes)),
            Node::Host { name: Fact | Deed | BeginFrom | Run | Not | And | Or | If, args } => args.first().into_iter().for_each(|first| self.needs(first, params, takes)),
            Node::Host { name, args } => {
                match (name, &args[..]) {
                    (PropertyAddress, [object, ..]) => need(object, Gives::OBJECT),
                    (LinkAddress, [from, _, to]) => [from, to].into_iter().for_each(|end| need(end, Gives::OBJECT)),
                    // A list is of no class, so it is never one of anything
                    (IsInstance, [object, class]) => {
                        need(object, Gives::ONE);
                        need(class, Gives::OBJECT);
                    }
                    // Nor is a list what a description fits: some lamp in
                    // the den is a treasure
                    (WithItem, [item, _]) => need(item, Gives::ONE.or(Gives::TRUTH)),
                    (Less | Add | Subtract | Multiply | Divide | Remainder, _) => args.iter().for_each(|number| need(number, Gives::PLAIN)),
                    (Contains, [items, _]) => need(items, Gives::ONE.or(Gives::LIST)),
                    (Map | Filter | Find | FindItem | FilterItems | Count | Nth | SliceFrom | Without | Shuffle | Sort | Reverse | Flatten | EnglishList, [items, ..]) => need(items, Gives::LIST),
                    (ConcatLists, _) => args.iter().for_each(|items| need(items, Gives::LIST)),
                    _ => {}
                }
                for (index, arg) in args.iter().enumerate() {
                    if !crate::host::takes_code(*name, index, args.len()) {
                        self.needs(arg, params, takes);
                    }
                }
            }
            // This might not be reached, as one after an "if" isn't always
            Node::Call { def, .. } if &*self.world.defs[*def].group == "tail" => {}
            Node::Call { def, args } => {
                let inner = self.def_takes(*def);
                for ((_, arg), wanted) in args.iter().zip(inner.holes.iter()) {
                    let (Arg::Run(node) | Arg::Unrun(node)) = arg;
                    need(node, *wanted);
                }
                for (_, arg) in args {
                    if let Arg::Run(node) = arg {
                        self.needs(node, params, takes);
                    }
                }
            }
            _ => {}
        }
    }

    /// What is wrong with putting these in a pattern's holes, if anything.
    pub fn unsuited(&mut self, index: usize, args: &[(Name, Arg)]) -> Option<Unsuited> {
        let takes = self.def_takes(index);
        if takes.equal.is_none() && takes.holes.iter().all(|taken| *taken == Gives::ANYTHING) {
            return None;
        }
        let given = |vm: &mut Vm, i: usize| args.get(i).map_or(Gives::ANYTHING, |(_, Arg::Run(node) | Arg::Unrun(node))| vm.code_gives(node));
        for (i, wanted) in takes.holes.iter().enumerate().filter(|(_, wanted)| **wanted != Gives::ANYTHING) {
            let given = given(self, i);
            if !given.suits(*wanted) {
                return Some(Unsuited { hole: args.get(i)?.0, given, wanted: *wanted });
            }
        }
        // Either side could be what's wrong, so this says it of the second
        let (a, b) = takes.equal?;
        let (first, second) = (given(self, a), given(self, b));
        // Only an object is lit. That something true is lit would otherwise
        // pass for two truths: every lamp for which it is new is lit
        let is_adjective = matches!(args.get(b), Some((_, Arg::Run(node) | Arg::Unrun(node))) if matches!(&**node, Node::Literal(Value::Property(id)) if self.world.adjectives.contains(id)));
        if is_adjective && first == Gives::TRUTH {
            return Some(Unsuited { hole: args.get(a)?.0, given: first, wanted: Gives::OBJECT });
        }
        if first.compares(second) { None } else { Some(Unsuited { hole: args.get(b)?.0, given: second, wanted: first }) }
    }
}

impl Vm {
    /// How many sides of an "and" or an "or" are never a condition, such as an
    /// object or a number. It can still be read, as there is a better message
    /// for an object than that it can't be, and a number can be tested. But
    /// anything else that fits is meant instead: a random lamp or vase whose
    /// worth > 3, gold is 5 or 3.
    ///
    /// Nor is some code in braces ever equal to what isn't code. In a
    /// condition that means what comes of it: {a random number from 1 to 6}
    /// is 6.
    pub fn doubts(&mut self, index: usize, args: &[(Name, Arg)]) -> u32 {
        let takes = self.def_takes(index);
        if let Some((a, b)) = takes.equal {
            let is_code = |i: usize| args.get(i).is_some_and(|(_, Arg::Run(node) | Arg::Unrun(node))| self.is_in_braces(node));
            return (is_code(a) != is_code(b)) as u32;
        }
        let sides = takes.sides;
        let is_value = |vm: &mut Vm, i: &usize| args.get(*i).is_some_and(|(_, Arg::Run(node) | Arg::Unrun(node))| vm.is_never_true(node));
        sides.iter().filter(|i| is_value(self, i)).count() as u32
    }

    /// The same for some code in braces that is only tested, and so is
    /// always true. In a condition it is meant to be run: L where {it > 1}.
    pub fn code_doubts(&mut self, index: usize, args: &[(Name, Arg)]) -> u32 {
        let [(name, Arg::Unrun(node))] = args else { return 0 };
        let is_only_run = |node: &Node| matches!(node, Node::Host { name: HostCall::Run, args } if matches!(args[..], [ref arg] if **arg == Node::Local(*name)));
        (self.is_in_braces(node) && self.meaning(index).is_some_and(|node| is_only_run(&node))) as u32
    }

    /// Whether it is a value that is some code in braces.
    fn is_in_braces(&self, node: &Node) -> bool {
        let Node::Call { def, .. } = node else { return false };
        let def = &self.world.defs[*def];
        &*def.group == "phrase" && matches!(def.elems.first(), Some(Elem::Literal(text)) if text.first() == Some(&('{' as Sym)))
    }
}

/// The holes that are a side of the "and" or the "or" that a pattern is.
fn sides(node: &Node, params: &[Name]) -> Rc<[usize]> {
    match node {
        Node::Line(_, inner) => sides(inner, params),
        Node::Host { name: HostCall::And | HostCall::Or, args } => {
            args.iter().filter_map(|arg| if let Node::Local(name) = &**arg { params.iter().position(|p| p == name) } else { None }).collect()
        }
        _ => Rc::new([]),
    }
}

/// The two holes that a pattern asks whether are equal, if that is all it
/// asks.
fn equal_holes(node: &Node, params: &[Name]) -> Option<(usize, usize)> {
    let hole = |node: &Node| if let Node::Local(name) = node { params.iter().position(|p| p == name) } else { None };
    match node {
        Node::Line(_, inner) => equal_holes(inner, params),
        Node::Host { name: HostCall::Fact, args } => equal_holes(args.first()?, params),
        Node::Host { name: HostCall::Equal, args } if args.len() == 2 => Some((hole(&args[0])?, hole(&args[1])?)),
        _ => None,
    }
}
