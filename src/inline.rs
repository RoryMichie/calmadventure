//! Putting what small patterns mean where they are used. In this language
//! `+`, `if` and even brackets are patterns from the library, so without
//! this most of running a story would be calling them. It is done when a
//! story is packed, since until then any of them could be replaced.
//!
//! It must never change what a story does. A hole that takes code is easy,
//! since that code runs wherever the hole is named. One that takes a value
//! has it worked out before the body begins, once, and that can only move
//! into the body if no one could tell. Where that isn't sure, the call is
//! left as it is.

use crate::host::{takes_code, HostCall};
use crate::vm::{Mode, Vm};
use crate::world::*;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The largest body that is put in place of a call, in nodes.
const MOST: usize = 30;
/// Something this small may be worked out twice, or written out more often
/// than it was.
const TINY: usize = 3;
const SMALL: usize = 12;

#[derive(Default)]
pub struct Inliner {
    bodies: HashMap<usize, Rc<Node>>,
    /// Those being worked out, which can't be put in themselves.
    busy: HashSet<usize>,
    /// Those being put in place of a call. One that calls itself would go
    /// on being put in itself for ever.
    within: Vec<usize>,
    quiet: HashMap<usize, bool>,
    /// The holes of the definition being worked on that have a value, and
    /// not code.
    values: Vec<Name>,
    packets: HashMap<*const Code, Rc<Code>>,
    /// Keeps the ones above where they are.
    seen: Vec<Rc<Code>>,
}

fn rc(node: Node) -> Rc<Node> {
    Rc::new(node)
}

fn size(node: &Node) -> usize {
    1 + match node {
        Node::Call { args, .. } => args.iter().map(|(_, Arg::Run(n) | Arg::Unrun(n))| size(n)).sum(),
        Node::Host { args: nodes, .. } | Node::Block(nodes) | Node::List(nodes) => nodes.iter().map(|n| size(n)).sum(),
        Node::Line(_, n) | Node::Let(_, n) | Node::Named(_, n) | Node::Deferred(_, n) | Node::Packed(n) => size(n),
        // Nothing to speak of
        Node::Again(n) | Node::Once(n) | Node::Later(n) => return size(n),
        _ => 0,
    }
}

/// Whether a value is the same for ever, whatever happens to the world.
fn is_fixed(value: &Value) -> bool {
    match value {
        Value::Nothing | Value::Bool(_) | Value::Number(_) | Value::Text(_) => true,
        Value::Quote { parts: items, .. } | Value::List(items) => items.iter().all(is_fixed),
        _ => false,
    }
}

/// Whether what some code gives is never a packet, so that it makes no
/// difference if it is run again.
fn is_plain(node: &Node) -> bool {
    use HostCall::*;
    match node {
        Node::Literal(value) => !matches!(value, Value::Code(_) | Value::Cell(_)),
        Node::Object(_) | Node::List(_) => true,
        Node::Block(nodes) => nodes.last().is_none_or(|n| is_plain(n)),
        Node::Host { name: And | Or | Fact, args } => args.iter().all(|n| is_plain(n)),
        Node::Host { name: If, args } => args[1..].iter().all(|n| is_plain(n)),
        Node::Host { name, .. } => matches!(
            name,
            ParseNumber | Template | CharFromCode | Render | ConcatText | List | Add | Subtract | Multiply | Divide | Remainder | Less | Equal
                | Not | Type | Map | Filter | Reduce | ConcatLists | Flatten | Count | Contains | SliceFrom | Range | Without | Shuffle | Sort | Reverse
                | Indefinite | EnglishList | Possessive | SingularVerb | PluralVerb | Mentioned | ReadOnly | DeclareObject | Instantiate
                | IsInstance | Instances | Name | Proper | Random | Turn | SearchHistory | JustHappened | WasTrueSince | PrintLine | Print | Poke
                | While | CatchStop | AddressOf | Input | Characters | Join | Uppercase | Lowercase
                | Split | Replace | Trim | NumberOrNothing
                | StartsWith | EndsWith | IsEmpty | FilterItems | TypedLine | PlaySound | StopSounds | PlayMusic
        ),
        Node::Once(inner) => is_plain(inner),
        _ => false,
    }
}

