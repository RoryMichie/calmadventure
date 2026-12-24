//! Finding code that is told and can only be asked, or the other way about,
//! before anyone plays. `gold > 5` on a line of its own does nothing, and
//! `if move the lamp to the den` has no answer.
//!
//! Each definition is looked at once for each way it can be used, which
//! gives either what is wrong with that, or how it uses its holes. A use of
//! it then only has to look at what it puts in them. Code that is kept for
//! later is only wrong if it could be neither told nor asked.

use crate::host::{takes_code, HostCall};
use crate::vm::{Mode, Signal, Vm};
use crate::world::*;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Use {
    Run(Mode),
    /// As the name of something to be changed.
    Place,
}

const ASK: Use = Use::Run(Mode::Ask);
const TELL: Use = Use::Run(Mode::Tell);

/// What is wrong, and the line it is on where that is known.
#[derive(Debug, Clone)]
pub struct Wrong {
    pub line: u32,
    pub what: String,
}

type Checked = Result<(), Wrong>;

/// What a definition does with its holes.
type Needs = Vec<(Name, Use)>;

fn wrong(what: impl Into<String>) -> Checked {
    Err(Wrong { line: 0, what: what.into() })
}

fn refused(usage: Use) -> Checked {
    match usage {
        Use::Run(mode) => wrong(format!("this {}", mode.wrong())),
        Use::Place => wrong("this can be asked, but not changed"),
    }
}

/// Where some code is: the definition whose holes it can see, what those
/// are used for, and what `let` has made.
struct Inside<'a> {
    elems: &'a [Elem],
    needs: Needs,
    made: Vec<Name>,
}

impl Inside<'_> {
    fn kind(&self, name: &Name) -> Option<&Kind> {
        self.elems.iter().find_map(|e| match e {
            Elem::Hole { name: n, kind } if n == name => Some(kind),
            _ => None,
        })
    }

    fn need(&mut self, name: &Name, usage: Use) {
        if !self.needs.contains(&(name.clone(), usage)) {
            self.needs.push((name.clone(), usage));
        }
    }
}

#[derive(Default)]
pub struct Checker {
    /// None while it is being worked out, for what comes back to itself.
    known: HashMap<(usize, Use), Option<Result<Rc<Needs>, Wrong>>>,
}

impl Checker {
    /// What is wrong with a definition, however it is used.
    pub fn definition(&mut self, vm: &mut Vm, index: usize) -> Checked {
        let def = vm.world.defs[index].clone();
        if !matches!(def.body, Body::Source { .. }) {
            return Ok(());
        }
        let asked = self.needs(vm, index, ASK);
        // A guard is only ever asked
        if &*def.group == "guard" {
            return asked.map(|_| ());
        }
        let told = if asked.is_ok() { return Ok(()) } else { self.needs(vm, index, TELL) };
        match (asked, told) {
            (Err(asked), Err(told)) => Err(if told.line > 0 { told } else { asked }),
            _ => Ok(()),
        }
    }

    /// What is wrong with a statement at the top level.
    pub fn statement(&mut self, vm: &mut Vm, node: &Rc<Node>) -> Checked {
        self.check(vm, node, TELL, &mut Inside { elems: &[], needs: Vec::new(), made: Vec::new() })
    }

    fn needs(&mut self, vm: &mut Vm, index: usize, usage: Use) -> Result<Rc<Needs>, Wrong> {
        let key = (index, usage);
        if let Some(known) = self.known.get(&key) {
            return known.clone().unwrap_or_else(|| Ok(Rc::default()));
        }
        self.known.insert(key, None);
        let def = vm.world.defs[index].clone();
        let mut inside = Inside { elems: &def.elems, needs: Vec::new(), made: Vec::new() };
        let result = match &def.body {
            Body::Packet(_) => Ok(()),
            Body::Versions(versions) => versions.iter().try_for_each(|version| {
                let needs = self.needs(vm, *version, usage)?;
                let theirs = vm.world.defs[*version].clone();
                for (name, usage) in needs.iter() {
                    let place = crate::pattern::holes(&theirs.elems).position(|n| n == name);
                    if let Some(own) = place.and_then(|p| crate::pattern::holes(&def.elems).nth(p)) {
                        inside.need(own, *usage);
                    }
                }
                Ok(())
            }),
            Body::Source { group, .. } => match vm.compiled(index) {
                // Already an error of its own
                Err(_) => Ok(()),
                Ok(node) if &**group == "tail" => self.part(vm, &node, usage, &mut inside),
                Ok(node) => self.check(vm, &node, usage, &mut inside),
            },
        };
        let result = result.map(|_| Rc::new(inside.needs));
        self.known.insert(key, Some(result.clone()));
        result
    }

    /// Whether it is wrong both to tell something and to ask it.
    fn either(&mut self, vm: &mut Vm, node: &Rc<Node>, inside: &mut Inside) -> Checked {
        let outer = std::mem::take(&mut inside.needs);
        let told = self.check(vm, node, TELL, inside);
        let result = if told.is_ok() { Ok(()) } else { self.check(vm, node, ASK, inside).or(told) };
        inside.needs = outer;
        result
    }

