//! Asking about a condition without running it: what it requires, whether
//! it implies another, and at what moments it could be true. A packet is
//! unfolded through every definition it uses until only host calls are
//! left, so it makes no difference what words a condition was written in.
//!
//! All of this errs one way. What can't be worked out is a requirement of
//! its own, implied by nothing but the same thing written again.

use crate::host::{takes_code, HostCall};
use crate::vm::Vm;
use crate::world::*;
use std::collections::BTreeMap;
use std::rc::Rc;

const MAX_UNFOLDING: usize = 60;

/// A condition, or a value in one, unfolded.
#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    Known(Value),
    Variable(u32),
    /// Every one of these.
    And(Vec<Rc<Term>>),
    /// Any one of these.
    Or(Vec<Rc<Term>>),
    Not(Rc<Term>),
    /// Any other host call. `block` and `packet` are also kept so.
    Host(String, Vec<Rc<Term>>),
    Unknown,
}

use Term::*;

impl Term {
    fn known(&self) -> bool {
        match self {
            Unknown => false,
            Known(_) | Variable(_) => true,
            Not(inner) => inner.known(),
            And(parts) | Or(parts) | Host(_, parts) => parts.iter().all(|p| p.known()),
        }
    }

    fn host(&self, wanted: &str) -> Option<(&Term, &Term)> {
        match self {
            Host(name, args) if name == wanted && args.len() == 2 => Some((&args[0], &args[1])),
            _ => None,
        }
    }
}

/// What a hole holds while unfolding.
#[derive(Clone)]
enum Held {
    Term(Rc<Term>),
    /// Code not yet unfolded, since what `it` is depends on where it runs.
    Code(Rc<Node>, Scope),
    /// A value from when the packet was made.
    Fixed(Value),
}

#[derive(Clone)]
enum Scope {
    /// The holes in force where a packet was made.
    Made(Env),
    Holes(Rc<Vec<(Name, Held)>>, Rc<Scope>),
}

impl Scope {
    fn look_up(&self, name: &Name) -> Option<Held> {
        match self {
            Scope::Made(env) => look_up(env, name).map(|value| match value {
                // What is in it may change
                Value::Cell(id) => Held::Term(Rc::new(Host("cell".into(), vec![Rc::new(Known(Value::Number(*id as i64)))]))),
                value => Held::Fixed(value.clone()),
            }),
            Scope::Holes(holes, outer) => match holes.iter().find(|(n, _)| n == name) {
                Some((_, held)) => Some(held.clone()),
                None => outer.look_up(name),
            },
        }
    }
}

struct Unfolder<'a> {
    vm: &'a mut Vm,
    it: Rc<Term>,
    /// What a description is a test of, where that isn't `it`.
    item: Option<Rc<Term>>,
    /// What `called` has named so far.
    named: BTreeMap<Name, Held>,
    depth: usize,
}

fn truth(value: bool) -> Rc<Term> {
    Rc::new(Known(Value::Bool(value)))
}

/// `And` or `Or`, flattened, with the parts that make no difference gone.
fn joined(parts: [Rc<Term>; 2], every: bool, vm: &Vm) -> Rc<Term> {
    let mut kept: Vec<Rc<Term>> = Vec::new();
    for part in parts {
        match &*part {
            Known(value) if vm.truth(value) == every => {}
            Known(_) => return truth(!every),
            And(more) if every => kept.extend(more.iter().cloned()),
            Or(more) if !every => kept.extend(more.iter().cloned()),
            _ => kept.push(part),
        }
    }
    match kept.len() {
        0 => truth(every),
        1 => kept.remove(0),
        _ => Rc::new(if every { And(kept) } else { Or(kept) }),
    }
}