/// Asked for its answer, which is then run if it is a packet.
pub fn again(node: &Rc<Node>) -> Rc<Node> {
    match &**node {
        Node::Packed(inner) => inner.clone(),
        Node::Packet(name) | Node::Passed(name) => rc(Node::Local(*name)),
        Node::Literal(_) | Node::Object(_) if is_plain(node) => node.clone(),
        _ => rc(Node::Again(node.clone())),
    }
}

/// Run where it is as an argument that is run anyway, but no more than
/// once.
fn once(node: &Rc<Node>) -> Rc<Node> {
    match &**node {
        Node::Local(_) | Node::Again(_) | Node::Once(_) => node.clone(),
        Node::Block(nodes) if nodes.len() == 1 && !matches!(*nodes[0], Node::Let(..)) => once(&nodes[0]),
        _ if is_plain(node) => node.clone(),
        _ => rc(Node::Once(node.clone())),
    }
}

/// The other way about: an argument that has been worked out further, but
/// what comes of it is run as it was before.
fn still_run(node: Rc<Node>) -> Rc<Node> {
    if node.is_run_once() { rc(Node::Block(vec![node])) } else { node }
}

/// The names of the holes some code uses.
pub fn names_in(node: &Node, names: &mut Vec<Name>) {
    match node {
        Node::Local(name) | Node::Packet(name) | Node::Passed(name) | Node::Place(name) => names.push(*name),
        Node::Call { args, .. } => args.iter().for_each(|(_, Arg::Run(n) | Arg::Unrun(n))| names_in(n, names)),
        Node::Host { args: nodes, .. } | Node::Block(nodes) | Node::List(nodes) => nodes.iter().for_each(|n| names_in(n, names)),
        Node::Line(_, n) | Node::Let(_, n) | Node::Named(_, n) | Node::Deferred(_, n) | Node::Packed(n) => names_in(n, names),
        Node::Again(n) | Node::Once(n) | Node::Later(n) => names_in(n, names),
        _ => {}
    }
}

/// Code as a packet, where a hole passed on is the packet it has.
fn packed(node: &Rc<Node>) -> Rc<Node> {
    match &**node {
        Node::Local(name) => rc(Node::Passed(*name)),
        _ => rc(Node::Packed(node.clone())),
    }
}

impl Inliner {
    /// What a definition means, with all it uses put in where it can be.
    /// Nothing while it is being worked out.
    pub fn body(&mut self, vm: &mut Vm, index: usize) -> Option<Rc<Node>> {
        if let Some(known) = self.bodies.get(&index) {
            return Some(known.clone());
        }
        // Its mistakes, if it has any, have been reported
        let node = vm.compiled(index).ok()?;
        if !self.busy.insert(index) {
            return None;
        }
        let def = vm.world.defs[index].clone();
        let is_value = |e: &Elem| match e {
            Elem::Hole { name, kind: Kind::Group { group, unrun: false, many: false, .. } } if &**group == "phrase" => Some(*name),
            Elem::Hole { kind: Kind::Group { .. }, .. } => None,
            Elem::Hole { name, .. } => Some(*name),
            _ => None,
        };
        let outer = std::mem::replace(&mut self.values, def.elems.iter().filter_map(is_value).collect());
        let done = self.node(vm, &node);
        self.values = outer;
        self.busy.remove(&index);
        self.bodies.insert(index, done.clone());
        Some(done)
    }

    /// A value, with the same done to the code of every packet in it.
    pub fn value(&mut self, vm: &mut Vm, value: &Value) -> Value {
        match value {
            Value::Code(code) => Value::Code(self.packet(vm, code)),
            Value::List(items) => Value::List(Rc::new(items.iter().map(|v| self.value(vm, v)).collect())),
            Value::Quote { parts, it } => Value::Quote { parts: Rc::new(parts.iter().map(|v| self.value(vm, v)).collect()), it: *it },
            other => other.clone(),
        }
    }

    fn packet(&mut self, vm: &mut Vm, code: &Rc<Code>) -> Rc<Code> {
        if let Some(known) = self.packets.get(&Rc::as_ptr(code)) {
            return known.clone();
        }
        let node = crate::code::read(&code.chunk, &mut (code.at as usize), Some(&vm.world));
        let outer = std::mem::take(&mut self.values);
        let node = self.node(vm, &node);
        self.values = outer;
        let env = self.env(vm, &code.env);
        let new = Rc::new(Code { env, knowing: code.knowing.clone(), ..Code::of(&node) });
        self.packets.insert(Rc::as_ptr(code), new.clone());
        self.seen.push(code.clone());
        new
    }