    /// Code that is run as soon as it is reached, even if it is in braces.
    fn part(&mut self, vm: &mut Vm, node: &Rc<Node>, usage: Use, inside: &mut Inside) -> Checked {
        match packed(vm, node) {
            Some(held) => self.check(vm, &held, usage, inside),
            None => self.check(vm, node, usage, inside),
        }
    }

    fn check(&mut self, vm: &mut Vm, node: &Rc<Node>, usage: Use, inside: &mut Inside) -> Checked {
        match &**node {
            Node::Line(line, inner) => self.check(vm, inner, usage, inside).map_err(|wrong| Wrong { line: if wrong.line > 0 { wrong.line } else { *line }, ..wrong }),
            Node::Literal(_) | Node::Object(_) if usage != ASK && usage != TELL => refused(usage),
            Node::Literal(_) | Node::Object(_) | Node::Place(_) | Node::Choice { .. } => Ok(()),
            // Not made until a story has passed this
            Node::Packed(_) | Node::Passed(_) | Node::Again(_) | Node::Later(_) | Node::Once(_) => Ok(()),
            Node::Variable(_) if usage == Use::Run(Mode::Untell) => refused(usage),
            Node::Variable(_) => Ok(()),
            Node::Named(_, inner) | Node::Deferred(_, inner) => self.check(vm, inner, usage, inside),
            Node::Local(name) if inside.made.contains(name) => Ok(()),
            Node::Local(name) if inside.kind(name).is_some() => {
                inside.need(name, usage);
                Ok(())
            }
            Node::Local(name) if usage == Use::Place => wrong(format!("\"{name}\" is a hole filled with a value, so it can't be changed")),
            Node::Local(_) => Ok(()),
            // Kept for later, but some holes say what for
            Node::Packet(name) => {
                let usage = match inside.kind(name) {
                    Some(Kind::Group { group, .. }) if &**group == "tail" => Some(TELL),
                    Some(Kind::Group { question: true, .. }) => Some(ASK),
                    _ => None,
                };
                usage.into_iter().for_each(|usage| inside.need(name, usage));
                Ok(())
            }
            Node::List(nodes) => nodes.iter().try_for_each(|n| self.check(vm, n, ASK, inside)),
            Node::Let(_, inner) => self.check(vm, inner, ASK, inside),
            Node::Block(nodes) => {
                if nodes.len() != 1 && usage != ASK && usage != TELL {
                    return refused(usage);
                }
                let made = inside.made.len();
                let mut result = Ok(());
                let mut facts = 0;
                for (index, node) in nodes.iter().enumerate() {
                    let last = index + 1 == nodes.len();
                    result = self.check(vm, node, if last { usage } else { TELL }, inside);
                    if let Node::Let(name, _) = &**node {
                        inside.made.push(name.clone());
                    }
                    if usage == ASK && is_fact(vm, node) {
                        facts += 1;
                        if last && facts > 1 && result.is_ok() {
                            result = wrong("this makes several things so, and would only ask about the last. To ask about them all, join them with \"and\"; if the last is the answer, put it in brackets");
                        }
                    }
                    if result.is_err() {
                        break;
                    }
                }
                inside.made.truncate(made);
                result
            }
            Node::Call { def, args } => {
                for (_, arg) in args {
                    if let Arg::Run(node) = arg {
                        self.check(vm, node, ASK, inside)?;
                    }
                }
                let needs = match self.needs(vm, *def, usage) {
                    Ok(needs) => needs,
                    // If it is wrong anyway, that is said of the definition
                    Err(_) if self.definition(vm, *def).is_err() => return Ok(()),
                    Err(Wrong { what, .. }) => {
                        let head = &vm.world.defs[*def].head;
                        let what = if what.starts_with("this ") && !what.contains(": \"") { format!("{what}: \"{head}\"") } else { what };
                        return wrong(what);
                    }
                };
                for (name, arg) in args {
                    let mut used = false;
                    for (_, usage) in needs.iter().filter(|(n, _)| n == name) {
                        used = true;
                        match arg {
                            Arg::Unrun(node) => self.check(vm, node, *usage, inside)?,
                            Arg::Run(node) => {
                                if let Some(held) = packed(vm, node) {
                                    self.check(vm, &held, *usage, inside)?;
                                } else if *usage == Use::Place {
                                    return wrong("this can be asked, but not changed");
                                }
                            }
                        }
                    }
                    if let (Arg::Unrun(node), false) = (arg, used) {
                        self.either(vm, node, inside)?;
                    }
                }
                Ok(())
            }
            Node::Host { name, args } => self.host(vm, *name, args, usage, inside),
        }
    }