impl Unfolder<'_> {
    /// What some code comes to.
    fn unfold(&mut self, node: &Rc<Node>, scope: &Scope) -> Held {
        if self.depth > MAX_UNFOLDING {
            return Held::Term(Rc::new(Unknown));
        }
        self.depth += 1;
        let held = self.unfold_node(node, scope);
        self.depth -= 1;
        held
    }

    fn unfold_node(&mut self, node: &Rc<Node>, scope: &Scope) -> Held {
        let term = |t: Term| Held::Term(Rc::new(t));
        match &**node {
            Node::Literal(value) => Held::Fixed(value.clone()),
            Node::Object(id) => Held::Fixed(Value::Object(*id)),
            Node::Variable(id) => term(Variable(*id)),
            Node::Packet(name) => scope.look_up(name).unwrap_or_else(|| term(Unknown)),
            Node::Local(name) => match scope.look_up(name) {
                Some(held) => self.run(held),
                None => term(Unknown),
            },
            Node::Block(nodes) if nodes.len() == 1 => self.unfold(&nodes[0], scope),
            Node::Block(nodes) => self.opaque("block", None, nodes, scope),
            Node::List(nodes) => self.opaque("list", None, nodes, scope),
            Node::Named(names, inner) => {
                let holes = names.iter().filter_map(|n| self.named.get(n).map(|held| (n.clone(), held.clone()))).collect();
                self.unfold(inner, &Scope::Holes(Rc::new(holes), Rc::new(scope.clone())))
            }
            Node::Deferred(_, inner) | Node::Line(_, inner) => self.unfold(inner, scope),
            Node::Choice { .. } | Node::Let(..) | Node::Place(_) => term(Unknown),
            Node::Packed(inner) => Held::Code(inner.clone(), scope.clone()),
            Node::Passed(name) => scope.look_up(name).unwrap_or_else(|| term(Unknown)),
            Node::Again(inner) | Node::Later(inner) => {
                let held = self.unfold(inner, scope);
                self.run(held)
            }
            Node::Once(inner) => self.unfold(inner, scope),
            Node::Call { def, args } => {
                let mut holes = Vec::with_capacity(args.len());
                for (name, arg) in args {
                    let held = match arg {
                        Arg::Run(node) => self.unfold(node, scope),
                        Arg::Unrun(node) => match &**node {
                            Node::Local(name) => scope.look_up(name).unwrap_or_else(|| term(Unknown)),
                            _ => Held::Code(node.clone(), scope.clone()),
                        },
                    };
                    holes.push((name.clone(), held));
                }
                let holes = Rc::new(holes);
                let body = self.vm.world.defs[*def].clone();
                match &body.body {
                    Body::Packet(Value::Code(code)) => {
                        let node = code.read(Some(&self.vm.world));
                        self.unfold(&node, &Scope::Holes(holes, Rc::new(Scope::Made(code.env.clone()))))
                    }
                    Body::Packet(value) => Held::Fixed(value.clone()),
                    // Which version it is depends on what it is given, so
                    // all that is known is what it was asked
                    Body::Versions(_) => {
                        let mut parts = vec![Rc::new(Known(Value::Number(*def as i64)))];
                        for (_, held) in holes.iter() {
                            parts.push(self.term(held.clone()));
                        }
                        term(Host("routine".into(), parts))
                    }
                    Body::Source { group, .. } => {
                        let Ok(node) = self.vm.compiled(*def) else { return term(Unknown) };
                        let held = self.unfold(&node, &Scope::Holes(holes, Rc::new(Scope::Made(None))));
                        if &**group == "tail" { self.run(held) } else { held }
                    }
                }
            }
            Node::Host { name, args } => self.host(*name, args, scope),
        }
    }

    /// An argument of a host call, which may be one it takes as code.
    fn given(&mut self, call: Option<HostCall>, args: &[Rc<Node>], index: usize, scope: &Scope) -> Held {
        match &*args[index] {
            Node::Local(hole) if call.is_some_and(|call| takes_code(call, index, args.len())) => {
                scope.look_up(hole).unwrap_or_else(|| Held::Term(Rc::new(Unknown)))
            }
            _ => self.unfold(&args[index], scope),
        }
    }

    /// An argument that the host call runs.
    fn part(&mut self, node: &Rc<Node>, scope: &Scope) -> Rc<Term> {
        let held = self.unfold(node, scope);
        let held = self.run(held);
        self.term(held)
    }

    fn host(&mut self, call: HostCall, args: &[Rc<Node>], scope: &Scope) -> Held {
        match (call.name(), args) {
            ("true", []) => Held::Term(truth(true)),
            ("false", []) => Held::Term(truth(false)),
            ("nothing", []) => Held::Fixed(Value::Nothing),
            ("it", []) => Held::Term(self.it.clone()),
            ("item", []) => Held::Term(self.item.as_ref().unwrap_or(&self.it).clone()),
            // What it is to ask it comes first
            ("run" | "just-happened" | "fact" | "deed" | "begin-from", [what, ..]) => {
                let held = self.unfold(what, scope);
                self.run(held)
            }
            ("and", [x, y]) => {
                // Left first, since it may name what is in the right
                let (x, y) = (self.part(x, scope), self.part(y, scope));
                Held::Term(joined([x, y], true, self.vm))
            }
            ("or", [x, y]) => {
                let (x, y) = (self.part(x, scope), self.part(y, scope));
                Held::Term(joined([x, y], false, self.vm))
            }
            // Out of a list that is already made, as a rule is
            ("nth", [items, place]) => {
                let (items, place) = (self.unfold(items, scope), self.unfold(place, scope));
                let (items, place) = (self.term(items), self.term(place));
                if let (Known(Value::List(values)), Known(Value::Number(place))) = (&*items, &*place) {
                    if let Some(value) = usize::try_from(place - 1).ok().and_then(|i| values.get(i)) {
                        return Held::Fixed(value.clone());
                    }
                }
                Held::Term(Rc::new(Host("nth".into(), vec![items, place])))
            }
            ("with-it", [value, _]) => {
                let value = self.unfold(value, scope);
                let value = self.term(value);
                let packet = self.given(Some(call), args, 1, scope);
                let outer = (std::mem::replace(&mut self.it, value), self.item.take());
                let held = self.run(packet);
                (self.it, self.item) = outer;
                held
            }
            ("with-item", [value, _]) => {
                let value = self.unfold(value, scope);
                let value = self.term(value);
                let packet = self.given(Some(call), args, 1, scope);
                let outer = self.item.replace(value);
                let held = self.run(packet);
                self.item = outer;
                held
            }
            ("bind-name", [called]) => {
                let called = self.unfold(called, scope);
                if let Known(Value::Text(text)) = &*self.term(called) {
                    let name = crate::matcher::plain_name(text);
                    let item = self.item.as_ref().unwrap_or(&self.it).clone();
                    self.named.insert(name.as_str().into(), Held::Term(item));
                }
                Held::Term(truth(true))
            }
            ("not", [what]) => {
                Held::Term(match &*self.part(what, scope) {
                    Known(value) => truth(!self.vm.truth(value)),
                    Not(inner) => inner.clone(),
                    other => Rc::new(Not(Rc::new(other.clone()))),
                })
            }
            ("if", [test, yes, rest @ ..]) => {
                let test = self.part(test, scope);
                let yes = self.part(yes, scope);
                let no = rest.first().map_or_else(|| truth(false), |no| self.part(no, scope));
                let settled = |t: &Term| if let Known(value) = t { Some(self.vm.truth(value)) } else { None };
                Held::Term(match (settled(&test), settled(&yes), settled(&no)) {
                    (Some(true), _, _) => yes,
                    (Some(false), _, _) => no,
                    (_, _, Some(false)) => joined([test, yes], true, self.vm),
                    (_, Some(true), _) => joined([test, no], false, self.vm),
                    _ => Rc::new(Host("if".into(), vec![test, yes, no])),
                })
            }
            ("peek", [place]) => {
                let place = self.unfold(place, scope);
                let place = self.term(place);
                if let Host(name, args) = &*place {
                    if let ("variable-address", [of]) = (name.as_str(), &args[..]) {
                        if let Known(Value::Variable(id)) = **of {
                            return Held::Term(Rc::new(Variable(id)));
                        }
                    }
                }
                Held::Term(Rc::new(Host("peek".into(), vec![place])))
            }
            _ => self.opaque(call.name(), Some(call), args, scope),
        }
    }

    fn opaque(&mut self, name: &str, call: Option<HostCall>, nodes: &[Rc<Node>], scope: &Scope) -> Held {
        let mut args = Vec::with_capacity(nodes.len());
        for index in 0..nodes.len() {
            let held = self.given(call, nodes, index, scope);
            // These run a test of each item, and leave `it` as it was
            let tests = index == 1 && matches!(call, Some(HostCall::FilterItems | HostCall::FindItem));
            args.push(if tests { self.closure(held, false) } else { self.term(held) });
        }
        // Numbers and plain quotes, as they are written
        let fixed = |t: &Rc<Term>| if let Known(Value::Text(text)) = &**t { Some(text.to_string()) } else { None };
        let known = match (name, &args[..]) {
            ("parse-number", [text]) => fixed(text).and_then(|t| t.trim().parse().ok()).map(Value::Number),
            // Which of two tests a value needs can depend on its type
            ("type", [of]) => if let Known(value) = &**of { Some(Value::Text(value.type_name().into())) } else { None },
            ("equal", [a, b]) => fixed(a).zip(fixed(b)).map(|(a, b)| Value::Bool(a == b)),
            ("template", [parts]) => match &**parts {
                Host(list, parts) if list == "list" => parts.iter().map(fixed).collect::<Option<String>>().map(|t| Value::Text(t.into())),
                _ => None,
            },
            _ => None,
        };
        if let Some(value) = known {
            return Held::Term(Rc::new(Known(value)));
        }
        Held::Term(Rc::new(Host(name.into(), args)))
    }

    fn run(&mut self, held: Held) -> Held {
        match held {
            Held::Code(node, scope) => self.unfold(&node, &scope),
            Held::Fixed(Value::Code(code)) => {
                let node = code.read(Some(&self.vm.world));
                self.unfold(&node, &Scope::Made(code.env.clone()))
            }
            held => held,
        }
    }

    fn term(&mut self, held: Held) -> Rc<Term> {
        match held {
            Held::Term(term) => term,
            // As it is when it is seen being made
            Held::Fixed(Value::Quote { ref parts, .. }) if parts.iter().all(|p| matches!(p, Value::Text(_))) => {
                let text = parts.iter().map(|p| if let Value::Text(text) = p { &**text } else { "" }).collect::<String>();
                Rc::new(Known(Value::Text(text.into())))
            }
            Held::Fixed(value) if !matches!(value, Value::Code(_)) => Rc::new(Known(value)),
            code => self.closure(code, true),
        }
    }

    /// Code that something else will run, which says what the item will be,
    /// and what `it` will unless it leaves that alone.
    fn closure(&mut self, code: Held, sets_it: bool) -> Rc<Term> {
        let outer = (self.it.clone(), self.item.clone());
        if sets_it {
            (self.it, self.item) = (Rc::new(Host("it".into(), Vec::new())), None);
        } else {
            self.item = Some(Rc::new(Host("item".into(), Vec::new())));
        }
        let held = self.run(code);
        let inside = self.term(held);
        (self.it, self.item) = outer;
        Rc::new(Host("closure".into(), vec![inside]))
    }
}