    fn env(&mut self, vm: &mut Vm, env: &Env) -> Env {
        env.as_ref().map(|frame| {
            let values = frame.values.iter().map(|v| self.value(vm, v)).collect();
            Rc::new(Frame { names: frame.names.clone(), values, parent: self.env(vm, &frame.parent) })
        })
    }

    fn node(&mut self, vm: &mut Vm, node: &Rc<Node>) -> Rc<Node> {
        match &**node {
            Node::Line(_, inner) => self.node(vm, inner),
            Node::Block(nodes) => {
                let nodes: Vec<Rc<Node>> = nodes.iter().map(|n| self.node(vm, n)).collect();
                match &nodes[..] {
                    // One that is only a hole says that what comes of it is
                    // run
                    [one] if !one.is_run_once() && !matches!(**one, Node::Let(..)) => one.clone(),
                    _ => rc(Node::Block(nodes)),
                }
            }
            Node::List(nodes) => {
                let nodes: Vec<Rc<Node>> = nodes.iter().map(|n| self.node(vm, n)).collect();
                let fixed = |n: &Rc<Node>| if let Node::Literal(value) = &**n { Some(value).filter(|v| is_fixed(v)).cloned() } else { None };
                match nodes.iter().map(fixed).collect::<Option<Vec<Value>>>() {
                    Some(values) => rc(Node::Literal(Value::list(values))),
                    None => rc(Node::List(nodes)),
                }
            }
            Node::Let(name, inner) => rc(Node::Let(*name, self.node(vm, inner))),
            Node::Named(names, inner) => rc(Node::Named(names.clone(), self.node(vm, inner))),
            Node::Deferred(names, inner) => {
                let inner = self.node(vm, inner);
                match &*inner {
                    Node::Packed(code) => rc(Node::Packed(rc(Node::Named(names.clone(), code.clone())))),
                    _ => rc(Node::Deferred(names.clone(), inner)),
                }
            }
            Node::Packed(inner) => rc(Node::Packed(self.node(vm, inner))),
            Node::Again(inner) => again(&self.node(vm, inner)),
            Node::Once(inner) => once(&self.node(vm, inner)),
            Node::Later(inner) => rc(Node::Later(self.node(vm, inner))),
            Node::Host { name, args } => {
                let args = args.iter().map(|n| {
                    let new = self.node(vm, n);
                    if name.is_form() && !n.is_run_once() { still_run(new) } else { new }
                });
                let args = args.collect();
                self.host(vm, *name, args)
            }
            Node::Call { def, args } => {
                let args: Vec<(Name, Arg)> = args.iter().map(|(name, arg)| (*name, match arg {
                    Arg::Unrun(n) => Arg::Unrun(self.node(vm, n)),
                    Arg::Run(n) => {
                        let n = self.node(vm, n);
                        match &*n {
                            Node::Packed(code) if !matches!(**code, Node::Local(_)) => Arg::Unrun(code.clone()),
                            _ => Arg::Run(n),
                        }
                    }
                })).collect();
                self.call(vm, *def, &args).unwrap_or_else(|| rc(Node::Call { def: *def, args }))
            }
            _ => node.clone(),
        }
    }

    /// A host call, or what it comes to if that is known already.
    fn host(&mut self, vm: &mut Vm, name: HostCall, mut args: Vec<Rc<Node>>) -> Rc<Node> {
        if name.is_form() {
            for arg in &mut args {
                if let Node::Packed(code) = &**arg {
                    *arg = if name == HostCall::AddressOf { code.clone() } else { once(code) };
                }
            }
            if let (HostCall::Run, [what]) = (name, &args[..]) {
                match &**what {
                    Node::Once(inner) => return inner.clone(),
                    Node::Local(_) | Node::Again(_) => return what.clone(),
                    _ if is_plain(what) => return what.clone(),
                    _ => {}
                }
            }
            return rc(Node::Host { name, args });
        }
        if name.is_settled() {
            let fixed = |n: &Rc<Node>| if let Node::Literal(value) = &**n { Some(value).filter(|v| is_fixed(v)).cloned() } else { None };
            if let Some(values) = args.iter().map(fixed).collect::<Option<Vec<Value>>>() {
                // If it is a mistake, it is one for when it is run
                if let Ok(value) = vm.host(name, values, Mode::Evaluate) {
                    return rc(Node::Literal(value));
                }
            }
        }
        rc(Node::Host { name, args })
    }