    fn host(&mut self, vm: &mut Vm, call: HostCall, args: &[Rc<Node>], usage: Use, inside: &mut Inside) -> Checked {
        // The ones that run what they are given
        match (call.name(), args, usage) {
            ("run", [what], _) => return self.part(vm, what, usage, inside),
            ("address-of", [what], _) => return self.check(vm, what, Use::Place, inside),
            ("peek", [of], Use::Place) => return self.check(vm, of, ASK, inside),
            (_, _, Use::Place) => return refused(usage),
            ("fact" | "deed", [ask, ..], ASK) => {
                if let Some(message) = fails(vm, ask) {
                    return wrong(message);
                }
                return self.part(vm, ask, ASK, inside);
            }
            ("fact" | "deed", _, _) => {
                let how = args.get(if usage == TELL { 1 } else { 2 });
                let Some(how) = how else { return refused(usage) };
                if let Some(message) = fails(vm, how) {
                    return wrong(message);
                }
                return self.part(vm, how, TELL, inside);
            }
            ("and", [x, y], ASK | TELL) | ("or", [x, y], ASK) => {
                self.part(vm, x, usage, inside)?;
                return self.part(vm, y, usage, inside);
            }
            ("and" | "or", _, _) => return refused(usage),
            ("not", [what], _) => {
                let usage = match usage {
                    TELL => Use::Run(Mode::Untell),
                    ASK => ASK,
                    _ => TELL,
                };
                return self.part(vm, what, usage, inside);
            }
            ("if", [test, branches @ ..], _) => {
                self.part(vm, test, ASK, inside)?;
                return branches.iter().try_for_each(|b| self.part(vm, b, usage, inside));
            }
            ("while", [test, body], _) => {
                self.part(vm, test, ASK, inside)?;
                return self.part(vm, body, TELL, inside);
            }
            ("template", _, TELL) => return wrong("this text is never said. To say it, put \"say\" before it"),
            ("tell" | "catch-stop", [what], _) => return self.part(vm, what, TELL, inside),
            _ => {}
        }
        let can = match usage {
            Use::Run(mode) => call.can(mode) && !(mode == Mode::Ask && call.only_does()),
            Use::Place => false,
        };
        if !can {
            return refused(usage);
        }
        for (index, arg) in args.iter().enumerate() {
            let held = match &**arg {
                Node::Local(_) if takes_code(call, index, args.len()) => Some(arg.clone()),
                _ => {
                    self.check(vm, arg, ASK, inside)?;
                    packed(vm, arg)
                }
            };
            let usage = match (call.name(), index) {
                ("map" | "with-it", _) => Some(usage),
                ("filter" | "find" | "path", _) | ("watch" | "watch-each", 0) => Some(ASK),
                ("watch" | "watch-each", 1) | ("define", 2) => Some(TELL),
                _ => None,
            };
            if let (Some(held), Some(usage), true) = (held, usage, takes_code(call, index, args.len())) {
                self.check(vm, &held, usage, inside)?;
            }
        }
        Ok(())
    }
}

/// The one thing in a block of one.
pub fn single(node: &Rc<Node>) -> Rc<Node> {
    match &**node {
        Node::Line(_, inner) | Node::Named(_, inner) | Node::Deferred(_, inner) => single(inner),
        Node::Block(nodes) if nodes.len() == 1 => single(&nodes[0]),
        _ => node.clone(),
    }
}

/// What is in the packet some code gives, if it is only that: braces, or
/// what comes after an `if`.
fn packed(vm: &mut Vm, node: &Rc<Node>) -> Option<Rc<Node>> {
    let Node::Call { def, args } = &*single(node) else { return None };
    if !matches!(vm.world.defs[*def].body, Body::Source { .. }) {
        return None;
    }
    let body = single(&vm.compiled(*def).ok()?);
    let Node::Packet(hole) = &*body else { return None };
    args.iter().find(|(name, _)| name == hole).and_then(|(_, arg)| match arg {
        Arg::Unrun(node) => Some(node.clone()),
        Arg::Run(_) => None,
    })
}

/// Whether a line is something that can be so or not, and made so.
fn is_fact(vm: &mut Vm, node: &Rc<Node>) -> bool {
    match &*single(node) {
        Node::Call { def, .. } => vm.is_fact(*def),
        Node::Host { name, .. } => *name == HostCall::Fact,
        _ => false,
    }
}

/// What code always says is wrong, if that is all it does.
fn fails(vm: &mut Vm, node: &Rc<Node>) -> Option<String> {
    let node = single(node);
    let only_fails = match &*node {
        Node::Host { name, .. } => *name == HostCall::Panic,
        Node::Call { def, args } if args.is_empty() => {
            matches!(&*single(&vm.compiled(*def).ok()?), Node::Host { name: HostCall::Panic, .. })
        }
        _ => false,
    };
    if !only_fails {
        return None;
    }
    match vm.look(&node) {
        Err(Signal::Fault(message)) => message.lines().next().map(String::from),
        _ => None,
    }
}