/// Whether whenever `a` is true, `b` is. False when it can't be told.
pub fn implies(world: &World, a: &Term, b: &Term) -> bool {
    if a == b {
        return a.known();
    }
    match (a, b) {
        (Or(parts), _) => return parts.iter().all(|part| implies(world, part, b)),
        (_, And(parts)) => return parts.iter().all(|part| implies(world, a, part)),
        (Known(value), _) if is_false(value) => return true,
        (_, Known(value)) => return !is_false(value),
        _ => {}
    }
    if let Or(parts) = b {
        if parts.iter().any(|part| implies(world, a, part)) {
            return true;
        }
    }
    if let And(parts) = a {
        return parts.iter().any(|part| implies(world, part, b));
    }
    if let (Not(a), Not(b)) = (a, b) {
        return implies(world, b, a);
    }
    // Having taken a crown is having taken a treasure
    if let (Host(x, xs), Host(y, ys)) = (a, b) {
        if let (true, [x_which, x_since, _, x_test], [y_which, y_since, _, y_test]) = (x == "search-history" && y == "search-history", &xs[..], &ys[..]) {
            let inside = |term: &Term| if let Host(_, inside) = term { inside.first().cloned() } else { None };
            return x_which == y_which
                && x_since == y_since
                && x_since.known()
                && matches!((inside(x_test), inside(y_test)), (Some(x), Some(y)) if implies(world, &x, &y));
        }
    }
    let object = |term: &Term| if let Known(Value::Object(id)) = term { Some(*id) } else { None };
    // A crown is a treasure, and the gold crown is a crown
    if let Some((what, wide)) = b.host("is-instance") {
        let narrow = match (a.host("is-instance"), a.host("equal")) {
            (Some((x, kind)), _) if x == what && x.known() => object(kind),
            (_, Some((x, y))) if x == what && x.known() => object(y),
            (_, Some((x, y))) if y == what && y.known() => object(x),
            _ => None,
        };
        if let (Some(narrow), Some(wide)) = (narrow, object(wide)) {
            return world.is_a(narrow, wide);
        }
    }
    false
}