    fn call(&mut self, vm: &mut Vm, index: usize, args: &[(Name, Arg)]) -> Option<Rc<Node>> {
        if self.within.contains(&index) {
            return None;
        }
        let def = vm.world.defs[index].clone();
        let Body::Source { group, .. } = &def.body else { return None };
        // What is wrong in a story is told by its own routines
        if def.routine && !crate::source::in_library(&def.file) {
            return None;
        }
        let mut body = self.body(vm, index)?;
        if &**group == "tail" {
            body = again(&body);
        }
        if size(&body) > MOST || def.params.len() != args.len() {
            return None;
        }
        let args = def.params.iter().zip(args).map(|(name, (_, arg))| {
            let quiet = match arg {
                Arg::Run(n) | Arg::Unrun(n) => self.is_quiet(vm, n, 0),
            };
            Given { name: *name, arg: arg.clone(), quiet, used: false, times: 0 }
        });
        let args: Vec<Given> = args.collect();
        let mut names = Vec::new();
        args.iter().for_each(|Given { arg: Arg::Run(n) | Arg::Unrun(n), .. }| names_in(n, &mut names));
        self.within.push(index);
        let mut filling = Filling { args, names, in_packet: false, looked: false, changed: false, inliner: self, vm };
        let filled = filling.fill(&body, true);
        filling.inliner.within.pop();
        let filled = filled?;
        // Those worked out for what they do have to be, even if not wanted
        if filling.args.iter().any(|a| !a.quiet && !a.is_free() && !a.used) {
            return None;
        }
        Some(filled)
    }

    /// Whether asking something changes nothing. What is in a hole for code
    /// could be anything.
    fn is_quiet(&mut self, vm: &mut Vm, node: &Node, depth: usize) -> bool {
        match node {
            Node::Literal(_) | Node::Object(_) | Node::Variable(_) | Node::Packet(_) | Node::Place(_) | Node::Packed(_) | Node::Passed(_) => true,
            Node::Local(name) => self.values.contains(name),
            Node::Again(n) | Node::Once(n) | Node::Later(n) | Node::Line(_, n) => self.is_quiet(vm, n, depth),
            Node::List(nodes) | Node::Block(nodes) => nodes.iter().all(|n| self.is_quiet(vm, n, depth)),
            // Only asking is in question here
            Node::Host { name: HostCall::Fact | HostCall::Deed | HostCall::BeginFrom, args } => args.first().is_some_and(|n| self.is_quiet(vm, n, depth)),
            Node::Host { name, args } => is_quiet_call(*name) && args.iter().all(|n| self.is_quiet(vm, n, depth)),
            Node::Call { def, args } => {
                depth < 10
                    && args.iter().all(|(_, Arg::Run(n) | Arg::Unrun(n))| self.is_quiet(vm, n, depth))
                    && self.is_quiet_def(vm, *def, depth + 1)
            }
            Node::Let(..) | Node::Named(..) | Node::Deferred(..) | Node::Choice { .. } => false,
        }
    }

    fn is_quiet_def(&mut self, vm: &mut Vm, index: usize, depth: usize) -> bool {
        if let Some(known) = self.quiet.get(&index) {
            return *known;
        }
        // Until it is known, for one that comes back to itself
        self.quiet.insert(index, false);
        let def = vm.world.defs[index].clone();
        let quiet = match &def.body {
            Body::Versions(versions) => {
                versions.iter().all(|v| self.is_quiet_def(vm, *v, depth) && vm.world.defs[*v].when.is_none_or(|w| self.is_quiet_def(vm, w, depth)))
            }
            Body::Packet(_) => false,
            Body::Source { .. } => match vm.compiled(index) {
                Ok(node) => {
                    // What was put in its holes has been looked at already
                    let outer = std::mem::replace(&mut self.values, def.params.to_vec());
                    let quiet = self.is_quiet(vm, &node, depth);
                    self.values = outer;
                    quiet
                }
                Err(_) => false,
            },
        };
        self.quiet.insert(index, quiet);
        quiet
    }
}

/// Whether a host call changes nothing when asked, so long as nothing in it
/// does. It may still depend on what the world is like.
fn is_quiet_call(call: HostCall) -> bool {
    use HostCall::*;
    call.is_settled()
        || matches!(
            call,
            Range | Without | Sort | Reverse | Flatten | Possessive | SingularVerb | PluralVerb | Mentioned | ReadOnly | IsInstance | Instances
                | VariableAddress | PropertyAddress | Peek | It | Item | Name | Proper | Turn | AddressOf | LinkAddress | LinkValues
        )
}