fn is_false(value: &Value) -> bool {
    use Value::*;
    matches!(value, Nothing | Bool(false) | Number(0))
}

/// A way for a condition to be true: what a variable has to be, and what
/// `@trigger-tag` says, so far as it says either.
pub type Moment = (Option<Value>, Option<Value>);

/// Every such way. None at all means that it can never be true.
pub fn moments(term: &Term, variable: u32) -> Vec<Moment> {
    match term {
        Known(value) if is_false(value) => Vec::new(),
        Or(parts) => {
            let mut all: Vec<Moment> = Vec::new();
            for moment in parts.iter().flat_map(|p| moments(p, variable)) {
                if !all.contains(&moment) {
                    all.push(moment);
                }
            }
            all
        }
        And(parts) => {
            let mut all: Vec<Moment> = vec![(None, None)];
            let both = |a: &Option<Value>, b: &Option<Value>| match (a, b) {
                (Some(a), Some(b)) if a != b => None,
                (a, b) => Some(a.clone().or(b.clone())),
            };
            for part in parts {
                let ways = moments(part, variable);
                let mut next: Vec<Moment> = Vec::new();
                for (a, b) in all.iter().flat_map(|a| ways.iter().map(move |b| (a, b))) {
                    if let (Some(value), Some(mark)) = (both(&a.0, &b.0), both(&a.1, &b.1)) {
                        if !next.contains(&(value.clone(), mark.clone())) {
                            next.push((value, mark));
                        }
                    }
                }
                all = next;
            }
            all
        }
        Host(name, args) if name == "trigger-tag" => match args.first().map(|a| &**a) {
            Some(Known(mark)) => vec![(None, Some(mark.clone()))],
            _ => vec![(None, None)],
        },
        _ => match term.host("equal") {
            Some((Variable(id), Known(value)) | (Known(value), Variable(id))) if *id == variable => vec![(Some(value.clone()), None)],
            _ => vec![(None, None)],
        },
    }
}

/// The most questions about what has been done that have to be answered for
/// a condition to be true.
pub fn most_recalled(term: &Term) -> usize {
    match term {
        Host(name, _) if name == "search-history" => 1,
        And(parts) | Host(_, parts) => parts.iter().map(|p| most_recalled(p)).sum(),
        Or(parts) => parts.iter().map(|p| most_recalled(p)).max().unwrap_or(0),
        Not(inner) => most_recalled(inner),
        _ => 0,
    }
}

/// What a condition says has been done at any time so far, as values of a
/// variable.
pub fn pasts(term: &Term, variable: u32, found: &mut Vec<Value>) {
    match term {
        And(parts) | Or(parts) => parts.iter().for_each(|p| pasts(p, variable, found)),
        Host(name, args) if name == "search-history" => {
            let [which, since, _, test] = &args[..] else { return };
            let ever = **which == Known(Value::Text("done".into())) && **since == Known(Value::Number(0));
            let Host(_, inside) = &**test else { return };
            for (value, _) in inside.iter().filter(|_| ever).flat_map(|t| moments(t, variable)) {
                if let Some(value) = value {
                    if !found.contains(&value) {
                        found.push(value);
                    }
                }
            }
        }
        _ => {}
    }
}

impl Vm {
    /// A packet unfolded. The answer is kept, since a packet never
    /// changes.
    pub fn requirements(&mut self, code: &Rc<Code>) -> Rc<Term> {
        let key = Rc::as_ptr(code) as usize;
        if let Some((_, term)) = self.unfolded.get(&key) {
            return term.clone();
        }
        let node = code.read(Some(&self.world));
        let mut unfolder = Unfolder { vm: self, it: Rc::new(Host("it".into(), Vec::new())), item: None, named: BTreeMap::new(), depth: 0 };
        let held = unfolder.unfold(&node, &Scope::Made(code.env.clone()));
        let held = unfolder.run(held);
        let term = unfolder.term(held);
        self.unfolded.insert(key, (code.clone(), term.clone()));
        term
    }

    /// What a version of a routine requires of what the routine is given.
    /// Its holes are known by their places, since another version can call
    /// them something else.
    pub fn when_term(&mut self, version: usize) -> Rc<Term> {
        let def = self.world.defs[version].clone();
        let Some(when) = def.when else { return truth(true) };
        let (node, env) = match &self.world.defs[when].clone().body {
            Body::Packet(Value::Code(code)) => (code.read(Some(&self.world)), code.env.clone()),
            _ => match self.compiled(when) {
                Ok(node) => (node, None),
                Err(_) => return Rc::new(Unknown),
            },
        };
        let hole = |i: usize| Held::Term(Rc::new(Host("hole".into(), vec![Rc::new(Known(Value::Number(i as i64)))])));
        let holes = def.params.iter().enumerate().map(|(i, name)| (*name, hole(i))).collect();
        let mut unfolder = Unfolder { vm: self, it: Rc::new(Host("it".into(), Vec::new())), item: None, named: BTreeMap::new(), depth: 0 };
        unfolder.part(&node, &Scope::Holes(Rc::new(holes), Rc::new(Scope::Made(env))))
    }

    /// Whether one condition is a closer fit than another: it implies the
    /// other, and not the other way about.
    pub fn closer(&mut self, a: &Rc<Code>, b: &Rc<Code>) -> bool {
        let (a, b) = (self.requirements(a), self.requirements(b));
        implies(&self.world, &a, &b) && !implies(&self.world, &b, &a)
    }
}