/// What one hole is given.
struct Given {
    name: Name,
    arg: Arg,
    /// Whether working it out changes nothing.
    quiet: bool,
    /// Whether it has been, on the way to where we are.
    used: bool,
    /// How many times it has been written out.
    times: usize,
}

impl Given {
    /// Whether it makes no difference when it is worked out, or how often.
    fn is_free(&self) -> bool {
        match &self.arg {
            Arg::Unrun(_) => true,
            Arg::Run(node) => matches!(**node, Node::Literal(_) | Node::Object(_) | Node::Packet(_) | Node::Packed(_) | Node::Passed(_)),
        }
    }
}

/// Writing out a body with what its holes are given in place of them. It is
/// gone through in the order it would run.
struct Filling<'a> {
    args: Vec<Given>,
    /// The holes of the caller that are used in those.
    names: Vec<Name>,
    /// Whether this is in a packet, which could run at any time.
    in_packet: bool,
    /// Whether anything about the world has been looked at yet, and whether
    /// anything could have been changed.
    looked: bool,
    changed: bool,
    inliner: &'a mut Inliner,
    vm: &'a mut Vm,
}

impl Filling<'_> {
    fn given(&self, name: &Name) -> Option<usize> {
        self.args.iter().position(|a| a.name == *name)
    }

    /// Note that something is worked out here, unless that could make a
    /// difference.
    fn work_out(&mut self, index: usize) -> Option<()> {
        self.args[index].times += 1;
        let (Arg::Run(node) | Arg::Unrun(node)) = &self.args[index].arg;
        if self.args[index].times > 1 && size(node) > SMALL {
            return None;
        }
        if self.args[index].is_free() {
            return Some(());
        }
        let Arg::Run(node) = &self.args[index].arg else { return Some(()) };
        if self.in_packet || self.changed || (self.args[index].used && size(node) > TINY) {
            return None;
        }
        if !self.args[index].quiet {
            // All those before it have to have been, and nothing else
            let before = self.args[..index].iter().all(|a| a.used || a.is_free());
            if self.looked || self.args[index].used || !before {
                return None;
            }
        }
        // One that changes nothing could still see what a later one changed
        if self.args[index + 1..].iter().any(|a| a.used && !a.quiet) {
            return None;
        }
        self.args[index].used = true;
        Some(())
    }

    /// The code in a hole is run here.
    fn ran(&mut self, node: &Rc<Node>) {
        if self.inliner.is_quiet(self.vm, node, 0) {
            self.looked = true;
        } else {
            self.changed = true;
        }
    }

    /// A hole named where it is run.
    fn hole(&mut self, name: &Name, asked: bool) -> Option<Rc<Node>> {
        let index = self.given(name)?;
        self.work_out(index)?;
        match self.args[index].arg.clone() {
            Arg::Unrun(node) => {
                self.ran(&node);
                Some(node)
            }
            Arg::Run(node) => {
                if is_plain(&node) {
                    return Some(if asked { node } else { again(&node) });
                }
                // If it is a packet, this is where that is run
                match &*node {
                    Node::Packed(code) => self.ran(code),
                    Node::Packet(_) | Node::Passed(_) => self.changed = true,
                    _ if !self.args[index].quiet => self.changed = true,
                    _ => self.looked = true,
                }
                Some(again(&node))
            }
        }
    }

    /// What is in a hole, not run.
    fn held(&mut self, name: &Name, asked: bool) -> Option<Rc<Node>> {
        let index = self.given(name)?;
        self.work_out(index)?;
        match self.args[index].arg.clone() {
            Arg::Unrun(node) => Some(packed(&node)),
            Arg::Run(node) if asked || self.args[index].is_free() => Some(node),
            Arg::Run(_) => None,
        }
    }

    /// Whether this is something known, or a hole for a value and not code.
    fn is_value(&self, node: &Node) -> bool {
        match node {
            Node::Literal(_) | Node::Object(_) => true,
            Node::Local(name) => self.given(name).is_some_and(|i| match &self.args[i].arg {
                Arg::Run(node) => !matches!(**node, Node::Packed(_)),
                Arg::Unrun(_) => false,
            }),
            _ => false,
        }
    }

    fn all(&mut self, nodes: &[Rc<Node>]) -> Option<Vec<Rc<Node>>> {
        nodes.iter().map(|n| self.fill(n, true)).collect()
    }

    fn packet(&mut self, node: &Rc<Node>) -> Option<Rc<Node>> {
        let outer = (std::mem::replace(&mut self.in_packet, true), self.looked, self.changed);
        let filled = self.fill(node, false);
        (self.in_packet, self.looked, self.changed) = outer;
        filled
    }

    /// Ways it could go from here, only one of which it will.
    fn either(&mut self, call: HostCall, nodes: &[(&Rc<Node>, bool)], or_none: bool) -> Option<Vec<Rc<Node>>> {
        let begun: Vec<bool> = self.args.iter().map(|a| a.used).collect();
        let (looked, changed) = (self.looked, self.changed);
        let mut after = (looked, changed);
        let mut ends: Vec<Vec<bool>> = if or_none { vec![begun.clone()] } else { Vec::new() };
        let mut filled = Vec::new();
        for (node, asked) in nodes {
            for (arg, used) in self.args.iter_mut().zip(&begun) {
                arg.used = *used;
            }
            (self.looked, self.changed) = (looked, changed);
            filled.push(self.part(call, node, *asked)?);
            after = (after.0 | self.looked, after.1 | self.changed);
            ends.push(self.args.iter().map(|a| a.used).collect());
        }
        (self.looked, self.changed) = after;
        for (index, arg) in self.args.iter_mut().enumerate() {
            arg.used = ends.iter().any(|end| end[index]);
            // One that does something must be worked out whichever it is
            if !arg.quiet && !arg.is_free() && arg.used && !ends.iter().all(|end| end[index]) {
                return None;
            }
        }
        Some(filled)
    }

    /// An argument of a host call that runs it itself.
    fn part(&mut self, call: HostCall, node: &Rc<Node>, asked: bool) -> Option<Rc<Node>> {
        let filled = self.fill(node, asked)?;
        Some(match &**node {
            _ if call == HostCall::AddressOf => filled,
            _ if node.is_run_once() => once(&filled),
            _ => still_run(filled),
        })
    }

    /// `asked` is whether this is only ever asked, and not told.
    fn fill(&mut self, node: &Rc<Node>, asked: bool) -> Option<Rc<Node>> {
        Some(match &**node {
            // It could be what a loop is to call each item, which would then
            // hide a hole of the caller's
            Node::Literal(Value::Text(text)) if self.names.iter().any(|n| **n == **text) => return None,
            Node::Literal(_) | Node::Object(_) => node.clone(),
            Node::Variable(_) => {
                self.looked = true;
                node.clone()
            }
            Node::Local(name) => return self.hole(name, asked),
            Node::Packet(name) | Node::Passed(name) => return self.held(name, asked),
            Node::Line(_, inner) => return self.fill(inner, asked),
            Node::Again(inner) => {
                let filled = self.fill(inner, true)?;
                // What it gives could do anything when it is run
                self.changed = true;
                again(&filled)
            }
            Node::Once(inner) => once(&self.fill(inner, asked)?),
            Node::Later(inner) => {
                let filled = self.fill(inner, true)?;
                self.changed = true;
                if is_plain(&filled) { filled } else { rc(Node::Later(filled)) }
            }
            Node::Packed(inner) => packed_code(&self.packet(inner)?),
            Node::List(nodes) => rc(Node::List(self.all(nodes)?)),
            Node::Block(nodes) => {
                let last = nodes.len();
                let mut filled = Vec::with_capacity(last);
                for (index, node) in nodes.iter().enumerate() {
                    filled.push(self.fill(node, asked && index + 1 == last)?);
                }
                match &filled[..] {
                    [one] if !one.is_run_once() => one.clone(),
                    _ => rc(Node::Block(filled)),
                }
            }
            Node::Call { def, args } => {
                let mut filled = Vec::with_capacity(args.len());
                for (name, arg) in args {
                    filled.push((*name, match arg {
                        Arg::Run(node) => Arg::Run(self.fill(node, true)?),
                        Arg::Unrun(node) => match &**node {
                            Node::Local(hole) => match &*self.held(hole, true)? {
                                Node::Packed(code) => Arg::Unrun(code.clone()),
                                Node::Passed(name) => Arg::Unrun(rc(Node::Local(*name))),
                                other => Arg::Run(rc(other.clone())),
                            },
                            _ => match &*packed_code(&self.packet(node)?) {
                                Node::Packed(code) => Arg::Unrun(code.clone()),
                                other => Arg::Run(rc(other.clone())),
                            },
                        },
                    }));
                }
                if self.inliner.is_quiet_def(self.vm, *def, 0) {
                    self.looked = true;
                } else {
                    self.changed = true;
                }
                self.inliner.call(self.vm, *def, &filled).unwrap_or_else(|| rc(Node::Call { def: *def, args: filled }))
            }
            Node::Host { name, args } => return self.host(*name, args, asked),
            // These have names of their own, which could hide others
            Node::Let(..) | Node::Named(..) | Node::Deferred(..) | Node::Place(_) | Node::Choice { .. } => return None,
        })
    }

    fn host(&mut self, name: HostCall, args: &[Rc<Node>], asked: bool) -> Option<Rc<Node>> {
        use HostCall::*;
        let filled = match (name, args) {
            (If, [test, yes, no]) => {
                let mut filled = vec![self.part(name, test, true)?];
                filled.extend(self.either(name, &[(yes, asked), (no, asked)], false)?);
                filled
            }
            (If, [test, yes]) => {
                let mut filled = vec![self.part(name, test, true)?];
                filled.extend(self.either(name, &[(yes, asked)], true)?);
                filled
            }
            (And | Or, [first, second]) => {
                let mut filled = vec![self.part(name, first, asked || name == Or)?];
                filled.extend(self.either(name, &[(second, asked || name == Or)], true)?);
                filled
            }
            (Fact | Deed, [ask, rest @ ..]) => {
                let mut ways = vec![(ask, true)];
                ways.extend(rest.iter().map(|n| (n, false)));
                self.either(name, &ways, false)?
            }
            (BeginFrom, [what, rest @ ..]) => {
                let mut ways = vec![(what, asked)];
                ways.extend(rest.iter().map(|n| (n, true)));
                self.either(name, &ways, false)?
            }
            (Not | Run | Assert | CatchStop | AddressOf, [what]) => vec![self.part(name, what, asked && matches!(name, Not | Run))?],
            _ if name.is_form() => return None,
            // One with a name for each item gives that to the code it runs,
            // which could then hide another
            (Map | Filter, [_, _, code]) | (Reduce, [_, _, _, _, code]) if !matches!(**code, Node::Local(_) | Node::Packet(_) | Node::Passed(_)) => return None,
            // Each is worked out in turn, as they would have been before the
            // call, and only then is any that is a packet run
            _ if args.iter().enumerate().all(|(index, n)| self.is_value(n) && !takes_code(name, index, args.len())) => {
                let mut filled = Vec::with_capacity(args.len());
                for arg in args {
                    let Node::Local(hole) = &**arg else {
                        filled.push(self.fill(arg, true)?);
                        continue;
                    };
                    let index = self.given(hole)?;
                    self.work_out(index)?;
                    let (Arg::Run(node) | Arg::Unrun(node)) = &self.args[index].arg;
                    filled.push(match &**node {
                        Node::Packet(_) | Node::Passed(_) => again(node),
                        _ if is_plain(node) => node.clone(),
                        _ => rc(Node::Later(node.clone())),
                    });
                }
                if !is_quiet_call(name) || filled.iter().any(|n| matches!(**n, Node::Later(_) | Node::Local(_)) && !self.inliner.is_quiet(self.vm, n, 0)) {
                    self.changed = true;
                } else {
                    self.looked = true;
                }
                filled
            }
            _ => {
                let mut filled = Vec::with_capacity(args.len());
                for (index, arg) in args.iter().enumerate() {
                    filled.push(match &**arg {
                        Node::Local(hole) if takes_code(name, index, args.len()) => self.held(hole, true)?,
                        _ => self.all(std::slice::from_ref(arg))?.remove(0),
                    });
                }
                if !is_quiet_call(name) {
                    self.changed = true;
                } else if !name.is_settled() {
                    self.looked = true;
                }
                filled
            }
        };
        Some(self.inliner.host(self.vm, name, filled))
    }
}

/// A packet of code that has been filled in. If it is only a hole now, it
/// still has to be a packet that asks for that.
fn packed_code(node: &Rc<Node>) -> Rc<Node> {
    match &**node {
        Node::Local(_) => rc(Node::Packed(rc(Node::Block(vec![node.clone()])))),
        _ => rc(Node::Packed(node.clone())),
    }
}
